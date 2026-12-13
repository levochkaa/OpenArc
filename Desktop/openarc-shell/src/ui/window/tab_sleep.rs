//! Settings ▸ Advanced ▸ Performance, as the Mac app's `BrowserTabSleep` does it: every 10 s the window samples each
//! background page's CPU and the system's memory pressure, and the Rust core (`tab_sleep`) says which tabs give up
//! their page (keeping their row, their scroll and their changed form fields, put back when they load again) and which
//! freeze until they are shown (`Page.setWebLifecycleState`, the Chrome engine's). Rows of sleeping tabs dim.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use gpui::{Context, Task};
use openarc_core::tab_sleep::{CoreMemoryPressure, CoreSleepSettings, CoreSleepTab};
use openarc_native::processes::{self, Usage};

use super::{BrowserWindow, PageId};
use crate::{session::TabId, ui::settings::prefs};

const UNLOAD: &str = "browser.settings.tabSleepUnloadEnabled";
const FREEZE: &str = "browser.settings.tabSleepFreezeEnabled";
const EXCEPTIONS: &str = "browser.settings.tabSleepExceptions";

#[derive(Default)]
pub(super) struct TabSleep {
    turns: Option<Task<()>>,
    /// Each tab's latest CPU samples, the oldest first.
    cpu: HashMap<TabId, Vec<f64>>,
    /// Each renderer's CPU time when last sampled.
    last_usage: HashMap<u32, (Usage, Instant)>,
    frozen: HashSet<TabId>,
    unloaded: HashSet<TabId>,
    /// What each unloaded page kept, put back once it loaded again.
    kept: HashMap<TabId, (Option<String>, String)>,
}

/// The settings as the Mac app keeps them.
pub(crate) fn settings() -> CoreSleepSettings {
    CoreSleepSettings {
        unload: prefs::flag(UNLOAD, true),
        freeze: prefs::flag(FREEZE, true),
        exceptions: openarc_core::tab_sleep::parse_exceptions(&prefs::text(EXCEPTIONS).unwrap_or_default()),
    }
}

/// Closing a hidden WebView2 controller can deactivate the browser's popup. The command bar also needs
/// protection as it opens, before its HWND takes the keyboard. Other engines can still release memory.
#[cfg(any(windows, test))]
fn defer_unload(engine: &str, command_bar_open: bool, active_popup: bool) -> bool {
    engine == "webkit" && (command_bar_open || active_popup)
}

impl BrowserWindow {
    /// Check again after the asynchronous capture. The window may have opened a popup or replaced the page.
    fn sleep_page(&self, tab: &str) -> Option<PageId> {
        let live = self.pages.get(tab)?;
        #[cfg(windows)]
        if defer_unload(
            self.engine.page_engine_name(live.page),
            self.command_bar.as_ref().is_some_and(|bar| bar.popup.is_some()),
            live.surface.window_has_active_popup(),
        ) {
            return None;
        }
        Some(live.page)
    }

    /// Starts the turns, once for the window; not in an incognito window.
    pub(super) fn start_tab_sleep(&mut self, cx: &mut Context<Self>) {
        if self.tab_sleep.turns.is_some() || self.is_incognito() {
            return;
        }
        let interval = Duration::from_secs_f64(openarc_core::tab_sleep::SAMPLE_INTERVAL);
        self.tab_sleep.turns = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                if this.update(cx, |this, cx| this.plan_tab_sleep(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    /// Whether a tab sleeps: unloaded or frozen. Its row dims.
    pub(super) fn tab_asleep(&self, tab: &str) -> bool {
        self.tab_sleep.unloaded.contains(tab) || self.tab_sleep.frozen.contains(tab)
    }

    /// A tab about to show runs again at once; one that unloaded loads anew, so it no longer counts as asleep.
    pub(super) fn wake_tab(&mut self, tab: &str) {
        self.tab_sleep.unloaded.remove(tab);
        if self.tab_sleep.frozen.remove(tab) {
            self.set_page_frozen(tab, false);
        }
    }

    /// A page that loaded again after it unloaded gets its scroll and form fields back.
    pub(super) fn restore_kept_page_state(&mut self, tab: &str) {
        let Some((profile, state)) = self.tab_sleep.kept.remove(tab) else { return };
        if self
            .session
            .tab(tab)
            .is_none_or(|tab| tab.is_favorite() || self.session.space_profile(tab.space_id()) != profile)
        {
            return;
        }
        let Some(page) = self.pages.get(tab).map(|live| live.page) else { return };
        self.engine.evaluate(page, &openarc_core::tab_sleep::restore_script(&state), Box::new(|_| {}));
    }

    fn set_page_frozen(&self, tab: &str, frozen: bool) {
        let Some(page) = self.pages.get(tab).map(|live| live.page) else { return };
        let state = if frozen { r#"{"state":"frozen"}"# } else { r#"{"state":"active"}"# };
        self.engine.devtools(page, "Page.setWebLifecycleState", state, Box::new(|_| {}));
    }

    fn plan_tab_sleep(&mut self, cx: &mut Context<Self>) {
        self.tab_sleep.kept.retain(|tab, _| self.session.tab(tab).is_some());
        self.tab_sleep.unloaded.retain(|tab| self.session.tab(tab).is_some());
        self.tab_sleep.frozen.retain(|tab| self.pages.contains_key(tab));
        let settings = settings();
        if !settings.unload && !settings.freeze && self.tab_sleep.frozen.is_empty() {
            self.tab_sleep.cpu.clear();
            self.tab_sleep.last_usage.clear();
            return;
        }
        let shown: HashSet<TabId> = self
            .session
            .shown_tab()
            .map(|tab| self.session.shown_split_panes(tab.id()).into_iter().chain([tab.id().to_owned()]).collect())
            .unwrap_or_default();
        let now = Instant::now();
        let processes: HashMap<TabId, u32> = self
            .pages
            .iter()
            .filter(|(_, live)| self.engine.page_engine_name(live.page) == "chrome")
            .filter_map(|(tab, live)| Some((tab.clone(), self.engine.renderer_process_id(live.page)?)))
            .collect();
        // A renderer that also draws a shown page counts as that page's: its background tabs are not to blame.
        let shown_processes: HashSet<u32> = shown.iter().filter_map(|tab| processes.get(tab).copied()).collect();
        let mut percents: HashMap<u32, f64> = HashMap::new();
        for pid in processes.values().copied().collect::<HashSet<_>>() {
            let Some(usage) = processes::usage(pid as i32) else { continue };
            let last = self.tab_sleep.last_usage.get(&pid).copied();
            let elapsed = last.map_or(0., |(_, at)| now.duration_since(at).as_secs_f64());
            percents.insert(pid, processes::cpu_percent(last.map(|(usage, _)| usage), usage, elapsed));
            self.tab_sleep.last_usage.insert(pid, (usage, now));
        }
        self.tab_sleep.last_usage.retain(|pid, _| processes.values().any(|live| live == pid));
        let epoch =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64());
        let mut tabs = Vec::new();
        for tab in self.session.tabs() {
            let id = tab.id().to_owned();
            if let Some(pid) = processes.get(&id)
                && let Some(percent) = percents.get(pid)
            {
                let samples = self.tab_sleep.cpu.entry(id.clone()).or_default();
                samples.push(if shown_processes.contains(pid) { 0. } else { *percent });
                let excess = samples.len().saturating_sub(12);
                samples.drain(..excess);
            }
            let busy = tab.loading || self.tab_media.keeps_awake(&id);
            tabs.push(CoreSleepTab {
                idle_seconds: tab.record.last_activity_timestamp.map_or(0., |at| (epoch - at).max(0.)),
                shown: shown.contains(&id),
                busy,
                has_page: !tab.is_favorite() && self.sleep_page(&id).is_some() && tab.url().starts_with("http"),
                cpu: processes.get(&id).and_then(|_| self.tab_sleep.cpu.get(&id)).cloned().unwrap_or_default(),
                frozen: self.tab_sleep.frozen.contains(&id),
                url: tab.url().to_owned(),
                id,
            });
        }
        self.tab_sleep.cpu.retain(|tab, _| processes.contains_key(tab));
        let pressure = match processes::memory_pressure() {
            2 => CoreMemoryPressure::Critical,
            1 => CoreMemoryPressure::Warning,
            _ => CoreMemoryPressure::Normal,
        };
        let plan = openarc_core::tab_sleep::plan(&tabs, &settings, pressure);
        for tab in &plan.thaw {
            if self.tab_sleep.frozen.remove(tab) {
                self.set_page_frozen(tab, false);
            }
        }
        for tab in &plan.freeze {
            self.tab_sleep.frozen.insert(tab.clone());
            self.tab_sleep.cpu.insert(tab.clone(), Vec::new());
            self.set_page_frozen(tab, true);
        }
        for tab in plan.unload {
            self.unload_tab_for_sleep(tab, cx);
        }
        if !plan.thaw.is_empty() || !plan.freeze.is_empty() {
            cx.notify();
        }
    }

    /// The tab gives up its page and keeps its row, with the page's scroll and changed fields kept for when it loads
    /// again.
    fn unload_tab_for_sleep(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(page) = self.sleep_page(&tab) else { return };
        let Some(current) = self.session.tab(&tab) else { return };
        let profile = self.session.space_profile(current.space_id());
        let url = current.url().to_owned();
        if self.tab_sleep.frozen.remove(&tab) {
            self.set_page_frozen(&tab, false);
        }
        let (sender, receiver) = async_channel::bounded(1);
        self.engine.evaluate(
            page,
            openarc_core::tab_sleep::CAPTURE_SCRIPT,
            Box::new(move |state| {
                sender.try_send(state).ok();
            }),
        );
        cx.spawn(async move |this, cx| {
            let Some(state) = receiver
                .recv()
                .await
                .ok()
                .flatten()
                .and_then(|state| openarc_core::tab_sleep::captured_state(state, url.clone()))
            else {
                return;
            };
            this.update(cx, |this, cx| {
                // Still a page of its own and out of sight.
                let shown = this.session.shown_tab().map(|shown| this.session.shown_split_panes(shown.id()));
                let prefs = settings();
                if !prefs.unload
                    || openarc_core::tab_sleep::is_exception(&url, &prefs.exceptions)
                    || this.tab_media.keeps_awake(&tab)
                    || this.session.tab(&tab).is_none_or(|current| {
                        current.loading
                            || current.is_favorite()
                            || current.url() != url
                            || this.session.space_profile(current.space_id()) != profile
                    })
                    || this.sleep_page(&tab) != Some(page)
                    || shown.is_some_and(|panes| panes.contains(&tab))
                    || this.session.shown_tab().is_some_and(|shown| shown.id() == tab)
                {
                    return;
                }
                this.tab_sleep.kept.insert(tab.clone(), (profile, state));
                this.tab_sleep.frozen.remove(&tab);
                this.tab_sleep.cpu.remove(&tab);
                this.tab_sleep.unloaded.insert(tab.clone());
                this.unload_page(&tab);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_popup_defers_only_its_webview_pages_under_pressure() {
        let settings = CoreSleepSettings { unload: true, freeze: true, exceptions: Vec::new() };
        let tab = |id: &str, engine, popup| CoreSleepTab {
            id: id.to_owned(),
            url: "https://example.org/".to_owned(),
            idle_seconds: 600.,
            shown: false,
            busy: false,
            has_page: !defer_unload(engine, false, popup),
            cpu: Vec::new(),
            frozen: false,
        };
        let tabs = [
            tab("editing", "webkit", true),
            tab("another window", "webkit", false),
            tab("another engine", "chrome", true),
        ];
        let plan = |pressure| openarc_core::tab_sleep::plan(&tabs, &settings, pressure);
        assert_eq!(plan(CoreMemoryPressure::Warning).unload, ["another window"]);
        assert_eq!(plan(CoreMemoryPressure::Critical).unload, ["another window", "another engine"]);
    }

    #[test]
    fn a_command_bar_opened_during_capture_defers_unloading_until_the_next_turn() {
        assert!(!defer_unload("webkit", false, false));
        assert!(defer_unload("webkit", true, false));
        assert!(defer_unload("webkit", true, true));
        assert!(!defer_unload("ladybird", true, true));
        assert!(!defer_unload("webkit", false, false));
    }
}
