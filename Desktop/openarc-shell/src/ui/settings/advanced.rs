//! Advanced: the browser's switches, agents, protected video, the sites' camera and microphone answers, Boosts,
//! importing and the engine's own settings pages (`configureAdvanced`).

use std::path::PathBuf;

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, px};
#[cfg(target_os = "macos")]
use gpui::{InteractiveElement, StatefulInteractiveElement};
use openarc_core::import::{CoreImportEngine, CoreImportLocations, CoreImportSource};

use crate::engine::switching::ladybird_store;
use crate::ui::window::QuitIntent;

use super::{SettingsWindow, controls, controls::Colors, prefs, prefs::key, refresh, t, tf, toggle};

/// `BrowserSettingsRoute`: the engine's own settings pages.
pub(super) const ROOT_URL: &str = "openarc://settings/";
pub(super) const LANGUAGE_URL: &str = "openarc://settings/languages";

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    _window: &Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let performance = performance_rows(view, colors, cx);
    let owner = view.owner_window;
    let switch = |id: &str, title: &str, key: &'static str, default: bool| {
        toggle(id, title, None, key, default, colors, |_, _| {})
    };
    let mut agents = vec![
        toggle(
            "agent-access",
            "browser.settings.agent_access",
            Some("browser.settings.agent_access_detail"),
            key::AGENT_ACCESS,
            true,
            colors,
            |_, _| {},
        ),
        switch("agent-auto-approve", "browser.settings.agent_auto_approve", key::AGENT_AUTO_APPROVE, false),
    ];
    agents.extend(agent_approvals(colors));
    let mut protected_video = Vec::new();
    #[cfg(target_os = "macos")]
    {
        use crate::engine::site_engines::ProtectedVideo;
        let mode = ProtectedVideo::current();
        let (index, detail) = match mode {
            ProtectedVideo::Automatic => (0, Some("browser.settings.protected_video.auto.detail")),
            ProtectedVideo::Chromium => (1, Some("browser.settings.protected_video.fairplay.detail")),
            ProtectedVideo::WebKit => (2, Some("browser.settings.protected_video.webkit_only.detail")),
        };
        protected_video.push(super::picker(
            "fairplay-in-chromium",
            "browser.settings.protected_video.engine",
            detail,
            vec![
                ("auto".to_owned(), "Chromium → WebKit".to_owned()),
                ("chromium".to_owned(), t("browser.settings.protected_video.engine.chromium")),
                ("webkit".to_owned(), t("browser.settings.engine.webkit_option")),
            ],
            Some(index),
            true,
            colors,
            _window,
            |value, cx| {
                let mode = match value {
                    "chromium" => ProtectedVideo::Chromium,
                    "webkit" => ProtectedVideo::WebKit,
                    _ => ProtectedVideo::Automatic,
                };
                mode.select();
                crate::ui::window::reapply_site_engines(cx);
            },
        ));
    }
    #[cfg(not(target_os = "macos"))]
    protected_video.push(toggle(
        "streaming-in-webkit",
        "browser.settings.protected_video.webkit",
        Some("browser.settings.protected_video.webkit.detail"),
        key::MOVES_PROTECTED_VIDEO_TO_WEBKIT,
        true,
        colors,
        |_, cx| crate::ui::window::reapply_site_engines(cx),
    ));
    protected_video.push(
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
                    #[cfg(target_os = "macos")]
                    crate::engine::site_engines::forget_private_failures();
                    crate::ui::window::reapply_site_engines(cx);
                    refresh(cx);
                },
            ),
            colors,
        )
        .into_any_element(),
    );
    // Haptics, dragging the window by a page's top and the theme websites may read are the Mac's alone: nothing
    // reads those switches on Windows and Linux.
    let mac = cfg!(target_os = "macos");
    let mut browser = vec![switch("sound-effects", "browser.settings.sound_effects", key::SOUND_EFFECTS, true)];
    if mac {
        browser.push(switch("haptic-feedback", "browser.settings.content.haptic_feedback", key::HAPTIC_FEEDBACK, true));
    }
    browser.extend([
        switch("restore-windows", "browser.settings.content.restore_windows", key::RESTORE_WINDOWS, true),
        switch("confirm-profile-moves", "browser.settings.confirm_profile_moves", key::CONFIRMS_PROFILE_MOVES, true),
        switch("picture-in-picture", "browser.settings.content.picture_in_picture", key::PICTURE_IN_PICTURE, true),
    ]);
    if mac {
        browser.push(switch(
            "window-dragging-from-page-top",
            "browser.settings.content.window_dragging_from_page_top",
            key::WINDOW_DRAGGING_FROM_PAGE_TOP,
            true,
        ));
    }
    browser.extend([
        switch("bookmarks-bar", "browser.settings.content.show_bookmarks_bar", key::BOOKMARKS_BAR, false),
        switch("openarc-toolbar", "browser.settings.openarc_toolbar", key::OPENARC_TOOLBAR, false),
        switch("toolbar-full-url", "browser.settings.toolbar_full_url", key::TOOLBAR_FULL_URL, false),
    ]);
    if mac {
        browser.push(switch(
            "share-theme-with-websites",
            "browser.settings.share_theme_with_websites",
            key::SHARES_THEME,
            true,
        ));
    }
    vec![
        controls::section(t("browser.settings.advanced"), browser, colors).into_any_element(),
        controls::section(t("browser.settings.agents_section"), agents, colors).person_only().into_any_element(),
        controls::section(t("browser.settings.protected_video.section"), protected_video, colors).into_any_element(),
        controls::section(
            t("browser.settings.site_permissions"),
            site_permissions(&view.window_profile, colors),
            colors,
        )
        .into_any_element(),
        controls::section(t("browser.settings.performance"), performance, colors).into_any_element(),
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
                    t("browser.settings.translation_choices.detail"),
                    None,
                    controls::button(
                        "browser.settings.translation-choices.reset",
                        t("browser.settings.translation_choices.reset"),
                        true,
                        colors,
                        |_, cx| {
                            crate::ui::window::reset_translation_choices();
                            cx.refresh_windows();
                        },
                    ),
                    colors,
                )
                .into_any_element(),
                controls::setting_row(
                    None,
                    t("browser.settings.export_data.detail"),
                    None,
                    controls::button(
                        "browser.settings.export-data",
                        t("browser.settings.export_data"),
                        owner.is_some(),
                        colors,
                        move |window, cx| {
                            if let Some(owner) = owner {
                                export_data(owner, window, cx);
                            }
                        },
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

/// Export Data: the original window's session where the person chooses, as the Mac app's recovery export writes it
/// (`BrowserSessionRecoveryExporter`): `OpenArc-session.json`, its save panel a sheet on Settings on macOS, taken when
/// the panel closes so changes made while it was open come along. A failure shows the error under the Mac app's title.
pub(crate) fn export_data(
    owner: gpui::WindowHandle<crate::ui::window::BrowserWindow>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if crate::ui::window::windows::import_profile(owner, cx).is_none() {
        return;
    }
    let directory = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("Documents");
    let title = t("browser.session.recovery.save_copy");
    let panel = crate::ui::dialogs::FilePanel { types: &["public.json"], title: &title, message: "" };
    let chosen = crate::ui::dialogs::save_path(window, cx, "OpenArc-session.json", &panel, &directory);
    window
        .spawn(cx, async move |cx| {
            let Some(path) = chosen.await else { return };
            let snapshot =
                cx.update(|_, cx| crate::ui::window::windows::window_session_snapshot(owner, cx)).ok().flatten();
            let written = snapshot
                .ok_or_else(|| "OpenArc has no window open.".to_owned())
                .and_then(|snapshot| {
                    openarc_core::sync::codec::session_recovery_json(&snapshot)
                        .write_pretty(openarc_core::sync::json::Format::SORTED)
                        .map_err(|_| "The session has a number JSON can't hold.".to_owned())
                })
                .and_then(|bytes| {
                    // Atomically, as `Data.write(options: .atomic)`: a file beside it, then renamed over.
                    let partial = path.with_extension("json.partial");
                    std::fs::write(&partial, bytes)
                        .and_then(|()| std::fs::rename(&partial, &path))
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = written {
                cx.update(|window, cx| {
                    let answer = window.prompt(
                        gpui::PromptLevel::Critical,
                        &t("browser.session.recovery.export_failed"),
                        Some(&error),
                        &[gpui::PromptButton::ok(crate::ui::settings::ts("browser.js_dialog.ok"))],
                        cx,
                    );
                    cx.spawn(async move |_| {
                        let _ = answer.await;
                    })
                    .detach();
                })
                .ok();
            }
        })
        .detach();
}

/// Starts the app again once this process has quit, with the same arguments, and quits: `relaunchApplication`.
pub(crate) fn relaunch(cx: &mut gpui::App) {
    relaunch_with(None, cx);
}

/// The setting that prompted a relaunch. Restoring a session keeps the launch's engine override.
#[derive(Clone, Copy)]
enum RelaunchSetting<'a> {
    Engine,
    ClearLadybird(&'a str),
}

fn restart_flags(setting: Option<RelaunchSetting<'_>>) -> Vec<&str> {
    match setting {
        Some(RelaunchSetting::ClearLadybird(marker)) => vec!["--openarc-engine=ladybird", marker],
        _ => Vec::new(),
    }
}

pub(crate) fn clear_ladybird_failed(cx: &mut gpui::App) {
    crate::ui::dialogs::alert_then(
        cx,
        &format!("Ladybird · {}", t("browser.settings.profiles.clear_browsing_data")),
        &t("browser.settings.profiles.clear_failed"),
        &[&t("browser.js_dialog.ok")],
        |_, _| {},
    );
}

/// Called only once the browser has finished its download and session checks.
pub(crate) fn relaunch_engine(intent: QuitIntent, cx: &mut gpui::App) {
    if intent == QuitIntent::ClearLadybird {
        let Some(root) =
            crate::engine::engines().and_then(|engines| engines.ladybird_store(crate::profiles::WINDOW_PROFILE))
        else {
            return clear_ladybird_failed(cx);
        };
        match ladybird_store::restart(&root, |marker| start_relaunch(Some(RelaunchSetting::ClearLadybird(marker)))) {
            Ok(()) => cx.quit(),
            Err(error) => {
                log::error!("cannot restart for Ladybird cleanup: {error:#}");
                clear_ladybird_failed(cx);
            }
        }
    } else {
        relaunch_with(Some(RelaunchSetting::Engine), cx);
    }
}

fn relaunch_with(setting: Option<RelaunchSetting<'_>>, cx: &mut gpui::App) {
    match start_relaunch(setting) {
        Ok(()) => cx.quit(),
        Err(error) => log::error!("cannot relaunch: {error}"),
    }
}

/// Windows and Linux: starts the `openarc` program again once this process has gone. From inside Chrome's process
/// (the Chrome engine, `chrome-engine/` beside the program) that is the program a folder up, with the shell's own
/// switches Chrome was given. The launch engine is the one Settings pick (`openarc-desktop`'s `main`), so a
/// `--openarc-engine=` of this launch stays behind.
#[cfg(not(target_os = "macos"))]
fn start_relaunch(setting: Option<RelaunchSetting<'_>>) -> std::io::Result<()> {
    let program = std::env::current_exe()?;
    let name = if cfg!(windows) { "openarc.exe" } else { "openarc" };
    let folder = program.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    let in_chrome = folder.file_name().is_some_and(|folder| folder == "chrome-engine");
    let target = if in_chrome { folder.parent().map(|parent| parent.join(name)).unwrap_or_default() } else { program };
    // The Microsoft Store's package starts by its alias.
    let target = openarc_native::store_package::program().unwrap_or(target);
    let arguments: Vec<String> = crate::launch::args()
        .into_iter()
        .skip(1)
        .filter(|argument| {
            let keep = match setting {
                Some(_) => engine_restart_argument(argument),
                None => !argument.starts_with("--openarc-engine=") && !argument.starts_with(ladybird_store::CLEAR_ARG),
            };
            keep && (!in_chrome
                || argument.starts_with("--openarc-shell-")
                || argument == "--no-activate"
                || argument.starts_with("--runtime-suffix=")
                || argument.starts_with("--load-extension="))
        })
        .chain(restart_flags(setting).into_iter().map(str::to_owned))
        .collect();
    let pid = std::process::id().to_string();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let quote = |text: &str| format!("'{}'", text.replace('\'', "''"));
        let list = arguments.iter().map(|argument| quote(argument)).collect::<Vec<_>>().join(",");
        let start = if arguments.is_empty() {
            format!("Start-Process -FilePath {}", quote(&target.to_string_lossy()))
        } else {
            format!("Start-Process -FilePath {} -ArgumentList @({list})", quote(&target.to_string_lossy()))
        };
        let script = format!("Wait-Process -Id {pid} -ErrorAction SilentlyContinue; {start}");
        /// `CREATE_NO_WINDOW`: no console comes up.
        const NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(NO_WINDOW)
            .spawn()?;
    }
    #[cfg(not(windows))]
    {
        let script =
            r#"pid=$1; target=$2; shift 2; while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done; exec "$target" "$@""#;
        crate::platform::own_command("/bin/sh")
            .args(["-c", script, "sh", &pid])
            .arg(&target)
            .args(&arguments)
            .spawn()?;
    }
    Ok(())
}

/// Tabs are restored from storage. A launch URL or jump-list action has already been handled.
fn engine_restart_argument(arg: &str) -> bool {
    arg.starts_with('-')
        && !arg.starts_with("--openarc-engine=")
        && !arg.starts_with(ladybird_store::CLEAR_ARG)
        && crate::instance::launch_request(arg, None).is_none()
}

#[cfg(target_os = "macos")]
fn relaunch_arguments(
    command: &mut std::process::Command,
    arguments: impl Iterator<Item = std::ffi::OsString>,
    setting: Option<RelaunchSetting<'_>>,
) {
    command.args(arguments.filter(|arg| {
        if setting.is_some() {
            arg.to_str().is_some_and(engine_restart_argument)
        } else {
            !arg.to_str().is_some_and(|s| s.starts_with(ladybird_store::CLEAR_ARG))
        }
    }));
    command.args(restart_flags(setting));
}

#[cfg(target_os = "macos")]
fn start_relaunch(setting: Option<RelaunchSetting<'_>>) -> std::io::Result<()> {
    let program = std::env::current_exe()?;
    // A Mac app opens again through LaunchServices; elsewhere the program starts itself.
    let bundle = program.ancestors().find(|folder| folder.extension().is_some_and(|extension| extension == "app"));
    // A launch kept in the background (`--no-activate`) comes back there.
    let background = crate::launch::args().into_iter().any(|argument| argument == "--no-activate");
    let (target, start) = match bundle {
        Some(bundle) if background => (bundle.to_path_buf(), r#"exec /usr/bin/open -g -n "$target" --args "$@""#),
        Some(bundle) => (bundle.to_path_buf(), r#"exec /usr/bin/open -n "$target" --args "$@""#),
        None => (program.clone(), r#"exec "$target" "$@""#),
    };
    let script =
        format!(r#"pid=$1; target=$2; shift 2; while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done; {start}"#);
    let mut command = std::process::Command::new("/bin/sh");
    command.args(["-c", &script, "sh", &std::process::id().to_string()]).arg(target);
    relaunch_arguments(&mut command, std::env::args_os().skip(1), setting);
    command.spawn().map(|_| ())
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
                crate::agent::forget_signins(&key_of, cx);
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

/// A date as `Date.formatted(date: .abbreviated, time: .omitted)` writes it, in the app's language: "Dec 6, 2026".
pub(crate) fn short_date(seconds_since_epoch: f64) -> String {
    let seconds = seconds_since_epoch.floor() as i64;
    let (year, month, day) = civil_date((seconds + openarc_native::utc_offset_seconds_at(seconds)).div_euclid(86_400));
    medium_date(year, month, day)
}

/// A year, month and day with the month's short name, in the order the app's language writes them.
pub(crate) fn medium_date(year: i64, month: i64, day: i64) -> String {
    tf("browser.date.medium", &[&month_name(month), &day.to_string(), &year.to_string()])
}

/// A moment's day and time: the system's words on the Mac ("Dec 7 at 14:05"), the app's language elsewhere.
pub(crate) fn date_time(seconds_since_epoch: f64) -> String {
    if cfg!(target_os = "macos") {
        return openarc_native::settings::date_time_text(seconds_since_epoch);
    }
    let seconds = seconds_since_epoch.floor() as i64;
    let local = seconds.saturating_add(openarc_native::utc_offset_seconds_at(seconds));
    let (_, month, day) = civil_date(local.div_euclid(86_400));
    let time = openarc_native::page_tools::short_time((local.rem_euclid(86_400) / 60) as i32);
    format!("{}, {time}", tf("browser.date.month_day", &[&month_name(month), &day.to_string()]))
}

/// A month's short name, as a date holds it ("Dec"); `month` counts from 1.
fn month_name(month: i64) -> String {
    t(&format!("browser.date.month.{month}"))
}

/// The year, month and day of a count of days since 1970 (Howard Hinnant's algorithm).
fn civil_date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// The selected profile's remembered camera and microphone answers, one row per site with Forget.
pub(super) fn site_permissions(profile: &str, colors: &Colors) -> Vec<AnyElement> {
    use openarc_core::site_permissions::CoreSitePermissionKind;
    let decisions: Vec<_> =
        prefs::site_permissions().into_iter().filter(|decision| decision.profile_id == profile).collect();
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
        let profile = profile.to_owned();
        let forget = controls::button(
            "browser.settings.site-permissions.forget",
            t("browser.settings.site_permissions.forget"),
            true,
            colors,
            move |_, cx| {
                let decisions = prefs::site_permissions();
                let decisions = openarc_core::site_permissions::forgetting(decisions, profile.clone(), origin.clone());
                prefs::set_site_permissions(decisions);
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

/// Settings › Chat, as the Mac app's: the agent, installed on request, and the ChatGPT sign-in, worded
/// and run by whichever chats serve (`ui::chat`); Show Chat Button; and, with the Mac app's chats, what transcribes
/// dictation.
pub(super) fn render_chat(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let mut rows: Vec<AnyElement> = crate::ui::chat::settings_rows(cx)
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
            let buttons = div().flex().flex_row().gap(px(8.)).person_only().children(row.buttons.into_iter().map(
                |(title, command)| {
                    controls::button(format!("browser.settings.chat.{command}"), title, true, colors, move |_, cx| {
                        crate::ui::chat::command(&command, cx)
                    })
                },
            ));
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
        |_, _| {},
    ));
    #[cfg(target_os = "macos")]
    dictation_rows(&mut rows, view, colors, window, cx);
    #[cfg(not(target_os = "macos"))]
    shell_dictation_rows(&mut rows, view, colors, window, cx);
    rows.push(controls::link_row(
        "browser.settings.chat.create-key",
        t("browser.settings.chat.create_key"),
        colors,
        |_, cx| super::open_url("https://platform.openai.com/api-keys", cx),
    ));
    vec![controls::section(t("browser.settings.chat.section"), rows, colors).into_any_element()]
}

/// Dictation where the shell runs its own chats: Whisper transcribes it, in the language chosen here, with the
/// OpenAI key the system's credential store keeps (`chat::dictation`).
#[cfg(not(target_os = "macos"))]
fn shell_dictation_rows(
    rows: &mut Vec<AnyElement>,
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) {
    use gpui::{InteractiveElement as _, StatefulInteractiveElement as _};
    let languages = crate::chat::dictation::languages();
    let current = prefs::text(crate::chat::dictation::LANGUAGE_KEY).unwrap_or_default();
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
                prefs::set_text(crate::chat::dictation::LANGUAGE_KEY, Some(identifier));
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
    let key = view.field(
        "dictation-key",
        &crate::chat::dictation::key(cx),
        "sk-…",
        colors,
        |text, cx| crate::chat::dictation::set_key(text, cx),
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
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(controls::badge("mic.fill", controls::SystemColor::Teal, colors))
                .child(controls::title_detail(
                    t("browser.settings.chat.dictation_key"),
                    Some(t("browser.settings.chat.shell_dictation_key_detail")),
                    colors,
                )),
            div()
                .id("browser.settings.dictation-key")
                .accessibility_id("browser.settings.dictation-key")
                .person_only()
                .w(px(controls::PICKER_WIDTH))
                .child(super::links::field_box(key, Some(controls::PICKER_WIDTH), colors)),
        )
        .into_any_element(),
    );
}

/// Dictation: what transcribes it, its language and the Whisper key, as the Mac app's chats keep them.
#[cfg(target_os = "macos")]
fn dictation_rows(
    rows: &mut Vec<AnyElement>,
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) {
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
        &if super::registry::collecting() { String::new() } else { openarc_native::chat::dictation_key() },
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
                .person_only()
                .w(px(controls::PICKER_WIDTH))
                .child(super::links::field_box(key, Some(controls::PICKER_WIDTH), colors)),
        )
        .into_any_element(),
    );
}

/// A chat row's label: its badge, its title and its detail.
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

/// Where other browsers keep their data on this machine (the home, and macOS's Application Support, Windows'
/// `%LOCALAPPDATA%` or Linux's `$XDG_CONFIG_HOME`); `OPENARC_IMPORT_HOME` points a test copy at a home of fixtures
/// instead, as `BrowserImportLocations.current` takes it, with the system's folders inside it.
pub(crate) fn import_locations() -> CoreImportLocations {
    import_locations_in(None)
}

/// [`import_locations`], or the system's folders inside `fixtures`, a home of fixtures (an automated check's).
pub(crate) fn import_locations_in(fixtures: Option<&str>) -> CoreImportLocations {
    let variable = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let fixtures = fixtures.map(str::to_owned).or_else(|| variable("OPENARC_IMPORT_HOME"));
    let home = fixtures
        .clone()
        .or_else(|| variable(if cfg!(windows) { "USERPROFILE" } else { "HOME" }))
        .or_else(|| variable("HOME"))
        .unwrap_or_default();
    let in_home = |folder: &str| std::path::Path::new(&home).join(folder).to_string_lossy().into_owned();
    let application_support = if cfg!(target_os = "macos") {
        in_home("Library/Application Support")
    } else if cfg!(windows) {
        variable("LOCALAPPDATA").filter(|_| fixtures.is_none()).unwrap_or_else(|| in_home("AppData/Local"))
    } else {
        super::import_access::linux_config_folder(variable)
            .filter(|_| fixtures.is_none())
            .unwrap_or_else(|| in_home(".config"))
    };
    CoreImportLocations { application_support, home }
}

/// Import Data: every browser with a profile here, and Safari, which imports an exported archive, each opening the
/// import on that browser; then a bookmarks file from any browser.
fn import_rows(view: &mut SettingsWindow, colors: &Colors) -> Vec<AnyElement> {
    let target = view.owner_window;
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
        move |window, cx| {
            if let Some(target) = target {
                super::import::import_bookmarks_html(target, window, cx);
            }
        },
    );
    rows.push(controls::row(label, button).into_any_element());
    let label = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .child(controls::badge("scribble.variable", controls::SystemColor::Orange, colors))
        .child(controls::title_detail(
            t("browser.settings.import_easels"),
            Some(t("browser.settings.import_easels_detail")),
            colors,
        ));
    let button =
        controls::button("browser.settings.import-easels", t("browser.settings.import"), true, colors, move |_, cx| {
            if let Some(target) = target {
                super::import::import_easels(target, cx);
            }
        });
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
    let target = view.owner_window;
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
            if let Some(target) = target {
                super::import::start(target, Some(source), cx);
            }
        });
    controls::row(label, button).into_any_element()
}

/// Performance: background tabs unload under memory pressure and pause while they burn the CPU, but the sites listed
/// (`crate::ui::window::tab_sleep`).
fn performance_rows(view: &mut SettingsWindow, colors: &Colors, cx: &mut Context<SettingsWindow>) -> Vec<AnyElement> {
    const EXCEPTIONS: &str = "browser.settings.tabSleepExceptions";
    let field = view.field(
        "tab-sleep-exceptions",
        &prefs::text(EXCEPTIONS).unwrap_or_default(),
        &t("browser.settings.tab_sleep.exceptions.placeholder"),
        colors,
        |text, _| prefs::set_text(EXCEPTIONS, Some(text)),
        cx,
    );
    vec![
        toggle(
            "tab-sleep-unload",
            "browser.settings.tab_sleep.unload",
            Some("browser.settings.tab_sleep.unload.detail"),
            "browser.settings.tabSleepUnloadEnabled",
            true,
            colors,
            |_, _| {},
        ),
        toggle(
            "tab-sleep-freeze",
            "browser.settings.tab_sleep.freeze",
            Some("browser.settings.tab_sleep.freeze.detail"),
            "browser.settings.tabSleepFreezeEnabled",
            true,
            colors,
            |_, _| {},
        ),
        controls::setting_row(
            None,
            t("browser.settings.tab_sleep.exceptions"),
            Some(t("browser.settings.tab_sleep.exceptions.detail")),
            super::links::field_box(field, Some(220.), colors),
            colors,
        )
        .into_any_element(),
    ]
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn engine_restart_restores_tabs_without_opening_launch_links_twice() {
    let engines = ["--openarc-engine=ladybird", "--openarc-engine=webkit", "file:///a b/--openarc-engine=webkit"];
    let other = ["--runtime-suffix=copy", "--no-activate", "--openarc-engine-log"];
    let all = [engines.as_slice(), &other].concat();
    for (setting, expected) in [(Some(RelaunchSetting::Engine), other.to_vec()), (None, all.clone())] {
        let mut command = std::process::Command::new("/bin/sh");
        relaunch_arguments(&mut command, all.iter().map(std::ffi::OsString::from), setting);
        assert_eq!(command.get_args().collect::<Vec<_>>(), expected);
    }
}

#[test]
fn engine_restart_keeps_runtime_flags_but_does_not_repeat_window_requests() {
    for arg in [
        "--new-tab",
        "--incognito",
        "--openarc-shell-task=new-window",
        "--openarc-shell-open=https://example.test/",
        "file:///tmp/test",
        "https://example.test",
        "--openarc-engine=webkit",
        "--openarc-shell-clear-ladybird=stale",
    ] {
        assert!(!engine_restart_argument(arg), "{arg}");
    }
    for arg in ["--runtime-suffix=test", "--no-activate", "--openarc-shell-log=debug"] {
        assert!(engine_restart_argument(arg), "{arg}");
    }
}
