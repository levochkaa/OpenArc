//! Settings ▸ General's Engine and Interface rows on the Mac (`engineRow`, `interfaceRow`): what draws the pages and
//! what draws the windows, under the AppKit interface's keys (`BrowserEngineChoice`, `BrowserInterfaceChoice`).

use gpui::{AnyElement, IntoElement, Window};

use super::{advanced::relaunch_with, controls, controls::Colors, prefs, prefs::key, refresh, t};

/// Which engines this bundle carries, by the frameworks it holds (`BrowserEngineChoice`). WebKit is the system's: on
/// Windows and Linux the system's web view (WebView2, WebKitGTK), where it is installed.
struct Engines {
    chrome: bool,
    cef: bool,
    ladybird: bool,
    webkit: bool,
}

/// Windows and Linux: the engines the launch found beside the program (`EngineSetup`).
#[cfg(not(target_os = "macos"))]
fn bundled_engines() -> Engines {
    let available = crate::engine::engines().map(|engines| engines.available()).unwrap_or_default();
    Engines { chrome: available.chrome, cef: available.cef, ladybird: available.ladybird, webkit: available.webkit }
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
    Engines {
        chrome: has("OpenArc Framework"),
        cef: has("Chromium Embedded Framework"),
        ladybird: has("OpenArc Ladybird"),
        webkit: true,
    }
}

/// `BrowserEngineChoice.preferredAvailableEngine`: the chosen engine, or the one this bundle runs the choice on.
fn preferred_engine(engines: &Engines) -> &'static str {
    let chromium = if prefs::text(key::CHROMIUM_ENGINE).as_deref() == Some("chrome") { "chrome" } else { "cef" };
    let mut engine = if prefs::flag(key::LADYBIRD_ENGINE, false) {
        "ladybird"
    } else if prefs::flag(key::WEBKIT_ENGINE, false) {
        "webkit"
    } else {
        chromium
    };
    if engine == "ladybird" && !engines.ladybird {
        engine = chromium;
    }
    if engine == "webkit" && !engines.webkit {
        engine = chromium;
    }
    if engine == "chrome" && !engines.chrome {
        engine = "cef";
    }
    if engine == "cef" && !engines.cef {
        engine = if engines.chrome {
            "chrome"
        } else if engines.ladybird {
            "ladybird"
        } else {
            "webkit"
        };
    }
    engine
}

/// `BrowserEngineChoice.setPreferredEngine`: CEF or Chrome turns WebKit and Ladybird off; WebKit or Ladybird keeps the
/// Chromium choice for when it is picked again.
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
        chromium => {
            prefs::set_text(key::CHROMIUM_ENGINE, (chromium == "chrome").then_some("chrome"));
            remove_default(key::WEBKIT_ENGINE);
            remove_default(key::LADYBIRD_ENGINE);
        }
    }
}

/// Engine: the engines this bundle carries, dimmed when it carries one. The pages move to the choice at once where the
/// running process can (`engine::apply_preferred_engine`, as AppKit's `applyPreferredEngine`); a Chromium engine it
/// did not launch with asks to relaunch.
pub(super) fn engine_row(colors: &Colors, window: &Window) -> AnyElement {
    let engines = bundled_engines();
    let options: Vec<(&'static str, &'static str)> = [
        (engines.cef, "cef", "browser.settings.engine.cef"),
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
            set_preferred_engine(value);
            refresh(cx);
            if !crate::engine::apply_preferred_engine(cx) {
                offer_relaunch(
                    "browser.settings.engine.relaunch.title",
                    "browser.settings.engine.relaunch.message",
                    false,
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
fn offer_relaunch(title: &str, message: &str, taking_interface_setting: bool, window: &mut Window, cx: &mut gpui::App) {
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
            cx.update(|cx| relaunch_with(taking_interface_setting, cx));
        }
    })
    .detach();
}

/// Interface: AppKit or this shell for the app's windows, read by the app's `main()` at launch. This process draws
/// with GPUI, so choosing AppKit asks to relaunch. The library is in the bundle, since this shell runs from it. Only the
/// Mac has the AppKit interface.
#[cfg(target_os = "macos")]
pub(super) fn interface_row(colors: &Colors, window: &Window) -> AnyElement {
    const OPTIONS: [(&str, &str); 2] =
        [("appkit", "browser.settings.interface.appkit"), ("gpui", "browser.settings.interface.gpui")];
    let current = prefs::choice(key::INTERFACE, &["appkit", "gpui"], "appkit");
    let popup = controls::popup(
        "browser.settings.interface",
        t("browser.settings.interface"),
        OPTIONS.iter().map(|(_, title)| t(title)).collect(),
        OPTIONS.iter().position(|(value, _)| *value == current),
        true,
        colors,
        window,
        |index, window, cx| {
            let Some((value, _)) = OPTIONS.get(index) else { return };
            if prefs::choice(key::INTERFACE, &["appkit", "gpui"], "appkit") == *value {
                return;
            }
            prefs::set_text(key::INTERFACE, Some(value));
            refresh(cx);
            if *value != "gpui" {
                offer_relaunch(
                    "browser.settings.interface.relaunch.title",
                    "browser.settings.interface.relaunch.message",
                    true,
                    window,
                    cx,
                );
            }
        },
    );
    controls::setting_row(
        Some("interface"),
        t("browser.settings.interface"),
        Some(t("browser.settings.interface.detail")),
        controls::picker_column(popup),
        colors,
    )
    .into_any_element()
}
