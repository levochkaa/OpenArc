//! General: updates, appearance, previews and the browser's own behavior, plugins, privacy (the content blocker)
//! and the sites allowed to show ads (`configureGeneral`).

use std::{cell::Cell, path::PathBuf, rc::Rc};

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, px,
};
use openarc_core::content_blocking::blocker::CoreContentBlockingSettings;

use super::{
    SettingsWindow, controls, controls::Colors, picker, prefs, prefs::key, refresh, string_picker, t, tf, toggle,
};

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let hosted = super::accounts::hosted_service_enabled();
    // Windows and Linux update an installed build (`ui/updates.rs`); a build run where it was built has no updater.
    let updates = crate::ui::updates::available();
    let mut general = Vec::new();
    general.extend(updates.then(|| {
        toggle(
            "automatic-updates",
            "browser.settings.general.automatic_updates",
            // The Mac's updater waits for Wi-Fi; Windows and Linux download on any connection.
            Some(if cfg!(target_os = "macos") {
                "browser.settings.general.automatic_updates.detail"
            } else {
                "browser.settings.general.automatic_updates.detail_desktop"
            }),
            key::AUTOMATIC_UPDATES,
            true,
            colors,
            // The updater takes it at once, as the toast's checkbox does.
            |on, cx| crate::ui::updates::set_automatic(on, cx),
        )
    }));
    if hosted && updates {
        general.push(string_picker(
            "update-channel",
            "browser.settings.general.update_channel",
            Some("browser.settings.general.update_channel.detail"),
            key::UPDATE_CHANNEL,
            &[("stable", "browser.updates.channel.stable"), ("beta", "browser.updates.channel.beta")],
            "stable",
            colors,
            window,
        ));
        if offered_editions().len() > 1 {
            general.push(edition_row(colors, window));
        }
    }
    // What draws the pages, beside the edition that carries them.
    general.push(super::engines::engine_row(colors, window));
    general.push(super::language::row(colors, cx));
    general.push(appearance_row(colors, window));
    general.push(toggle(
        "adaptive-dark-mode",
        "browser.settings.general.adaptive_dark_mode",
        Some("browser.settings.general.adaptive_dark_mode.detail"),
        key::ADAPTIVE_DARK_MODE,
        false,
        colors,
        |_, _| {},
    ));
    general.push(theme_row(colors, window));
    general.extend([
        string_picker(
            "sidebar-position",
            "browser.settings.sidebar_position",
            None,
            key::SIDEBAR_POSITION,
            &[("left", "browser.settings.sidebar_position.left"), ("right", "browser.settings.sidebar_position.right")],
            "left",
            colors,
            window,
        ),
        toggle(
            "recent-pages-previews",
            "browser.settings.recent_pages_previews",
            None,
            key::RECENT_PAGES_PREVIEWS,
            true,
            colors,
            |_, _| {},
        ),
        toggle("mail-previews", "browser.settings.mail_previews", None, key::MAIL_PREVIEWS, false, colors, |_, _| {}),
        toggle(
            "calendar-previews",
            "browser.settings.calendar_previews",
            None,
            key::CALENDAR_PREVIEWS,
            true,
            colors,
            |_, cx| cx.refresh_windows(),
        ),
        string_picker(
            "meeting-reminder",
            "browser.settings.meeting_reminder",
            None,
            key::MEETING_REMINDER,
            &[
                ("off", "browser.settings.meeting_reminder.off"),
                ("1", "browser.settings.meeting_reminder.1"),
                ("5", "browser.settings.meeting_reminder.5"),
                ("10", "browser.settings.meeting_reminder.10"),
            ],
            "1",
            colors,
            window,
        ),
        toggle(
            "folder-previews",
            "browser.settings.folder_previews",
            None,
            key::FOLDER_PREVIEWS,
            true,
            colors,
            |_, _| {},
        ),
        toggle(
            "warn-before-quitting",
            "browser.settings.general.warn_before_quitting",
            None,
            key::WARN_BEFORE_QUITTING,
            true,
            colors,
            |_, _| {},
        ),
        toggle(
            "blurred-background",
            "browser.settings.general.blurred_background",
            None,
            key::BLURRED_BACKGROUND,
            true,
            colors,
            // The browser windows blur what lies behind them, or take their solid color, at once.
            |_, cx| crate::ui::window::windows::redraw_all(cx),
        ),
        toggle(
            "split-focus-ring",
            "browser.settings.general.split_focus_ring",
            None,
            key::SPLIT_FOCUS_RING,
            true,
            colors,
            |_, cx| crate::ui::window::windows::redraw_all(cx),
        ),
    ]);
    #[cfg(target_os = "macos")]
    general.push(toggle(
        "battery-saver",
        "browser.settings.general.battery_saver",
        Some("browser.settings.general.battery_saver.detail"),
        key::BATTERY_SAVER,
        true,
        colors,
        |enabled, _| openarc_chrome::enable_battery_saver(enabled),
    ));
    let blocking = crate::content_blocking::stored_settings();
    vec![
        controls::section(t("browser.settings.general"), general, colors).into_any_element(),
        controls::section(t("browser.settings.plugins.section"), plugin_rows(view, colors, cx), colors)
            .into_any_element(),
        controls::section(
            t("browser.settings.privacy"),
            vec![
                blocker_toggle(Kind::Ads, "block-ads", "browser.settings.privacy.block_ads", &blocking, colors),
                blocker_toggle(
                    Kind::Trackers,
                    "block-trackers",
                    "browser.settings.privacy.block_trackers",
                    &blocking,
                    colors,
                ),
                blocker_toggle(
                    Kind::CookieBanners,
                    "block-cookie-banners",
                    "browser.settings.privacy.block_cookie_banners",
                    &blocking,
                    colors,
                ),
                filter_lists_row(&blocking, colors),
            ],
            colors,
        )
        .into_any_element(),
        controls::section(t("browser.settings.privacy.allowed_sites"), allowed_sites(&blocking, colors), colors)
            .into_any_element(),
    ]
}

/// Edition: the engines updates install (docs/releasing.md#editions), the installed ones until another is chosen.
fn edition_row(colors: &Colors, window: &Window) -> AnyElement {
    let offered = offered_editions();
    let current = chosen_edition();
    picker(
        "update-edition",
        "browser.settings.general.update_edition",
        Some("browser.settings.general.update_edition.detail"),
        offered.iter().map(|edition| ((*edition).to_owned(), edition_title(edition))).collect(),
        offered.iter().position(|edition| *edition == current),
        true,
        colors,
        window,
        |value, cx| {
            prefs::set_text(key::UPDATE_EDITION, Some(value));
            #[cfg(not(target_os = "macos"))]
            crate::ui::updates::edition_changed(cx);
            crate::ui::window::windows::redraw_all(cx);
        },
    )
}

/// An edition's name in the pop-up; the one with the system's web view alone goes by that view's name on Windows and
/// Linux.
fn edition_title(edition: &str) -> String {
    match edition {
        "webkit" if !cfg!(target_os = "macos") => crate::engine::webkit::display_name().to_owned(),
        "chrome" => t("browser.updates.edition.chrome"),
        "ladybird" => t("browser.updates.edition.ladybird"),
        "webkit" => t("browser.updates.edition.webkit"),
        _ => t("browser.updates.edition.full"),
    }
}

/// The Mac's editions, in the pop-up's order (`BrowserEdition`).
#[cfg(target_os = "macos")]
const EDITIONS: [&str; 4] = ["chrome", "full", "ladybird", "webkit"];

/// The edition this bundle is (`BrowserEdition.current`), which updates install unless another is chosen.
#[cfg(target_os = "macos")]
fn installed_edition() -> &'static str {
    let written = openarc_native::settings::info_string("OpenArcEdition").map(|edition| edition.trim().to_lowercase());
    EDITIONS.into_iter().find(|edition| Some(*edition) == written.as_deref()).unwrap_or("full")
}

/// The editions the picker offers: those this Mac runs (the Ladybird edition needs Ladybird's macOS), and the
/// installed one, as `BrowserEdition.offeredHere`.
#[cfg(target_os = "macos")]
fn offered_editions() -> Vec<&'static str> {
    let installed = installed_edition();
    let mut editions = EDITIONS.to_vec();
    editions.retain(|edition| *edition == installed || crate::platform::edition_runs_here(edition));
    editions
}

/// The stored choice, else the installed edition; a stored "cef" (the edition of earlier builds) is the Chrome
/// engine's edition now.
#[cfg(target_os = "macos")]
fn chosen_edition() -> &'static str {
    let stored = prefs::text(key::UPDATE_EDITION);
    if stored.as_deref() == Some("cef") {
        return "chrome";
    }
    offered_editions().into_iter().find(|edition| Some(*edition) == stored.as_deref()).unwrap_or(installed_edition())
}

/// The editions Windows' and Linux's releases carry for this processor, and the installed one.
#[cfg(not(target_os = "macos"))]
fn offered_editions() -> Vec<&'static str> {
    let mut editions = openarc_update::offered_editions().to_vec();
    if !editions.contains(&openarc_update::installed_edition()) {
        editions.push(openarc_update::installed_edition());
    }
    editions
}

#[cfg(not(target_os = "macos"))]
fn chosen_edition() -> &'static str {
    crate::ui::updates::chosen_edition()
}

fn appearance_row(colors: &Colors, window: &Window) -> AnyElement {
    let options = [
        ("system", "browser.settings.general.appearance.system"),
        ("light", "browser.settings.general.appearance.light"),
        ("dark", "browser.settings.general.appearance.dark"),
    ];
    let values: Vec<&str> = options.iter().map(|(value, _)| *value).collect();
    let current = prefs::choice(key::APPEARANCE, &values, "system");
    picker(
        "appearance",
        "browser.settings.general.appearance",
        Some("browser.settings.general.appearance.detail"),
        options.iter().map(|(value, title)| ((*value).to_owned(), t(title))).collect(),
        values.iter().position(|value| *value == current),
        true,
        colors,
        window,
        |value, cx| {
            prefs::set_text(key::APPEARANCE, Some(value));
            crate::platform::set_app_appearance(value, cx);
            crate::ui::window::windows::redraw_all(cx);
        },
    )
}

/// The config folder (`core_config_directory`): the copy's own with a runtime suffix.
pub(super) fn config_folder() -> PathBuf {
    crate::userscripts::config_folder()
}

/// The themes of the config folder's `themes`, by name, then the plugins', and the one `config.json` picks.
fn themes() -> (Vec<String>, Option<String>) {
    let folder = config_folder();
    let names = crate::ui::interface_theme::available();
    let chosen = std::fs::read_to_string(folder.join("config.json"))
        .ok()
        .and_then(openarc_core::chrome_theme::config_theme_name);
    (names, chosen)
}

fn theme_row(colors: &Colors, window: &Window) -> AnyElement {
    let (names, chosen) = themes();
    let mut options = vec![(String::new(), t("browser.settings.general.theme.default"))];
    options.extend(names.iter().map(|name| (name.clone(), name.clone())));
    let selected = options.iter().position(|(value, _)| Some(value) == chosen.as_ref()).or(Some(0));
    picker(
        "theme",
        "browser.settings.general.theme",
        Some("browser.settings.general.theme.detail"),
        options,
        selected,
        true,
        colors,
        window,
        |value, cx| {
            let file = config_folder().join("config.json");
            let config = std::fs::read_to_string(&file).unwrap_or_default();
            let name = (!value.is_empty()).then(|| value.to_owned());
            if let Ok(written) = openarc_core::chrome_theme::config_with_theme(config, name) {
                let _ = std::fs::create_dir_all(config_folder());
                let _ = std::fs::write(&file, written);
            }
            // The windows take it at once.
            crate::ui::interface_theme::reload();
            crate::ui::window::windows::redraw_all(cx);
        },
    )
}

/// A field is editable only after a successful read. A late result cannot replace
/// typed text or attach to a field that has been removed and then recreated.
#[derive(Default)]
pub(super) struct SecretField {
    generation: Rc<Cell<u64>>,
    initial: Option<String>,
    failed: bool,
}

fn save_plugin_secret(
    name: &str,
    key: &str,
    id: &str,
    generation: &Rc<Cell<u64>>,
    text: &str,
    cx: &mut Context<SettingsWindow>,
) {
    let revision = generation.get() + 1;
    generation.set(revision);
    let (id, generation, view) = (id.to_owned(), generation.clone(), cx.weak_entity());
    crate::plugins::secrets::setting(name, key, Some(text), cx, move |result, cx| {
        view.update(cx, |view, cx| {
            if let Some(state) = view.plugin_secrets.get_mut(&id)
                && Rc::ptr_eq(&state.generation, &generation)
                && generation.get() == revision
            {
                state.failed = result.is_err();
                cx.notify();
            }
        })
        .ok();
    });
}

fn plugin_secret(
    view: &mut SettingsWindow,
    name: &str,
    key: &str,
    title: &str,
    colors: &Colors,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let id = format!("plugin-secret:{name}.{key}");
    let label = controls::title_detail(format!("  {title}"), None, colors);
    if !view.plugin_secrets.contains_key(&id) {
        let state = SecretField::default();
        let (generation, owner, field_id) = (state.generation.clone(), cx.weak_entity(), id.clone());
        view.plugin_secrets.insert(id.clone(), state);
        crate::plugins::secrets::setting(name, key, None, cx, move |result, cx| {
            owner
                .update(cx, |view, cx| {
                    if let Some(state) = view.plugin_secrets.get_mut(&field_id)
                        && Rc::ptr_eq(&state.generation, &generation)
                    {
                        match result {
                            Ok(text) => state.initial = Some(text.unwrap_or_default()),
                            Err(()) => state.failed = true,
                        }
                        cx.notify();
                    }
                })
                .ok();
        });
    }
    let state = view.plugin_secrets.get_mut(&id).unwrap();
    let generation = state.generation.clone();
    let mut control = div().flex().items_center().gap_2();
    if state.failed {
        let (owner, id, name, key) = (cx.weak_entity(), id.clone(), name.to_owned(), key.to_owned());
        control = control.child(controls::button(
            format!("{id}:retry"),
            t("browser.onboarding.try_again"),
            true,
            colors,
            move |_, cx| {
                owner
                    .update(cx, |view, cx| {
                        if let Some(field) = view.fields.get(&id) {
                            let text = field.read(cx).text().to_owned();
                            let generation = view.plugin_secrets[&id].generation.clone();
                            save_plugin_secret(&name, &key, &id, &generation, &text, cx);
                        } else {
                            view.plugin_secrets.remove(&id);
                            cx.notify();
                        }
                    })
                    .ok();
            },
        ));
    }
    if let Some(text) = state.initial.as_mut() {
        let initial = std::mem::take(text);
        let field = view.field(
            &id,
            &initial,
            "",
            colors,
            {
                let (id, name, key) = (id.clone(), name.to_owned(), key.to_owned());
                move |text, cx| save_plugin_secret(&name, &key, &id, &generation, text, cx)
            },
            cx,
        );
        field.update(cx, |field, _| field.secure = true);
        let identifier = SharedString::from(format!("browser.settings.plugin-{name}.{key}"));
        control = control.child(
            div()
                .id(identifier.clone())
                .role(gpui::Role::TextInput)
                .accessibility_id(identifier)
                .aria_label(title.to_owned())
                .child(super::links::field_box(field, Some(controls::PICKER_WIDTH), colors)),
        );
    } else if !state.failed {
        control = control.child("…");
    }
    controls::row(label, control).into_any_element()
}

/// A switch per plugin in the config folder, then each plugin's own settings while it is on, or where to put
/// plugins (`crate::plugins`). Turning one on asks the person to approve what it may do.
fn plugin_rows(view: &mut SettingsWindow, colors: &Colors, cx: &mut Context<SettingsWindow>) -> Vec<AnyElement> {
    // On Linux and Windows the folder watcher refreshes Settings. Reloading during
    // render would queue another refresh and retry failed launches indefinitely.
    #[cfg(not(any(windows, target_os = "linux")))]
    crate::plugins::reload(cx);
    let mut rows = Vec::new();
    let mut secrets = Vec::new();
    for (name, manifest, problem) in crate::plugins::listed(cx) {
        let title = manifest.as_ref().map_or(name.clone(), |manifest| manifest.title.clone());
        let detail = problem.or_else(|| manifest.as_ref().map(|m| m.description.clone()).filter(|d| !d.is_empty()));
        let enabled = crate::plugins::is_enabled(&name, cx);
        // On while the consent panel waits too. A press goes by what the plugin is now, not by what the switch last
        // drew: a window in the background may not have drawn the last change yet.
        let shown_on = enabled || crate::plugins::is_enabling(&name, cx);
        let control =
            controls::switch(format!("browser.settings.plugin:{name}"), title.clone(), shown_on, true, colors, {
                let name = name.clone();
                move |_, _, cx| crate::plugins::toggle_from_settings(&name, cx)
            });
        rows.push(
            controls::setting_row(Some(&format!("plugin:{name}")), title, detail, control, colors).into_any_element(),
        );
        let Some(manifest) = manifest.filter(|_| enabled) else { continue };
        for setting in manifest.settings.iter().filter(|setting| setting.kind != "toggle") {
            if setting.kind == "secret" {
                secrets.push(format!("plugin-secret:{name}.{}", setting.key));
                rows.push(plugin_secret(view, &name, &setting.key, &setting.title, colors, cx));
                continue;
            }
            let value = crate::plugins::setting_value(&name, setting, cx);
            let field = view.field(
                &format!("plugin-{name}.{}", setting.key),
                value.as_str().unwrap_or_default(),
                "",
                colors,
                {
                    let (name, setting) = (name.clone(), setting.clone());
                    move |text, cx| crate::plugins::set_setting_value(&name, &setting, text.into(), cx)
                },
                cx,
            );
            let field = div()
                .id(SharedString::from(format!("browser.settings.plugin-{name}.{}", setting.key)))
                .role(gpui::Role::TextInput)
                .accessibility_id(SharedString::from(format!("browser.settings.plugin-{name}.{}", setting.key)))
                .aria_label(setting.title.clone())
                .aria_value(value.as_str().unwrap_or_default().to_owned())
                .child(super::links::field_box(field, Some(controls::PICKER_WIDTH), colors));
            rows.push(
                controls::row(controls::title_detail(format!("  {}", setting.title), None, colors), field)
                    .into_any_element(),
            );
        }
        for setting in manifest.settings.iter().filter(|setting| setting.kind == "toggle") {
            let on = crate::plugins::setting_value(&name, setting, cx).as_bool().unwrap_or(false);
            let id = format!("browser.settings.plugin:{name}:{}", setting.key);
            let control = controls::switch(id, setting.title.clone(), on, true, colors, {
                let (name, setting) = (name.clone(), setting.clone());
                move |on, _, cx| {
                    crate::plugins::set_setting_value(&name, &setting, on.into(), cx);
                    refresh(cx);
                }
            });
            rows.push(
                controls::row(controls::title_detail(format!("  {}", setting.title), None, colors), control)
                    .into_any_element(),
            );
        }
    }
    view.plugin_secrets.retain(|id, _| secrets.contains(id));
    view.drop_fields_except("plugin-secret:", &secrets);
    if rows.is_empty() {
        rows.push(
            controls::row(controls::title_detail(t("browser.settings.plugins.empty"), None, colors), div())
                .into_any_element(),
        );
    }
    rows
}

#[derive(Clone, Copy)]
enum Kind {
    Ads,
    Trackers,
    CookieBanners,
}

fn blocker_toggle(
    kind: Kind,
    id: &str,
    title_key: &str,
    settings: &CoreContentBlockingSettings,
    colors: &Colors,
) -> AnyElement {
    let on = match kind {
        Kind::Ads => settings.blocks_ads,
        Kind::Trackers => settings.blocks_trackers,
        Kind::CookieBanners => settings.blocks_cookie_banners,
    };
    let title = t(title_key);
    let control =
        controls::switch(format!("browser.settings.{id}"), title.clone(), on, true, colors, move |value, _, cx| {
            let mut settings = crate::content_blocking::stored_settings();
            match kind {
                Kind::Ads => settings.blocks_ads = value,
                Kind::Trackers => settings.blocks_trackers = value,
                Kind::CookieBanners => settings.blocks_cookie_banners = value,
            }
            save_blocking(settings, cx);
        });
    controls::setting_row(Some(id), title, Some(t(&format!("{title_key}.detail"))), control, colors).into_any_element()
}

pub(super) fn save_blocking(settings: CoreContentBlockingSettings, cx: &mut App) {
    let data = openarc_core::preferences::content_blocking_settings_write(settings);
    prefs::set_data(key::CONTENT_BLOCKING, Some(&data));
    crate::content_blocking::reload_settings();
    refresh(cx);
}

/// When the lists the blocker uses were last downloaded (the Mac app's `Filter Lists` folder), if ever.
fn lists_downloaded_at(settings: &CoreContentBlockingSettings) -> Option<f64> {
    let folder = crate::content_blocking::cache_directory()?;
    [
        ("ads", settings.blocks_ads),
        ("trackers", settings.blocks_trackers),
        ("cookieBanners", settings.blocks_cookie_banners),
    ]
    .into_iter()
    .filter(|(_, on)| *on)
    .filter_map(|(kind, _)| {
        let text = std::fs::read_to_string(folder.join(format!("{kind}.json"))).ok()?;
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        // `JSONEncoder` writes a date as seconds since 2001.
        value.get("downloadedAt")?.as_f64().map(|seconds| seconds + 978_307_200.)
    })
    .reduce(f64::max)
}

/// "2 days ago", as `RelativeDateTimeFormatter` writes it in full.
pub(crate) fn relative_time(seconds_since_epoch: f64) -> String {
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|now| now.as_secs_f64()).unwrap_or(0.);
    let ago = (now - seconds_since_epoch).max(0.);
    // One key for exactly one of a unit and one for several, as the string tables hold no plural rules.
    let (count, unit) = match ago {
        ago if ago < 60. => return t("browser.relative_time.now"),
        ago if ago < 3600. => ((ago / 60.) as u64, "minute"),
        ago if ago < 86_400. => ((ago / 3600.) as u64, "hour"),
        ago if ago < 7. * 86_400. => ((ago / 86_400.) as u64, "day"),
        ago if ago < 30. * 86_400. => ((ago / (7. * 86_400.)) as u64, "week"),
        ago if ago < 365. * 86_400. => ((ago / (30. * 86_400.)) as u64, "month"),
        ago => ((ago / (365. * 86_400.)) as u64, "year"),
    };
    if count == 1 {
        return t(&format!("browser.relative_time.{unit}"));
    }
    tf(&format!("browser.relative_time.{unit}s"), &[&count.to_string()])
}

fn filter_lists_row(settings: &CoreContentBlockingSettings, colors: &Colors) -> AnyElement {
    let status = match lists_downloaded_at(settings) {
        // The sentence ends with its own period, after a time that may end with an abbreviation's.
        Some(date) => tf("browser.settings.privacy.filter_lists.updated", &[relative_time(date).trim_end_matches('.')]),
        None => t("browser.settings.privacy.filter_lists.bundled"),
    };
    let enabled = settings.blocks_ads || settings.blocks_trackers || settings.blocks_cookie_banners;
    let label = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(controls::text(t("browser.settings.privacy.filter_lists"), 13., FontWeight::NORMAL, colors.label))
        .child(controls::text(status, 12., FontWeight::NORMAL, colors.secondary));
    let updating = crate::content_blocking::updating();
    let button = controls::button(
        "browser.settings.filter-lists.update",
        t(if updating {
            "browser.settings.privacy.filter_lists.updating"
        } else {
            "browser.settings.privacy.filter_lists.update_now"
        }),
        enabled && !updating,
        colors,
        |_, cx| crate::content_blocking::update_lists(true, cx),
    );
    controls::row(controls::with_badge(Some("filter-lists"), label, colors), button).into_any_element()
}

fn allowed_sites(settings: &CoreContentBlockingSettings, colors: &Colors) -> Vec<AnyElement> {
    let mut rows = vec![controls::note(t("browser.settings.privacy.allowed_sites.detail"), colors)];
    if settings.allowed_sites.is_empty() {
        rows.push(controls::note(t("browser.settings.privacy.allowed_sites.empty"), colors));
    }
    for site in &settings.allowed_sites {
        let removed = site.clone();
        let button = controls::button(
            "browser.settings.allowed-sites.remove",
            t("browser.settings.privacy.allowed_sites.remove"),
            true,
            colors,
            move |_, cx| {
                let mut settings = crate::content_blocking::stored_settings();
                settings.remove_allowed_site(&removed);
                save_blocking(settings, cx);
            },
        );
        rows.push(controls::keyed(
            format!("allowed-site-{}", rows.len()),
            controls::row(controls::title_detail(site.clone(), None, colors), button),
        ));
    }
    rows
}
