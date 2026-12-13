//! Asking again, at most twice, to be the default browser after the welcome's step was passed over: a day later, to
//! try it for a week; after the week, whether to keep it (`BrowserDefaultBrowserPrompter`). The core decides when
//! (`openarc_core::default_browser_prompt`); this asks at launch and every few minutes, over a browser window in
//! front, and stores the stage under the AppKit interface's keys.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, AsyncWindowContext};
use openarc_core::default_browser_prompt::{
    self as core, CoreDefaultBrowserAsk, CoreDefaultBrowserChange, CoreDefaultBrowserPromptState,
};

use crate::ui::settings::prefs;
use crate::ui::settings::strings::t;

const STAGE: &str = "browser.defaultBrowserPrompt.stage";
const SINCE: &str = "browser.defaultBrowserPrompt.since";
const PREVIOUS: &str = "browser.defaultBrowserPrompt.previous";
/// Settings ▸ Accounts ▸ Default Browser ▸ Ask again.
pub const ENABLED: &str = "browser.settings.defaultBrowserPromptsEnabled";

/// How often a check runs; the system is asked about the default only when a question may be due.
const INTERVAL: Duration = Duration::from_secs(5 * 60);

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |elapsed| elapsed.as_secs_f64())
}

fn state() -> CoreDefaultBrowserPromptState {
    CoreDefaultBrowserPromptState {
        stage: core::stage_named(prefs::text(STAGE)),
        since: prefs::defaults_double(SINCE, 0.),
    }
}

fn store(state: CoreDefaultBrowserPromptState) {
    let name = core::stage_name(state.stage);
    prefs::set_text(STAGE, (!name.is_empty()).then_some(name.as_str()));
    prefs::set_defaults_double(SINCE, state.since);
}

/// The welcome closed: a person who did not make OpenArc the default is asked again later.
pub fn welcome_finished() {
    store(core::after_welcome(state(), openarc_native::settings::is_default_browser(), now()));
}

/// A copy running behind other apps must never change the system's browser.
pub fn make_default() {
    if crate::launch::may_change_system_handlers() {
        openarc_native::settings::set_default_browser();
    }
}

/// Run the modal dialog outside App::update. Its event loop can reenter GPUI.
pub fn start(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(10)).await;
        loop {
            if let Some((mut window, ask, previous)) = cx.update(check_now) {
                present(&mut window, ask, previous).await;
            }
            cx.background_executor().timer(INTERVAL).await;
        }
    })
    .detach();
}

fn check_now(cx: &mut App) -> Option<(AsyncWindowContext, CoreDefaultBrowserAsk, Option<String>)> {
    let enabled = prefs::flag(ENABLED, true);
    let current = state();
    let time = now();
    if !core::due(current, enabled, time) || super::onboarding::is_open(cx) {
        return None;
    }
    let active = cx.active_window()?;
    let front =
        super::window::windows::profile_windows(cx).into_iter().find(|w| w.window_id() == active.window_id())?;
    let window = front.update(cx, |_, window, cx| window.to_async(cx)).ok()?;
    let check = core::check(current, openarc_native::settings::is_default_browser(), enabled, time);
    store(check.state);
    let previous = prefs::text(PREVIOUS);
    prefs::set_text(PREVIOUS, None);
    Some((window, check.ask?, previous))
}

async fn present(cx: &mut AsyncWindowContext, ask: CoreDefaultBrowserAsk, previous: Option<String>) {
    let (title, message) = match ask {
        CoreDefaultBrowserAsk::TryForAWeek => {
            (t("browser.default_browser.try.title"), t("browser.default_browser.try.message"))
        }
        CoreDefaultBrowserAsk::KeepAsDefault => {
            (t("browser.default_browser.keep.title"), t("browser.default_browser.keep.message"))
        }
    };
    let buttons = prompt_buttons(ask, previous.is_some());
    let buttons: Vec<&str> = buttons.iter().map(String::as_str).collect();
    // Escape means Not Now or Keep, never Switch Back.
    let cancel = usize::from(ask == CoreDefaultBrowserAsk::TryForAWeek);
    #[cfg(target_os = "macos")]
    let chosen = {
        let _ = cx;
        let actions = openarc_native::settings::AlertActions { cancel, destructive: None };
        Some(openarc_native::settings::alert_with_actions(&title, &message, &buttons, actions))
    };
    #[cfg(not(target_os = "macos"))]
    let chosen = { super::dialogs::choose(cx, &title, &message, &buttons, cancel).await };
    let answer = core::answered(ask, chosen.and_then(|index| index.try_into().ok()), now());
    match answer.change {
        CoreDefaultBrowserChange::StartTrial => {
            if !crate::launch::may_change_system_handlers() || openarc_native::settings::is_default_browser() {
                return;
            }
            prefs::set_text(PREVIOUS, openarc_native::settings::current_default_browser().as_deref());
            openarc_native::settings::start_default_browser_trial();
        }
        CoreDefaultBrowserChange::SwitchBack => {
            if crate::launch::may_change_system_handlers() && openarc_native::settings::is_default_browser() {
                #[cfg(target_os = "windows")]
                make_default(); // Opens Default apps, where Windows lets the person choose.
                #[cfg(not(target_os = "windows"))]
                if let Some(previous) = previous {
                    openarc_native::settings::set_default_browser_to(&previous);
                }
            }
        }
        CoreDefaultBrowserChange::Unchanged => {}
    }
    store(answer.state);
}

fn prompt_buttons(ask: CoreDefaultBrowserAsk, has_previous: bool) -> Vec<String> {
    match ask {
        CoreDefaultBrowserAsk::TryForAWeek => {
            vec![t("browser.default_browser.try.action"), t("browser.default_browser.not_now")]
        }
        CoreDefaultBrowserAsk::KeepAsDefault => {
            let mut buttons = vec![t("browser.default_browser.keep.action")];
            if has_previous || cfg!(target_os = "windows") {
                buttons.push(t("browser.default_browser.switch_back"));
            }
            buttons
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_offer_switch_back_with_a_target_or_a_system_picker() {
        use CoreDefaultBrowserAsk::*;
        assert_eq!(prompt_buttons(TryForAWeek, false), ["Try for a Week", "Not Now"]);
        assert_eq!(prompt_buttons(KeepAsDefault, true)[0], "Keep");
        if cfg!(target_os = "windows") {
            assert_eq!(prompt_buttons(KeepAsDefault, false), ["Keep", "Default Apps…"]);
        } else {
            assert_eq!(prompt_buttons(KeepAsDefault, false), ["Keep"]);
            assert_eq!(prompt_buttons(KeepAsDefault, true), ["Keep", "Switch Back"]);
        }
    }
}
