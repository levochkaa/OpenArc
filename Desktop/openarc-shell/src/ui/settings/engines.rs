//! Settings ▸ General's Engine row: what draws the pages, under the Mac app's keys (`BrowserEngineChoice`).

use gpui::{AnyElement, IntoElement, Window};

use super::{controls, controls::Colors, prefs, prefs::key, refresh, t};

use crate::engine::switching::{Availability, EnginePrefs, preferred_engine};

/// Use the launcher's compatibility checks, including the minimum OS in each framework.
fn bundled_engines() -> Availability {
    crate::engine::engines().map(|engines| engines.available()).unwrap_or_default()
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

fn engine_options(engines: Availability) -> Vec<(&'static str, &'static str)> {
    [
        (engines.chrome, "chrome", "browser.settings.engine.chrome_option"),
        (engines.webkit, "webkit", "browser.settings.engine.webkit_option"),
        (engines.ladybird, "ladybird", "browser.settings.engine.ladybird_option"),
    ]
    .into_iter()
    .filter(|(carried, ..)| *carried)
    .map(|(_, value, title)| (value, title))
    .collect()
}

/// Engine: the engines this bundle carries, dimmed when it carries one. The pages move to the choice at once where the
/// running process can (`engine::apply_preferred_engine`, as AppKit's `applyPreferredEngine`); the Chrome engine,
/// when the process did not launch with it, asks to relaunch.
pub(super) fn engine_row(colors: &Colors, window: &Window) -> AnyElement {
    let engines = bundled_engines();
    let options = engine_options(engines);
    let current = preferred_engine(&EnginePrefs::read(), engines).key();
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
            // Later and Cancel keep the choice for next launch. Selecting it again must
            // still offer the restart while this process is using another engine.
            if preferred_engine(&EnginePrefs::read(), engines).key() == *value
                && crate::engine::engines().is_some_and(|running| running.active().key() == *value)
            {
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
                    window,
                    cx,
                );
            }
        },
    );
    let detail = if several {
        Some(engine_detail("browser.settings.engine.detail"))
    } else {
        engines.webkit.then(|| engine_detail("browser.settings.engine.webkit.only"))
    };
    controls::setting_row(Some("engine"), t("browser.settings.engine"), detail, controls::picker_column(popup), colors)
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
fn offer_relaunch(title: &str, message: &str, window: &mut Window, cx: &mut gpui::App) {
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
            cx.update(|cx| {
                use crate::ui::window::{QuitIntent, windows};
                windows::request_quit(QuitIntent::ChangeEngine, cx);
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_incompatible_framework_is_neither_offered_nor_selected() {
        let prefs = EnginePrefs { webkit: false, ladybird: true };
        for (ladybird, current) in [(false, "chrome"), (true, "ladybird")] {
            let available = Availability { chrome: true, webkit: true, ladybird };
            let keys = engine_options(available).into_iter().map(|(key, _)| key).collect::<Vec<_>>();
            assert_eq!(keys.contains(&"ladybird"), ladybird);
            assert_eq!(preferred_engine(&prefs, available).key(), current);
        }
    }
}
