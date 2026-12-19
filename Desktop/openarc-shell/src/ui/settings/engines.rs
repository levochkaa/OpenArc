//! Settings ▸ General's Engine row: what draws the pages, under the Mac app's keys (`BrowserEngineChoice`).

use gpui::{AnyElement, IntoElement, Window};

use super::{
    advanced::{RelaunchSetting, relaunch_with},
    controls,
    controls::Colors,
    prefs,
    prefs::key,
    refresh, t,
};

/// Which engines this bundle carries, by the frameworks it holds (`BrowserEngineChoice`). WebKit is the system's: on
/// Windows and Linux the system's web view (WebView2, WebKitGTK), where it is installed.
struct Engines {
    chrome: bool,
    ladybird: bool,
    webkit: bool,
}

/// Windows and Linux: the engines the launch found beside the program (`EngineSetup`).
#[cfg(not(target_os = "macos"))]
fn bundled_engines() -> Engines {
    let available = crate::engine::engines().map(|engines| engines.available()).unwrap_or_default();
    Engines { chrome: available.chrome, ladybird: available.ladybird, webkit: available.webkit }
}

#[cfg(target_os = "macos")]
fn bundled_engines() -> Engines {
    let frameworks = std::env::current_exe()
        .ok()
        .and_then(|program| {
            program
                .ancestors()
                .find(|folder| folder.file_name().is_some_and(|name| name == "Contents"))
                .map(|contents| contents.join("Frameworks"))
        })
        .unwrap_or_default();
    let has = |name: &str| frameworks.join(format!("{name}.framework")).exists();
    Engines { chrome: has("OpenArc Framework"), ladybird: has("OpenArc Ladybird"), webkit: true }
}

/// `BrowserEngineChoice.preferredAvailableEngine`: the chosen engine, or the one this bundle runs the choice on.
fn preferred_engine(engines: &Engines) -> &'static str {
    use crate::engine::switching::{self, Availability, EnginePrefs};
    let available = Availability { chrome: engines.chrome, webkit: engines.webkit, ladybird: engines.ladybird };
    switching::preferred_engine(&EnginePrefs::read(), available).key()
}

/// `BrowserEngineChoice.setPreferredEngine`: Chrome turns WebKit and Ladybird off; WebKit or Ladybird turns the other
/// off.
fn set_preferred_engine(engine: &str) {
    use openarc_native::settings::remove_default;
    match engine {
        "webkit" => {
            prefs::set_flag(key::WEBKIT_ENGINE, true);
            remove_default(key::LADYBIRD_ENGINE);
        }
        "ladybird" => {
            prefs::set_flag(key::LADYBIRD_ENGINE, true);
            remove_default(key::WEBKIT_ENGINE);
        }
        _ => {
            prefs::set_text(key::CHROMIUM_ENGINE, Some("chrome"));
            remove_default(key::WEBKIT_ENGINE);
            remove_default(key::LADYBIRD_ENGINE);
        }
    }
}

/// Engine: the engines this bundle carries, dimmed when it carries one. The pages move to the choice at once where the
/// running process can (`engine::apply_preferred_engine`, as AppKit's `applyPreferredEngine`); the Chrome engine,
/// when the process did not launch with it, asks to relaunch.
pub(super) fn engine_row(colors: &Colors, window: &Window) -> AnyElement {
    let engines = bundled_engines();
    let options: Vec<(&'static str, &'static str)> = [
        (engines.chrome, "chrome", "browser.settings.engine.chrome_option"),
        (engines.webkit, "webkit", "browser.settings.engine.webkit_option"),
        (engines.ladybird, "ladybird", "browser.settings.engine.ladybird_option"),
    ]
    .into_iter()
    .filter(|(carried, ..)| *carried)
    .map(|(_, value, title)| (value, title))
    .collect();
    let current = preferred_engine(&engines);
    let several = options.len() > 1;
    let popup = controls::popup(
        "browser.settings.engine",
        t("browser.settings.engine"),
        options.iter().map(|(value, title)| engine_title(value, title)).collect(),
        options.iter().position(|(value, _)| *value == current),
        several,
        colors,
        window,
        move |index, window, cx| {
            let Some((value, _)) = options.get(index) else { return };
            let engines = bundled_engines();
            if preferred_engine(&engines) == *value {
                return;
            }
            if let Some(kind) = crate::engine::EngineKind::from_key(value)
                && !crate::ui::window::windows::can_switch_engine(kind, cx)
            {
                let _ = window.prompt(
                    gpui::PromptLevel::Info,
                    &t("browser.settings.engine.other_profiles"),
                    None,
                    &[gpui::PromptButton::ok(crate::ui::settings::ts("browser.js_dialog.ok"))],
                    cx,
                );
                return;
            }
            set_preferred_engine(value);
            refresh(cx);
            if !crate::engine::apply_preferred_engine(cx) {
                offer_relaunch(
                    "browser.settings.engine.relaunch.title",
                    "browser.settings.engine.relaunch.message",
                    RelaunchSetting::Engine,
                    window,
                    cx,
                );
            }
        },
    );
    let detail = if several { "browser.settings.engine.detail" } else { "browser.settings.engine.webkit.only" };
    controls::setting_row(
        Some("engine"),
        t("browser.settings.engine"),
        Some(engine_detail(detail)),
        controls::picker_column(popup),
        colors,
    )
    .into_any_element()
}

/// The Engine row's note: on Windows and Linux it names the system's web view where the Mac's names WebKit.
fn engine_detail(key: &str) -> String {
    let text = t(key);
    if cfg!(target_os = "macos") {
        return text;
    }
    text.replace("WebKit", crate::engine::webkit::display_name())
}

/// An engine's name in the pop-up: the system's web view by its own name on Windows and Linux.
fn engine_title(value: &str, title: &str) -> String {
    if value == "webkit" && !cfg!(target_os = "macos") {
        return crate::engine::webkit::display_name().to_owned();
    }
    t(title)
}

/// Relaunch Now or Later, in a sheet over Settings, as AppKit's `offerRelaunchForEngineChange` does.
fn offer_relaunch(title: &str, message: &str, setting: RelaunchSetting, window: &mut Window, cx: &mut gpui::App) {
    let answer = window.prompt(
        gpui::PromptLevel::Info,
        &t(title),
        Some(&t(message)),
        // Relaunch Now keeps Return, as NSAlert's first button does; Later takes Escape.
        &[
            gpui::PromptButton::ok(t("browser.settings.engine.relaunch")),
            gpui::PromptButton::cancel(t("browser.settings.engine.later")),
        ],
        cx,
    );
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            cx.update(|cx| relaunch_with(Some(setting), cx));
        }
    })
    .detach();
}
