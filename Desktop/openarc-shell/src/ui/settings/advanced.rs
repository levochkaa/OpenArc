//! Advanced: the browser's switches, agents, protected video, the engine, the sites' camera and microphone answers,
//! Boosts, importing and the engine's own settings pages (`configureAdvanced`).

use std::path::PathBuf;

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, px};
#[cfg(target_os = "macos")]
use gpui::{InteractiveElement, StatefulInteractiveElement};
use openarc_core::import::{CoreImportEngine, CoreImportLocations, CoreImportSource};

use super::{SettingsWindow, controls, controls::Colors, prefs, prefs::key, refresh, t, tf, toggle};

/// `BrowserSettingsRoute`: the engine's own settings pages.
pub(super) const ROOT_URL: &str = "openarc://settings/";
pub(super) const LANGUAGE_URL: &str = "openarc://settings/languages";

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    _cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    #[cfg(not(target_os = "macos"))]
    let _ = &window;
    let switch = |id: &str, title: &str, key: &'static str, default: bool| {
        toggle(id, title, None, key, default, colors, |_, _| {})
    };
    let mut agents = vec![
        toggle(
            "agent-access",
            "browser.settings.agent_access",
            Some("browser.settings.agent_access_detail"),
            key::AGENT_ACCESS,
            linked_agent_tool(),
            colors,
            |_, _| {},
        ),
        switch("agent-auto-approve", "browser.settings.agent_auto_approve", key::AGENT_AUTO_APPROVE, false),
    ];
    agents.extend(agent_approvals(colors));
    vec![
        controls::section(
            t("browser.settings.advanced"),
            vec![
                switch("sound-effects", "browser.settings.sound_effects", key::SOUND_EFFECTS, true),
                switch("haptic-feedback", "browser.settings.content.haptic_feedback", key::HAPTIC_FEEDBACK, true),
                switch("restore-windows", "browser.settings.content.restore_windows", key::RESTORE_WINDOWS, true),
                switch(
                    "confirm-profile-moves",
                    "browser.settings.confirm_profile_moves",
                    key::CONFIRMS_PROFILE_MOVES,
                    true,
                ),
                switch(
                    "picture-in-picture",
                    "browser.settings.content.picture_in_picture",
                    key::PICTURE_IN_PICTURE,
                    true,
                ),
                switch(
                    "window-dragging-from-page-top",
                    "browser.settings.content.window_dragging_from_page_top",
                    key::WINDOW_DRAGGING_FROM_PAGE_TOP,
                    true,
                ),
                switch("bookmarks-bar", "browser.settings.content.show_bookmarks_bar", key::BOOKMARKS_BAR, false),
                switch("toolbar-full-url", "browser.settings.toolbar_full_url", key::TOOLBAR_FULL_URL, false),
                switch(
                    "share-theme-with-websites",
                    "browser.settings.share_theme_with_websites",
                    key::SHARES_THEME,
                    true,
                ),
            ],
            colors,
        )
        .into_any_element(),
        #[cfg(target_os = "macos")]
        controls::section(t("browser.settings.chat.section"), chat_rows(view, colors, window, _cx), colors)
            .into_any_element(),
        controls::section(t("browser.settings.agents_section"), agents, colors).into_any_element(),
        controls::section(
            t("browser.settings.protected_video.section"),
            vec![
                toggle(
                    "streaming-in-webkit",
                    "browser.settings.protected_video.webkit",
                    Some("browser.settings.protected_video.webkit.detail"),
                    key::MOVES_PROTECTED_VIDEO_TO_WEBKIT,
                    true,
                    colors,
                    |_, _| {},
                ),
                toggle(
                    "fairplay-in-chromium",
                    "browser.settings.protected_video.fairplay",
                    Some("browser.settings.protected_video.fairplay.detail"),
                    key::PLAYS_PROTECTED_MEDIA_IN_CHROMIUM,
                    false,
                    colors,
                    |_, _| {},
                ),
                controls::setting_row(
                    Some("site-engines-reset"),
                    t("browser.settings.protected_video.reset.detail"),
                    None,
                    controls::button(
                        "browser.settings.site-engines-reset",
                        t("browser.settings.protected_video.reset"),
                        true,
                        colors,
                        |_, cx| {
                            openarc_native::settings::remove_default(key::SITE_ENGINES);
                            openarc_native::settings::remove_default(key::PROTECTED_VIDEO_SITES);
                            refresh(cx);
                        },
                    ),
                    colors,
                )
                .into_any_element(),
            ],
            colors,
        )
        .into_any_element(),
        controls::section(t("browser.settings.engine.section"), engine_rows(colors), colors).into_any_element(),
        controls::section(t("browser.settings.site_permissions"), site_permissions(colors), colors).into_any_element(),
        controls::section(
            t("browser.settings.boosts"),
            vec![toggle(
                "boosts",
                "browser.settings.boosts.enabled",
                Some("browser.settings.boosts.detail"),
                key::BOOSTS_ENABLED,
                true,
                colors,
                crate::ui::window::BrowserWindow::set_boosts_enabled,
            )],
            colors,
        )
        .into_any_element(),
        controls::section(t("browser.settings.import_section"), import_rows(view, colors), colors).into_any_element(),
        controls::section(
            t("browser.settings.advanced"),
            vec![
                controls::link_row(
                    "browser.settings.more-settings",
                    t("browser.settings.content.more_settings"),
                    colors,
                    |_, cx| super::open_url(ROOT_URL, cx),
                ),
                controls::link_row(
                    "browser.settings.translate-site-prompts",
                    t("browser.settings.content.translate_site_prompts"),
                    colors,
                    |_, cx| super::open_url(LANGUAGE_URL, cx),
                ),
                controls::setting_row(
                    None,
                    t("browser.settings.export_data.detail"),
                    None,
                    // The recovery export is the AppKit session model's; the shell has none to write yet.
                    controls::button(
                        "browser.settings.export-data",
                        t("browser.settings.export_data"),
                        false,
                        colors,
                        |_, _| {},
                    ),
                    colors,
                )
                .into_any_element(),
            ],
            colors,
        )
        .into_any_element(),
    ]
}

/// CEF and the Chrome engine load only at launch: a switch to the one this process did not start with asks to
/// relaunch now, in a sheet over Settings, as AppKit's `offerRelaunchForEngineChange` does.
fn offer_relaunch(chosen: &'static str, window: &mut Window, cx: &mut gpui::App) {
    let running = crate::ui::window::windows::engine(cx).map(|(engine, _)| engine.name());
    if running.is_none_or(|running| running == chosen) {
        return;
    }
    let answer = window.prompt(
        gpui::PromptLevel::Info,
        &t("browser.settings.engine.relaunch.title"),
        Some(&t("browser.settings.engine.relaunch.message")),
        // Relaunch Now keeps Return, as NSAlert's first button does; Later takes Escape.
        &[
            gpui::PromptButton::ok(t("browser.settings.engine.relaunch")),
            gpui::PromptButton::cancel(t("browser.settings.engine.later")),
        ],
        cx,
    );
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            cx.update(relaunch);
        }
    })
    .detach();
}

/// Starts the app again once this process has quit, with the same arguments, and quits: `relaunchApplication`.
pub(crate) fn relaunch(cx: &mut gpui::App) {
    let Ok(program) = std::env::current_exe() else { return };
    // A Mac app opens again through LaunchServices; elsewhere the program starts itself.
    let bundle = program.ancestors().find(|folder| folder.extension().is_some_and(|extension| extension == "app"));
    let (target, start) = match bundle {
        Some(bundle) => (bundle.to_path_buf(), r#"exec /usr/bin/open -n "$target" --args "$@""#),
        None => (program.clone(), r#"exec "$target" "$@""#),
    };
    let script =
        format!(r#"pid=$1; target=$2; shift 2; while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done; {start}"#);
    let started = std::process::Command::new("/bin/sh")
        .args(["-c", &script, "sh", &std::process::id().to_string()])
        .arg(target)
        .args(std::env::args_os().skip(1))
        .spawn();
    match started {
        Ok(_) => cx.quit(),
        Err(error) => log::error!("cannot relaunch: {error}"),
    }
}

/// `BrowserUserPreferencesStore.linkedAgentTool`: agent access starts on once `~/.local/bin/openarc` links to the
/// app's own command.
fn linked_agent_tool() -> bool {
    std::env::var_os("HOME")
        .and_then(|home| std::fs::read_link(PathBuf::from(home).join(".local/bin/openarc")).ok())
        .is_some_and(|target| target.to_string_lossy().ends_with("Contents/Resources/bin/openarc"))
}

/// The agents the person allowed (`BrowserAgentApproval`), one row each with Forget.
fn agent_approvals(colors: &Colors) -> Vec<AnyElement> {
    let approvals: Vec<serde_json::Value> =
        prefs::data(key::AGENT_APPROVALS).and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
    let mut rows = vec![controls::note(t("browser.settings.agent_approvals_detail"), colors)];
    if approvals.is_empty() {
        rows.push(controls::note(t("browser.settings.agent_approvals_empty"), colors));
    }
    for approval in &approvals {
        let key_of = approval.get("key").and_then(|value| value.as_str()).unwrap_or_default().to_owned();
        let title = approval.get("title").and_then(|value| value.as_str()).unwrap_or_default().to_owned();
        // `JSONEncoder` writes a date as seconds since 2001.
        let date =
            approval.get("date").and_then(|value| value.as_f64()).map(|seconds| short_date(seconds + 978_307_200.));
        let forget = controls::button(
            "browser.settings.agent-approvals.forget",
            t("browser.settings.agent_approvals_forget"),
            true,
            colors,
            move |_, cx| {
                let mut approvals: Vec<serde_json::Value> = prefs::data(key::AGENT_APPROVALS)
                    .and_then(|data| serde_json::from_slice(&data).ok())
                    .unwrap_or_default();
                approvals.retain(|approval| approval.get("key").and_then(|value| value.as_str()) != Some(&key_of));
                let data = serde_json::to_vec(&approvals).unwrap_or_default();
                prefs::set_data(key::AGENT_APPROVALS, Some(&data));
                refresh(cx);
            },
        );
        rows.push(controls::keyed(
            format!("agent-approval-{}", rows.len()),
            controls::row(controls::title_detail(title, date, colors), forget),
        ));
    }
    rows
}

/// A date as `Date.formatted(date: .abbreviated, time: .omitted)` writes it in English: "Dec 6, 2026".
pub(crate) fn short_date(seconds_since_epoch: f64) -> String {
    let days = (seconds_since_epoch + openarc_native::utc_offset_seconds() as f64).div_euclid(86_400.) as i64;
    // Days since 1970 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {day}, {year}", MONTHS[(month - 1) as usize])
}

/// Which engines this bundle carries, by the frameworks it holds (`BrowserEngineChoice`).
struct Engines {
    chrome: bool,
    cef: bool,
    ladybird: bool,
}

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
    }
}

/// Chrome's engine instead of CEF, WebKit for every page and Ladybird for every page, as AppKit's three rows. The
/// shell runs on the Chrome engine; a choice takes effect at the next launch of the AppKit interface.
fn engine_rows(colors: &Colors) -> Vec<AnyElement> {
    let engines = bundled_engines();
    let webkit_on = prefs::flag(key::WEBKIT_ENGINE, false);
    let ladybird_on = prefs::flag(key::LADYBIRD_ENGINE, false);
    let other_engine = webkit_on || ladybird_on;
    let chrome_picked = !engines.cef || prefs::text(key::CHROMIUM_ENGINE).as_deref() == Some("chrome");
    let chrome_detail = match (engines.chrome, engines.cef) {
        (true, true) => t("browser.settings.engine.chrome.detail"),
        (true, false) => t("browser.settings.engine.chrome.only"),
        (false, _) => t("browser.settings.engine.chrome.missing"),
    };
    let chrome = controls::switch(
        "browser.settings.chrome-engine",
        t("browser.settings.engine.chrome"),
        engines.chrome && !other_engine && chrome_picked,
        engines.chrome && engines.cef && !other_engine,
        colors,
        |on, window, cx| {
            prefs::set_text(key::CHROMIUM_ENGINE, on.then_some("chrome"));
            refresh(cx);
            offer_relaunch(if on { "chrome" } else { "cef" }, window, cx);
        },
    );
    let others = engines.cef || engines.chrome || engines.ladybird;
    // `preferredAvailableEngine`: Ladybird wins over WebKit while both are set, and a build without Ladybird
    // runs its choice on the Chromium engine.
    let webkit_shown = webkit_on && !(ladybird_on && engines.ladybird);
    let webkit = controls::switch(
        "browser.settings.webkit-engine",
        t("browser.settings.engine.webkit"),
        webkit_shown || !others,
        others,
        colors,
        |on, _, cx| {
            prefs::set_flag(key::WEBKIT_ENGINE, on);
            if on {
                prefs::set_flag(key::LADYBIRD_ENGINE, false);
            }
            refresh(cx);
        },
    );
    let ladybird = controls::switch(
        "browser.settings.ladybird-engine",
        t("browser.settings.engine.ladybird"),
        ladybird_on && engines.ladybird,
        engines.ladybird,
        colors,
        |on, _, cx| {
            prefs::set_flag(key::LADYBIRD_ENGINE, on);
            if on {
                prefs::set_flag(key::WEBKIT_ENGINE, false);
            }
            refresh(cx);
        },
    );
    vec![
        controls::setting_row(
            Some("chrome-engine"),
            t("browser.settings.engine.chrome"),
            Some(chrome_detail),
            chrome,
            colors,
        )
        .into_any_element(),
        controls::setting_row(
            Some("webkit-engine"),
            t("browser.settings.engine.webkit"),
            Some(t(if others {
                "browser.settings.engine.webkit.detail"
            } else {
                "browser.settings.engine.webkit.only"
            })),
            webkit,
            colors,
        )
        .into_any_element(),
        controls::setting_row(
            Some("ladybird-engine"),
            t("browser.settings.engine.ladybird"),
            Some(t(if engines.ladybird {
                "browser.settings.engine.ladybird.detail"
            } else {
                "browser.settings.engine.ladybird.missing"
            })),
            ladybird,
            colors,
        )
        .into_any_element(),
    ]
}

/// The window profile's remembered camera and microphone answers, one row per site with Forget.
fn site_permissions(colors: &Colors) -> Vec<AnyElement> {
    use openarc_core::site_permissions::CoreSitePermissionKind;
    let decisions: Vec<_> = prefs::data(key::SITE_PERMISSIONS)
        .map(|data| openarc_core::preferences::site_permission_decisions_read(data.into()))
        .unwrap_or_default()
        .into_iter()
        .filter(|decision| decision.profile_id == crate::profiles::WINDOW_PROFILE)
        .collect();
    let mut rows = vec![controls::note(t("browser.settings.site_permissions.detail"), colors)];
    let mut origins: Vec<String> = Vec::new();
    for decision in &decisions {
        if !origins.contains(&decision.origin) {
            origins.push(decision.origin.clone());
        }
    }
    if origins.is_empty() {
        rows.push(controls::note(t("browser.settings.site_permissions.empty"), colors));
    }
    for origin in origins {
        let answer = |kind: CoreSitePermissionKind| {
            decisions.iter().rev().find(|decision| decision.origin == origin && decision.kind == kind).map(|decision| {
                t(if decision.allowed {
                    "browser.settings.site_permissions.allowed"
                } else {
                    "browser.settings.site_permissions.blocked"
                })
            })
        };
        let state = [
            answer(CoreSitePermissionKind::Camera)
                .map(|answer| tf("browser.settings.site_permissions.camera_state", &[&answer])),
            answer(CoreSitePermissionKind::Microphone)
                .map(|answer| tf("browser.settings.site_permissions.microphone_state", &[&answer])),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
        let host = origin.split_once("://").map_or(origin.as_str(), |(_, host)| host).to_owned();
        let forgotten = origin.clone();
        let forget = controls::button(
            "browser.settings.site-permissions.forget",
            t("browser.settings.site_permissions.forget"),
            true,
            colors,
            move |_, cx| {
                let mut decisions = prefs::data(key::SITE_PERMISSIONS)
                    .map(|data| openarc_core::preferences::site_permission_decisions_read(data.into()))
                    .unwrap_or_default();
                decisions.retain(|decision| {
                    !(decision.origin == forgotten && decision.profile_id == crate::profiles::WINDOW_PROFILE)
                });
                let data = openarc_core::preferences::site_permission_decisions_write(decisions);
                prefs::set_data(key::SITE_PERMISSIONS, Some(&data));
                refresh(cx);
            },
        );
        rows.push(controls::keyed(
            format!("site-permission-{}", rows.len()),
            controls::row(controls::title_detail(host, Some(state), colors), forget),
        ));
    }
    rows
}

/// Settings › Advanced › Chat (macOS), as the Mac app's: the agent, installed on request, and the ChatGPT sign-in,
/// worded and run by the Mac app's chats (`openarc_native::chat`); Show Chat Button; and what transcribes dictation.
#[cfg(target_os = "macos")]
fn chat_rows(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let mut rows: Vec<AnyElement> = openarc_native::chat::settings_rows()
        .into_iter()
        .zip(["chat-agent", "chat-account"])
        .map(|(row, icon)| {
            let (symbol, color) = controls::badge_of(icon).unwrap_or(("bubble.left.fill", controls::SystemColor::Teal));
            let label = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(controls::badge(symbol, color, colors))
                .child(controls::title_detail(row.title, Some(row.detail), colors));
            let buttons =
                div().flex().flex_row().gap(px(8.)).children(row.buttons.into_iter().map(|(title, command)| {
                    controls::button(format!("browser.settings.chat.{command}"), title, true, colors, move |_, _| {
                        openarc_native::chat::command(&command)
                    })
                }));
            controls::row(label, buttons).into_any_element()
        })
        .collect();
    rows.push(toggle(
        "chat-button",
        "browser.settings.chat.button",
        Some("browser.settings.chat.button_detail"),
        "browser.settings.chatButtonShown",
        false,
        colors,
        |_, cx| crate::ui::window::windows::redraw_all(cx),
    ));
    rows.push(super::string_picker(
        "dictation-engine",
        "browser.settings.chat.dictation_engine",
        Some("browser.settings.chat.dictation_engine_detail"),
        "browser.settings.dictationEngine",
        &[("system", "browser.settings.chat.dictation_system"), ("openAI", "browser.settings.chat.dictation_whisper")],
        "system",
        colors,
        window,
    ));
    // Dictation Language: Automatic, then the languages the person reads, as macOS names them.
    let languages = openarc_native::chat::dictation_languages();
    let current = prefs::text("browser.settings.dictationLanguage").unwrap_or_default();
    let selected = languages.iter().position(|(identifier, _)| *identifier == current).or(Some(0));
    let identifiers: Vec<String> = languages.iter().map(|(identifier, _)| identifier.clone()).collect();
    let picker = controls::popup(
        "browser.settings.dictation-language",
        t("browser.settings.chat.dictation_language"),
        languages.into_iter().map(|(_, title)| title).collect(),
        selected,
        true,
        colors,
        window,
        move |index, _, cx| {
            if let Some(identifier) = identifiers.get(index) {
                prefs::set_text("browser.settings.dictationLanguage", Some(identifier));
                super::refresh(cx);
            }
        },
    );
    rows.push(
        controls::row(
            chat_label("dictation-language", "browser.settings.chat.dictation_language", None, colors),
            controls::picker_column(picker),
        )
        .into_any_element(),
    );
    // The Whisper key, in a secure field kept in the keychain as it is typed.
    let key = view.field(
        "dictation-key",
        &openarc_native::chat::dictation_key(),
        "sk-…",
        colors,
        |text, _| openarc_native::chat::set_dictation_key(text),
        cx,
    );
    key.update(cx, |field, cx| {
        if !field.secure {
            field.secure = true;
            cx.notify();
        }
    });
    rows.push(
        controls::row(
            chat_label(
                "dictation-key",
                "browser.settings.chat.dictation_key",
                Some("browser.settings.chat.dictation_key_detail"),
                colors,
            ),
            div()
                .id("browser.settings.dictation-key")
                .accessibility_id("browser.settings.dictation-key")
                .w(px(controls::PICKER_WIDTH))
                .child(super::links::field_box(key, Some(controls::PICKER_WIDTH), colors)),
        )
        .into_any_element(),
    );
    rows
}

/// A chat row's label: its badge, its title and its detail.
#[cfg(target_os = "macos")]
fn chat_label(id: &str, title: &str, detail: Option<&str>, colors: &Colors) -> gpui::Div {
    let (symbol, color) = controls::badge_of(id).unwrap_or(("mic.fill", controls::SystemColor::Teal));
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .child(controls::badge(symbol, color, colors))
        .child(controls::title_detail(t(title), detail.map(t), colors))
}

/// Where other browsers keep their data on this machine; `OPENARC_IMPORT_HOME` points a test copy at a home of
/// fixtures instead, as `BrowserImportLocations.current` takes it.
pub(crate) fn import_locations() -> CoreImportLocations {
    let home = std::env::var("OPENARC_IMPORT_HOME")
        .ok()
        .filter(|home| !home.is_empty())
        .or_else(|| std::env::var("HOME").ok())
        .unwrap_or_default();
    CoreImportLocations { application_support: format!("{home}/Library/Application Support"), home }
}

/// Import Data: every browser with a profile here, and Safari, which imports an exported archive, each opening the
/// import on that browser; then a bookmarks file from any browser.
fn import_rows(view: &mut SettingsWindow, colors: &Colors) -> Vec<AnyElement> {
    let locations = import_locations();
    let mut rows = Vec::new();
    for source in CoreImportSource::ALL {
        if source.engine() != CoreImportEngine::Safari && source.import_profiles(&locations).is_empty() {
            continue;
        }
        rows.push(import_row(view, source.browser_name(), source, &format!("import-{}", source.id()), colors));
    }
    let label = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .child(controls::badge("doc.text", controls::SystemColor::Blue, colors))
        .child(controls::title_detail(
            t("browser.settings.import_bookmarks_html"),
            Some(t("browser.settings.import_bookmarks_html_detail")),
            colors,
        ));
    let button = controls::button(
        "browser.settings.import-bookmarks-html",
        t("browser.settings.import"),
        true,
        colors,
        super::import::import_bookmarks_html,
    );
    rows.push(controls::row(label, button).into_any_element());
    rows
}

fn import_row(
    view: &mut SettingsWindow,
    title: &str,
    source: CoreImportSource,
    id: &str,
    colors: &Colors,
) -> AnyElement {
    let identifiers = source.bundle_identifiers();
    let icon = view.picture(&format!("app-icon:{}", source.id()), || {
        openarc_native::settings::installed_app_icon_png(identifiers, 24., 2.)
    });
    // App icons leave a margin inside their square; drawn a little larger they sit like the badges.
    let badge = match icon {
        Some(icon) => div()
            .size(px(controls::BADGE_SIDE))
            .flex()
            .items_center()
            .justify_center()
            .child(controls::picture(&icon, 24.)),
        None => controls::badge("square.and.arrow.down", controls::SystemColor::Gray, colors),
    };
    let label = div().flex().flex_row().items_center().gap(px(10.)).child(badge).child(controls::text(
        title.to_owned(),
        13.,
        FontWeight::NORMAL,
        colors.label,
    ));
    let button =
        controls::button(format!("browser.settings.{id}"), t("browser.settings.import"), true, colors, move |_, cx| {
            super::import::start(Some(source), cx)
        });
    controls::row(label, button).into_any_element()
}
