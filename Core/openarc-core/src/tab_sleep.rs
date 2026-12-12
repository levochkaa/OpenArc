//! Background tabs that sleep, as every interface decides it. Under memory pressure a tab not on screen gives up its
//! page and keeps its row, to load again (at its scroll and with its form fields filled) when it is shown: the least
//! recently used first. Separately, a tab that has burned the CPU in the background for a minute freezes (its
//! scripts and timers stop) until it is shown again. A tab that plays media, captures the camera, microphone or
//! screen, or whose site is on the exceptions list never sleeps. The platform samples the CPU, hears the system's
//! memory pressure and unloads or freezes the pages.

use crate::boosts::host_of_url;

/// How often the platform samples each background page's CPU, in seconds.
pub const SAMPLE_INTERVAL: f64 = 10.;
/// Samples a page must burn the CPU over, in a row, before it freezes: a minute.
pub const FREEZE_SAMPLES: usize = 6;
/// The CPU, in percent of one core, a page burns in each of those samples.
pub const FREEZE_CPU: f64 = 25.;
/// Under a memory warning, a page sleeps after this long out of sight.
pub const WARNING_IDLE: f64 = 300.;
/// Under critical memory pressure, after this long.
pub const CRITICAL_IDLE: f64 = 30.;

/// A tab as the plan reads it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSleepTab {
    pub id: String,
    pub url: String,
    /// Seconds since it was last on screen.
    pub idle_seconds: f64,
    /// On screen now: shown, or a pane of the Split View shown.
    pub shown: bool,
    /// Plays media, captures the camera, microphone or screen, or is in a call.
    pub busy: bool,
    /// It has a page to unload or freeze: loaded, not a Favorite, not one of the app's own pages.
    pub has_page: bool,
    /// The CPU its page burned in the latest samples, in percent of one core, the oldest first.
    pub cpu: Vec<f64>,
    pub frozen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSleepSettings {
    /// Unload background tabs under memory pressure.
    pub unload: bool,
    /// Freeze background tabs that burn the CPU.
    pub freeze: bool,
    /// Sites that never sleep, as hosts: a host takes its subdomains along.
    pub exceptions: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreMemoryPressure {
    Normal,
    Warning,
    Critical,
}

/// What the platform does now.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct CoreSleepPlan {
    /// Tabs whose page goes, least recently used first.
    pub unload: Vec<String>,
    pub freeze: Vec<String>,
    /// Frozen tabs that run again: shown, busy, excepted, or freezing turned off.
    pub thaw: Vec<String>,
}

/// Whether the site of `url` is on the list: its host or a domain it is under.
pub fn is_exception(url: &str, exceptions: &[String]) -> bool {
    let Some(host) = host_of_url(url.to_owned()) else { return false };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    exceptions.iter().any(|exception| {
        let exception = exception.trim().trim_start_matches("*.").trim_end_matches('.').to_ascii_lowercase();
        !exception.is_empty()
            && (host == exception || host.strip_suffix(&exception).is_some_and(|rest| rest.ends_with('.')))
    })
}

/// The list as Settings shows it typed: hosts or addresses, by commas, spaces or lines, each once, as hosts.
pub fn parse_exceptions(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for item in text.split(|c: char| c == ',' || c.is_whitespace()).map(str::trim).filter(|item| !item.is_empty()) {
        let host = if item.contains("://") {
            host_of_url(item.to_owned()).unwrap_or_default()
        } else {
            let item = item.trim_start_matches("*.");
            host_of_url(format!("https://{item}")).unwrap_or_else(|| item.to_owned())
        };
        let host = host.trim_end_matches('.').trim_start_matches("www.").to_ascii_lowercase();
        if !host.is_empty() && !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    hosts
}

/// The plan for the tabs now.
pub fn plan(tabs: &[CoreSleepTab], settings: &CoreSleepSettings, pressure: CoreMemoryPressure) -> CoreSleepPlan {
    let mut plan = CoreSleepPlan::default();
    let resting =
        |tab: &CoreSleepTab| tab.has_page && !tab.shown && !tab.busy && !is_exception(&tab.url, &settings.exceptions);
    for tab in tabs.iter().filter(|tab| tab.frozen && (!settings.freeze || !resting(tab))) {
        plan.thaw.push(tab.id.clone());
    }
    if settings.unload && pressure != CoreMemoryPressure::Normal {
        let idle = if pressure == CoreMemoryPressure::Critical { CRITICAL_IDLE } else { WARNING_IDLE };
        let mut candidates: Vec<&CoreSleepTab> =
            tabs.iter().filter(|tab| resting(tab) && tab.idle_seconds >= idle).collect();
        candidates.sort_by(|a, b| b.idle_seconds.total_cmp(&a.idle_seconds));
        // A warning takes the older half, critical pressure all of them.
        let count =
            if pressure == CoreMemoryPressure::Critical { candidates.len() } else { candidates.len().div_ceil(2) };
        plan.unload = candidates.into_iter().take(count).map(|tab| tab.id.clone()).collect();
    }
    if settings.freeze {
        for tab in tabs.iter().filter(|tab| !tab.frozen && resting(tab) && !plan.unload.contains(&tab.id)) {
            let recent = tab.cpu.iter().rev().take(FREEZE_SAMPLES);
            if tab.cpu.len() >= FREEZE_SAMPLES
                && tab.idle_seconds >= SAMPLE_INTERVAL * FREEZE_SAMPLES as f64
                && recent.clone().all(|cpu| *cpu >= FREEZE_CPU)
            {
                plan.freeze.push(tab.id.clone());
            }
        }
    }
    plan
}

/// What a page keeps when it unloads, as JSON: its scroll and the form fields the person changed (no passwords and
/// no files), by id, name or place.
pub const CAPTURE_SCRIPT: &str = r#"(() => {
  const fields = [];
  const all = Array.from(document.querySelectorAll('input, textarea, select'));
  all.forEach((el, index) => {
    const type = (el.type || '').toLowerCase();
    if (fields.length >= 200 || ['password', 'file', 'hidden', 'submit', 'button', 'image', 'reset'].includes(type)
        || /password|one-time-code|cc-/i.test(el.autocomplete || '')) return;
    const key = el.id ? '#' + CSS.escape(el.id)
      : el.name ? el.tagName.toLowerCase() + '[name="' + CSS.escape(el.name) + '"]' : '';
    const field = {k: key, i: index, type, tag: el.tagName, name: el.name};
    if (type === 'checkbox' || type === 'radio') {
      if (el.checked !== el.defaultChecked) fields.push({...field, c: el.checked});
    } else if (el.tagName === 'SELECT') {
      const changed = Array.from(el.options).some(option => option.selected !== option.defaultSelected);
      if (changed) fields.push({...field, v: el.value});
    } else if (el.value !== el.defaultValue) {
      fields.push({...field, v: el.value});
    }
  });
  return JSON.stringify({href: location.href, x: window.scrollX, y: window.scrollY, f: fields});
})()"#;

/// Engines return either the string value of the capture or its JSON encoding.
/// A failed capture cannot safely replace the live page.
#[uniffi::export(name = "core_tab_sleep_captured_state")]
pub fn captured_state(result: String, url: String) -> Option<String> {
    let decoded = serde_json::from_str::<String>(&result).unwrap_or(result);
    let value: serde_json::Value = serde_json::from_str(&decoded).ok()?;
    (value.get("href")?.as_str()? == url && value.get("f")?.is_array()).then_some(decoded)
}

/// The script that puts `state` (from [`CAPTURE_SCRIPT`]) back once the page loaded again: the fields, then the
/// scroll, again a few times while the page lays out.
pub fn restore_script(state: &str) -> String {
    let state = serde_json::from_str::<serde_json::Value>(state).unwrap_or(serde_json::Value::Null);
    format!(
        r#"(() => {{
  const state = {state};
  if (!state || state.href !== location.href || !Array.isArray(state.f)) return false;
  const all = Array.from(document.querySelectorAll('input, textarea, select'));
  for (const field of state.f || []) {{
    let el = null;
    try {{
      el = !field.k || all[field.i]?.matches(field.k) ? all[field.i] : document.querySelector(field.k);
    }} catch (error) {{ continue; }}
    if (!el || el.tagName !== field.tag || el.type !== field.type || el.name !== field.name
        || ['password', 'file', 'hidden'].includes(el.type) || /password|one-time-code|cc-/i.test(el.autocomplete || '')) continue;
    if ('c' in field) el.checked = field.c; else el.value = field.v;
    el.dispatchEvent(new Event('input', {{bubbles: true}}));
    el.dispatchEvent(new Event('change', {{bubbles: true}}));
  }}
  const scroll = () => {{ if (location.href === state.href) window.scrollTo(state.x || 0, state.y || 0); }};
  scroll();
  [100, 400, 1000, 2500].forEach(delay => setTimeout(scroll, delay));
  return true;
}})()"#
    )
}

#[uniffi::export(name = "core_tab_sleep_plan")]
pub fn tab_sleep_plan(
    tabs: Vec<CoreSleepTab>,
    settings: CoreSleepSettings,
    pressure: CoreMemoryPressure,
) -> CoreSleepPlan {
    plan(&tabs, &settings, pressure)
}

#[uniffi::export(name = "core_tab_sleep_is_exception")]
pub fn tab_sleep_is_exception(url: String, exceptions: Vec<String>) -> bool {
    is_exception(&url, &exceptions)
}

#[uniffi::export(name = "core_tab_sleep_parse_exceptions")]
pub fn tab_sleep_parse_exceptions(text: String) -> Vec<String> {
    parse_exceptions(&text)
}

#[uniffi::export(name = "core_tab_sleep_capture_script")]
pub fn tab_sleep_capture_script() -> String {
    CAPTURE_SCRIPT.to_owned()
}

#[uniffi::export(name = "core_tab_sleep_restore_script")]
pub fn tab_sleep_restore_script(state: String) -> String {
    restore_script(&state)
}

/// The interval between CPU samples and the samples a freeze needs, for the platform's timer.
#[uniffi::export(name = "core_tab_sleep_sample_interval")]
pub fn tab_sleep_sample_interval() -> f64 {
    SAMPLE_INTERVAL
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, idle: f64) -> CoreSleepTab {
        CoreSleepTab {
            id: id.into(),
            url: format!("https://{id}.example.com/"),
            idle_seconds: idle,
            shown: false,
            busy: false,
            has_page: true,
            cpu: Vec::new(),
            frozen: false,
        }
    }

    fn settings() -> CoreSleepSettings {
        CoreSleepSettings { unload: true, freeze: true, exceptions: Vec::new() }
    }

    #[test]
    fn nothing_unloads_without_pressure() {
        let tabs = vec![tab("a", 10_000.), tab("b", 20_000.)];
        assert!(plan(&tabs, &settings(), CoreMemoryPressure::Normal).unload.is_empty());
    }

    #[test]
    fn a_warning_unloads_the_older_half_of_the_long_idle_tabs() {
        let tabs = vec![tab("a", 400.), tab("b", 900.), tab("c", 600.), tab("d", 100.)];
        // d is too recent; of a, b, c the older two go, the oldest first.
        assert_eq!(plan(&tabs, &settings(), CoreMemoryPressure::Warning).unload, ["b", "c"]);
        assert_eq!(plan(&tabs, &settings(), CoreMemoryPressure::Critical).unload, ["b", "c", "a", "d"]);
    }

    #[test]
    fn shown_busy_excepted_and_pageless_tabs_stay() {
        let mut shown = tab("shown", 1000.);
        shown.shown = true;
        let mut busy = tab("busy", 1000.);
        busy.busy = true;
        let mut favorite = tab("favorite", 1000.);
        favorite.has_page = false;
        let mut settings = settings();
        settings.exceptions = vec!["kept.example.com".into()];
        let tabs = vec![shown, busy, favorite, tab("kept", 1000.), tab("go", 1000.)];
        assert_eq!(plan(&tabs, &settings, CoreMemoryPressure::Critical).unload, ["go"]);
        settings.unload = false;
        assert!(plan(&tabs, &settings, CoreMemoryPressure::Critical).unload.is_empty());
    }

    #[test]
    fn a_tab_burning_the_cpu_for_a_minute_freezes_and_thaws_when_shown() {
        let mut hot = tab("hot", 120.);
        hot.cpu = vec![5., 90., 80., 95., 99., 70., 60.];
        let mut brief = tab("brief", 120.);
        brief.cpu = vec![90., 90., 10., 90., 90., 90.];
        let mut fresh = tab("fresh", 20.);
        fresh.cpu = vec![90.; 6];
        let tabs = vec![hot.clone(), brief, fresh];
        assert_eq!(plan(&tabs, &settings(), CoreMemoryPressure::Normal).freeze, ["hot"]);
        hot.frozen = true;
        hot.shown = true;
        let thawed = plan(&[hot.clone()], &settings(), CoreMemoryPressure::Normal);
        assert_eq!(thawed.thaw, ["hot"]);
        assert!(thawed.freeze.is_empty());
        hot.shown = false;
        let mut off = settings();
        off.freeze = false;
        assert_eq!(plan(&[hot], &off, CoreMemoryPressure::Normal).thaw, ["hot"]);
    }

    #[test]
    fn exceptions_take_their_subdomains() {
        let list = parse_exceptions("Mail.Google.com, https://www.figma.com/files\n*.slack.com  docs.example.org.");
        assert_eq!(list, ["mail.google.com", "figma.com", "slack.com", "docs.example.org"]);
        assert!(is_exception("https://app.slack.com/client", &list));
        assert!(is_exception("https://www.figma.com/design/1", &list));
        assert!(is_exception("https://docs.example.org/a", &list));
        assert!(!is_exception("https://google.com/", &list));
        assert!(!is_exception("https://notslack.com/", &list));
    }

    #[test]
    fn capture_accepts_both_engine_encodings_only_for_the_current_address() {
        let url = "https://example.org/";
        let json = r#"{"href":"https://example.org/","f":[],"x":0,"y":20}"#;
        for result in [json.to_owned(), serde_json::to_string(json).unwrap()] {
            assert_eq!(captured_state(result, url.into()).as_deref(), Some(json));
        }
        for result in ["null", "{}", "bad", r#"{"href":"https://example.org/"}"#] {
            assert!(captured_state(result.into(), url.into()).is_none());
        }
        assert!(captured_state(json.into(), "https://example.org/other".into()).is_none());
    }

    #[test]
    fn the_restore_script_carries_the_state() {
        let script = restore_script(r##"{"x":0,"y":420,"f":[{"k":"#q","i":0,"v":"hello"}]}"##);
        assert!(script.contains(r#""y":420"#));
        assert!(script.contains("hello"));
        assert!(script.contains("state.href !== location.href"));
        assert!(script.contains("el.type !== field.type"));
        assert!(restore_script("not json").contains("const state = null;"));
    }
}
