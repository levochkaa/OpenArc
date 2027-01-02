//! Profiles: the engine's profiles, search, site searches, temporary tabs, new documents, downloads, the saved
//! passwords, addresses and cards, and links to the engine's data pages (`configureProfiles`).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*,
    px, svg,
};
use openarc_core::{profiles::CoreProfileStore, site_search::CoreSiteSearch};

use super::{SettingsWindow, controls, controls::Colors, picker, prefs, prefs::key, refresh, t, tf, toggle};
use crate::engine::EngineKind;
use crate::ui::symbols::{self, Weight};

const SEARCH_ENGINES_URL: &str = "openarc://settings/searchEngines";
pub(super) const CLEAR_DATA_URL: &str = "openarc://settings/clearBrowserData";
const PRIVACY_URL: &str = "openarc://settings/privacy";
const NOTIFICATIONS_URL: &str = "openarc://settings/content/notifications";
const SITE_SEARCH_NAME_WIDTH: f32 = 140.;
const SITE_SEARCH_KEYWORD_WIDTH: f32 = 120.;

/// Settings follow the engine in use, including after a switch or a launch-time fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DataPages {
    Chromium,
    SystemView,
    Ladybird,
    ShellOnly,
}

impl DataPages {
    fn for_engine(engine: EngineKind) -> Self {
        match engine {
            EngineKind::Chrome => Self::Chromium,
            EngineKind::WebKit => Self::SystemView,
            EngineKind::Ladybird => Self::Ladybird,
            EngineKind::None => Self::ShellOnly,
        }
    }

    pub(super) fn current() -> Self {
        Self::for_engine(crate::engine::engines().map_or(EngineKind::None, |engines| engines.active()))
    }

    pub(super) fn can_clear(self, directory: &str) -> bool {
        match self {
            Self::Chromium | Self::SystemView => true,
            Self::Ladybird => EngineKind::Ladybird.supports_window_profile(directory),
            Self::ShellOnly => false,
        }
    }
}

fn clear_store(pages: DataPages, directory: &str) -> Option<String> {
    if DataPages::current() != pages {
        return None;
    }
    if pages == DataPages::Ladybird {
        return Some(crate::engine::engines()?.ladybird_store(directory)?.to_str()?.to_owned());
    }
    if pages != DataPages::SystemView {
        return None;
    }
    if directory != crate::profiles::WINDOW_PROFILE && !crate::profiles::registered(directory) {
        return None;
    }
    crate::profiles::directory(directory)
}

fn approved_store<Id: Eq>(
    owner: Id,
    current: Option<Id>,
    reply: Option<usize>,
    prompted: &str,
    registered: Option<&str>,
) -> bool {
    profile_reply(owner, current, reply) == Some(1) && !prompted.is_empty() && registered == Some(prompted)
}

/// The system view can clear each regular store live. Ladybird can clear
/// Default only, on restart. Neither operation includes passwords or history.
fn confirm_clear_site_data(pages: DataPages, directory: String, cx: &mut App) {
    let Some(key) = clear_store(pages, &directory) else { return };
    let Some(handle) = cx.try_global::<super::OpenWindow>().and_then(|open| open.0) else { return };
    let Some(profile) = crate::profiles::profiles().into_iter().find(|p| p.directory_name == directory) else { return };
    handle
        .update(cx, |_, window, cx| {
            if !crate::ui::dialogs::can_prompt(window) {
                return;
            }
            let title = t("browser.settings.profiles.clear_browsing_data");
            let ladybird = pages == DataPages::Ladybird;
            let mut confirm = t("browser.settings.profiles.delete");
            if ladybird {
                confirm = format!("{confirm} · {}", t("browser.settings.engine.relaunch"));
            }
            let message = format!(
                "{} · {}\n{}\n{}",
                crate::profiles::name(&profile),
                if ladybird { "Ladybird" } else { crate::engine::webkit::display_name() },
                t("browser.site_setting.cookies"),
                t("browser.site_control.clear_cache"),
            );
            let buttons =
                [gpui::PromptButton::cancel(t("browser.action.cancel")), gpui::PromptButton::destructive(confirm)];
            let answer = window.prompt(gpui::PromptLevel::Warning, &title, Some(&message), &buttons, cx);
            window
                .spawn(cx, async move |cx| {
                    let reply = answer.await.ok();
                    let (sender, receiver) = async_channel::bounded(1);
                    let started = cx
                        .update(|_, cx| {
                            if !approved_store(
                                handle.window_id(),
                                current_settings(cx),
                                reply,
                                &key,
                                clear_store(pages, &directory).as_deref(),
                            ) {
                                return false;
                            }
                            if ladybird {
                                use crate::ui::window::{QuitIntent, windows};
                                cx.defer(|cx| windows::request_quit(QuitIntent::ClearLadybird, cx));
                                return false;
                            }
                            crate::engine::webkit::clear_site_data(&key, move |ok| {
                                sender.try_send(ok).ok();
                            });
                            true
                        })
                        .unwrap_or(false);
                    if started && receiver.recv().await != Ok(true) {
                        cx.update(|window, cx| {
                            if current_settings(cx) == Some(handle.window_id()) {
                                let _ = window.prompt(
                                    gpui::PromptLevel::Warning,
                                    &title,
                                    Some(&t("browser.settings.profiles.clear_failed")),
                                    &[gpui::PromptButton::ok(t("browser.js_dialog.ok"))],
                                    cx,
                                );
                            }
                        })
                        .ok();
                    }
                })
                .detach();
        })
        .ok();
}

/// Keep the selected directory across the deferred open, including after the Settings window closes.
pub(super) fn open_data_page(profile: String, url: &'static str, cx: &mut App) {
    let pages = DataPages::current();
    cx.defer(move |cx| {
        if pages != DataPages::current() {
            return;
        }
        match pages {
            DataPages::Chromium => {}
            DataPages::SystemView | DataPages::Ladybird if url == CLEAR_DATA_URL => {
                return confirm_clear_site_data(pages, profile, cx);
            }
            _ => return,
        }
        if let Err(error) = crate::ui::window::windows::open_profile_settings(&profile, url, cx) {
            log::error!("cannot open profile settings: {error:#}");
            crate::ui::dialogs::alert_then(
                cx,
                &t("browser.settings.profiles.open_failed"),
                "",
                &[&t("browser.js_dialog.ok")],
                |_, _| {},
            );
        }
    });
}

fn data_page(profile: &str, url: &'static str) -> impl Fn(&mut Window, &mut App) + 'static {
    let directory = profile.to_owned();
    move |_, cx| open_data_page(directory.clone(), url, cx)
}

/// The worker can outlive Settings. Reopening it must still protect the directory being archived.
struct ProfileBackup(Option<String>);

impl gpui::Global for ProfileBackup {}

fn backing_up(cx: &App) -> Option<&str> {
    cx.try_global::<ProfileBackup>().and_then(|backup| backup.0.as_deref())
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let new_profile = controls::button_with(
        "browser.settings.new-profile",
        Some("plus"),
        t("browser.settings.profiles.new_profile"),
        true,
        colors,
        |_, cx| {
            if let Some(directory) = crate::profiles::create(&next_profile_name())
                && crate::ui::window::windows::can_open_profile(&directory, cx)
            {
                open_profile(directory, cx);
            } else {
                refresh(cx);
            }
        },
    );
    let saved = view.saved_space_profiles.get_or_insert_with(crate::profiles::saved_space_profiles);
    let unused = available_profiles(crate::profiles::profiles(), saved, |directory| profile_in_use(directory, cx));
    let mut sections = vec![
        controls::text(t("browser.settings.profiles.intro"), 13., FontWeight::NORMAL, colors.secondary)
            .into_any_element(),
        controls::section(
            t("browser.settings.profiles"),
            profile_rows(&view.window_profile, colors, &unused, backing_up(cx).is_none(), window, cx),
            colors,
        )
        .into_any_element(),
    ];
    if let Some(message) = &view.profile_message {
        sections.push(controls::text(message.clone(), 12., FontWeight::NORMAL, colors.secondary).into_any_element());
    }
    let delete_unused = controls::button(
        "browser.settings.delete-unused-profiles",
        t("browser.settings.profiles.delete_unused"),
        !unused.is_empty(),
        colors,
        |window, cx| confirm_deleting_unused_profiles(window, cx),
    );
    sections.push(div().flex().flex_row().gap(px(12.)).child(new_profile).child(delete_unused).into_any_element());
    let profile = settings_profile(view);
    if let Some(picker) = settings_profile_picker(&profile, true, colors, window, cx) {
        sections.push(picker);
    }
    sections.extend([
        controls::section(t("browser.settings.downloads"), vec![download_location_row(&profile, colors)], colors)
            .into_any_element(),
        controls::section(
            t("browser.settings.new_documents.title"),
            vec![new_documents_row(&profile, colors, window)],
            colors,
        )
        .into_any_element(),
    ]);
    sections
}

/// Search: the profile's search engine and what the command bar suggests, then the site searches.
pub(super) fn render_search(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let profile = settings_profile(view);
    let picker = settings_profile_picker(&profile, true, colors, window, cx);
    picker
        .into_iter()
        .chain([
            controls::card(search_rows(&profile, DataPages::current(), colors, window), colors).into_any_element(),
            controls::section(t("browser.settings.site_search"), site_search_rows(view, colors, window, cx), colors)
                .into_any_element(),
        ])
        .collect()
}

/// Saved addresses and cards are kept in the Mac's keychain; Windows and Linux have none to list.
pub(super) fn autofill_sections(view: &SettingsWindow, colors: &Colors) -> Vec<AnyElement> {
    if !cfg!(target_os = "macos") || super::registry::collecting() {
        return Vec::new();
    }
    vec![
        controls::section(t("browser.settings.addresses"), address_rows(&view.window_profile, colors), colors)
            .into_any_element(),
        controls::section(t("browser.settings.cards"), card_rows(&view.window_profile, colors), colors)
            .into_any_element(),
    ]
}

/// Privacy: the content blocker, then the profile's camera and microphone answers and its browsing data.
pub(super) fn render_privacy(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let mut sections = super::general::blocking_sections(colors);
    // Nothing reads the theme switch on Windows and Linux.
    if cfg!(target_os = "macos") {
        let share = toggle(
            "share-theme-with-websites",
            "browser.settings.share_theme_with_websites",
            None,
            key::SHARES_THEME,
            true,
            colors,
            |_, _| {},
        );
        sections.push(controls::card(vec![share], colors).into_any_element());
    }
    let usage = toggle(
        "usage-mark",
        "browser.settings.usage_mark",
        Some("browser.settings.usage_mark.detail"),
        key::SENDS_USAGE_MARK,
        true,
        colors,
        |_, _| {},
    );
    sections.push(controls::card(vec![usage], colors).into_any_element());
    let profile = settings_profile(view);
    sections.extend(settings_profile_picker(&profile, false, colors, window, cx));
    sections.push(
        controls::section(
            t("browser.settings.site_permissions"),
            super::advanced::site_permissions(&profile, colors),
            colors,
        )
        .into_any_element(),
    );
    let pages = DataPages::current();
    let mut data = Vec::new();
    // WebKit and Ladybird expose no list of notification exceptions.
    if pages == DataPages::Chromium {
        data.extend([
            controls::link_row(
                "browser.settings.privacy-and-security",
                t("browser.settings.profiles.privacy_and_security"),
                colors,
                data_page(&profile, PRIVACY_URL),
            ),
            controls::link_row(
                "browser.settings.notifications",
                t("browser.settings.profiles.notifications"),
                colors,
                data_page(&profile, NOTIFICATIONS_URL),
            ),
        ]);
    }
    if pages.can_clear(&profile) {
        data.push(controls::link_row(
            "browser.settings.clear-browsing-data",
            t("browser.settings.profiles.clear_browsing_data"),
            colors,
            data_page(&profile, CLEAR_DATA_URL),
        ));
    }
    if !data.is_empty() {
        sections.push(controls::section(t("browser.settings.your_data"), data, colors).into_any_element());
    }
    sections
}

/// The profile whose search engine, new-documents app and download folder the tab shows: the one picked while it
/// exists, else the active one, else the window's (`settingsProfileID`).
fn settings_profile(view: &SettingsWindow) -> String {
    let profiles = crate::profiles::profiles();
    let exists = |directory: &String| profiles.iter().any(|profile| profile.directory_name == *directory);
    view.settings_profile.clone().filter(exists).unwrap_or_else(|| view.window_profile.clone())
}

/// With more than one profile, picks whose settings the sections below show (`settingsProfileSection`).
fn settings_profile_picker(
    shown: &str,
    explained: bool,
    colors: &Colors,
    window: &Window,
    cx: &mut Context<SettingsWindow>,
) -> Option<AnyElement> {
    let profiles = crate::profiles::profiles();
    if profiles.len() < 2 {
        return None;
    }
    let titles: Vec<String> = profiles.iter().map(crate::profiles::name).collect();
    let selected = profiles.iter().position(|profile| profile.directory_name == shown);
    let directories: Vec<String> = profiles.iter().map(|profile| profile.directory_name.clone()).collect();
    let this = cx.entity().downgrade();
    let picker = controls::popup(
        "browser.settings.profile-settings.profile",
        t("browser.settings.profile_settings.profile"),
        titles,
        selected,
        true,
        colors,
        window,
        move |index, _, cx| {
            let Some(directory) = directories.get(index).cloned() else { return };
            this.update(cx, |view, cx| {
                view.settings_profile = Some(directory);
                cx.notify();
            })
            .ok();
        },
    );
    let row = controls::setting_row(
        t("browser.settings.profile_settings.profile"),
        explained.then(|| t("browser.settings.profile_settings.detail")),
        picker,
        colors,
    );
    Some(controls::card(vec![row.into_any_element()], colors).into_any_element())
}

/// A pop-up of one of the profile's own settings.
#[allow(clippy::too_many_arguments)]
fn profile_picker(
    id: &str,
    title_key: &str,
    profile: &str,
    options: &[(&str, &str)],
    current: &str,
    colors: &Colors,
    window: &Window,
    set: fn(&mut openarc_core::profile_settings::CoreProfileSettings, String),
) -> AnyElement {
    let dialog = window.window_handle().window_id();
    let profile = profile.to_owned();
    let values: Vec<&str> = options.iter().map(|(value, _)| *value).collect();
    let selected = values.iter().position(|value| *value == current).or(Some(0));
    picker(
        id,
        title_key,
        None,
        options.iter().map(|(value, title)| ((*value).to_owned(), t(title))).collect(),
        selected,
        true,
        colors,
        window,
        move |value, cx| {
            if current_settings(cx) != Some(dialog) {
                return;
            }
            prefs::update_profile_settings(&profile, |settings| set(settings, value.to_owned()));
            refresh(cx);
        },
    )
}

fn new_documents_row(profile: &str, colors: &Colors, window: &Window) -> AnyElement {
    profile_picker(
        "new-documents-app",
        "browser.settings.new_documents.app",
        profile,
        &[
            ("googleDocs", "browser.new_documents_app.google_docs"),
            ("word", "browser.new_documents_app.word"),
            ("notion", "browser.new_documents_app.notion"),
        ],
        &prefs::profile_settings(profile).new_documents_app,
        colors,
        window,
        |settings, value| settings.new_documents_app = value,
    )
}

/// The next free "Profile N", as the core names a profile made without a name.
fn next_profile_name() -> String {
    let taken: Vec<String> = crate::profiles::profiles().iter().map(crate::profiles::name).collect();
    (2..).map(|number| format!("Profile {number}")).find(|name| !taken.contains(name)).unwrap_or_default()
}

fn profile_store() -> Option<std::sync::Arc<CoreProfileStore>> {
    crate::profiles::root().map(|root| CoreProfileStore::new(root.to_string_lossy().into_owned()))
}

fn profile_in_use(directory: &str, cx: &App) -> bool {
    backing_up(cx) == Some(directory) || crate::ui::window::windows::profile_in_use(directory, cx)
}

/// Read again at every destructive action, including the answer to the confirmation.
fn unused_profiles(cx: &App) -> Vec<openarc_core::profiles::CoreProfile> {
    crate::profiles::refresh();
    available_profiles(crate::profiles::profiles(), &crate::profiles::saved_space_profiles(), |directory| {
        profile_in_use(directory, cx)
    })
}

fn available_profiles(
    profiles: Vec<openarc_core::profiles::CoreProfile>,
    saved: &[String],
    in_use: impl Fn(&str) -> bool,
) -> Vec<openarc_core::profiles::CoreProfile> {
    let directories: Vec<String> = profiles.iter().map(|profile| profile.directory_name.clone()).collect();
    let used: Vec<String> = directories.iter().filter(|name| saved.contains(*name) || in_use(name)).cloned().collect();
    let unused = openarc_core::profiles::unused_profiles(directories, used, crate::profiles::WINDOW_PROFILE.to_owned());
    profiles.into_iter().filter(|profile| unused.contains(&profile.directory_name)).collect()
}

fn current_settings(cx: &App) -> Option<gpui::WindowId> {
    cx.try_global::<super::OpenWindow>().and_then(|open| open.0).map(|handle| handle.window_id())
}

/// A reply belongs only to the Settings window that asked. A replacement window has a different ID.
fn profile_reply<T, Id: Eq>(owner: Id, current: Option<Id>, reply: Option<T>) -> Option<T> {
    reply.filter(|_| current.as_ref() == Some(&owner))
}

/// Asks before deleting every unused profile, naming them, as the Mac app does.
fn confirm_deleting_unused_profiles(window: &mut Window, cx: &mut App) {
    confirm_deleting(unused_profiles(cx), &t("browser.settings.profiles.delete_unused_prompt.title"), window, cx);
}

/// Asks before deleting `unused` profiles: their history, passwords and site data go too.
fn confirm_deleting(unused: Vec<openarc_core::profiles::CoreProfile>, title: &str, window: &mut Window, cx: &mut App) {
    if unused.is_empty() || !crate::ui::dialogs::can_prompt(window) {
        return;
    }
    let names: Vec<String> = unused.iter().map(crate::profiles::name).collect();
    let message = tf("browser.settings.profiles.delete_unused_prompt.message", &[&names.join(", ")]);
    let buttons = [
        gpui::PromptButton::cancel(t("browser.action.cancel")),
        gpui::PromptButton::destructive(t("browser.settings.profiles.delete")),
    ];
    let owner = window.window_handle().window_id();
    let answer = crate::ui::dialogs::for_person(|| {
        window.prompt(gpui::PromptLevel::Warning, title, Some(&message), &buttons, cx)
    });
    window
        .spawn(cx, async move |cx| {
            let reply = answer.await.ok();
            cx.update(|_, cx| {
                if profile_reply(owner, current_settings(cx), reply) != Some(1) {
                    return;
                }
                // Asked again at the answer: a Space may have taken one of them meanwhile.
                let still = unused_profiles(cx);
                if let Some(store) = profile_store() {
                    for profile in unused.iter().filter(|profile| still.contains(profile)) {
                        if store.delete_profile(profile.directory_name.clone()) {
                            prefs::remove_profile_settings(&profile.directory_name);
                        }
                    }
                    crate::profiles::refresh();
                }
                refresh(cx);
            })
            .ok();
        })
        .detach();
}

/// A profile's ad-blocking extensions as the engine lists them, by id and name, with whether each is on.
fn ad_blocking_extensions(directory: &str, cx: &App) -> Vec<(String, String, bool)> {
    let Some((engine, _)) = crate::ui::window::windows::engine(cx) else { return Vec::new() };
    crate::profiles::directory(directory)
        .and_then(|path| engine.installed_extensions(&path))
        .map(|json| crate::extensions::parse(&json))
        .unwrap_or_default()
        .into_iter()
        .filter(|extension| openarc_core::content_blocking::profiles::is_ad_blocking_extension(extension.id.clone()))
        .map(|extension| (extension.id, extension.name, extension.enabled))
        .collect()
}

/// Ad Blocker, as the Mac app's `adBlockerPicker`: the built-in blocker, one of the profile's ad-blocking extensions,
/// or none. Keep its explanatory text with the picker, clear of the profile actions.
fn ad_blocker_row(directory: &str, colors: &Colors, window: &Window, cx: &App) -> Option<AnyElement> {
    use openarc_core::content_blocking::profiles::{
        CoreProfileAdBlocker, CoreProfileExtension, choose_ad_blocker, current_ad_blocker,
    };
    let extensions = ad_blocking_extensions(directory, cx);
    if extensions.is_empty() {
        return None;
    }
    let core: Vec<CoreProfileExtension> =
        extensions.iter().map(|(id, _, enabled)| CoreProfileExtension { id: id.clone(), enabled: *enabled }).collect();
    let builtin_on = crate::content_blocking::stored_settings().blocks_ads
        && !crate::content_blocking::ad_blocker_off_profiles().iter().any(|off| off == directory);
    let choices: Vec<CoreProfileAdBlocker> = std::iter::once(CoreProfileAdBlocker { extension_id: None, none: false })
        .chain(extensions.iter().map(|(id, ..)| CoreProfileAdBlocker { extension_id: Some(id.clone()), none: false }))
        .chain(std::iter::once(CoreProfileAdBlocker { extension_id: None, none: true }))
        .collect();
    let titles: Vec<String> = std::iter::once(t("browser.settings.profiles.ad_blocker.built_in"))
        .chain(extensions.iter().map(|(_, name, _)| name.clone()))
        .chain(std::iter::once(t("browser.settings.profiles.ad_blocker.none")))
        .collect();
    let selected =
        current_ad_blocker(builtin_on, core.clone()).and_then(|current| choices.iter().position(|c| *c == current));
    let profile = directory.to_owned();
    let popup = controls::popup(
        format!("browser.settings.profile.ad-blocker.{directory}"),
        t("browser.settings.profiles.ad_blocker"),
        titles,
        selected,
        true,
        colors,
        window,
        move |index, _, cx| {
            let Some(choice) = choices.get(index).cloned() else { return };
            let change = choose_ad_blocker(choice, core.clone());
            let Some((engine, _)) = crate::ui::window::windows::engine(cx) else { return };
            let Some(path) = crate::profiles::directory(&profile) else { return };
            let mut settings = crate::content_blocking::stored_settings();
            let old_off = crate::content_blocking::ad_blocker_off_profiles();
            let directories = crate::profiles::profiles().into_iter().map(|profile| profile.directory_name);
            let (ads, off) = change.builtin_settings(
                &profile,
                settings.blocks_ads,
                old_off.clone(),
                directories.chain(std::iter::once(crate::profiles::WINDOW_PROFILE.to_owned())),
            );
            // When replacing an extension, install the built-in choice first. Restore both
            // preferences if the engine refuses to turn off an extension.
            let builtin_ads = settings.blocks_ads;
            let mut write_builtin = |ads, off: &[String]| {
                openarc_native::set_defaults_strings(crate::content_blocking::AD_BLOCKER_OFF_PROFILES, off);
                if settings.blocks_ads != ads {
                    settings.blocks_ads = ads;
                    super::general::save_blocking(settings.clone(), cx);
                } else {
                    crate::content_blocking::reload_settings();
                }
            };
            if change.builtin_on {
                write_builtin(ads, &off);
            }
            if !change.apply_extensions(|id, enabled| engine.set_extension_enabled(&path, id, enabled)) {
                if change.builtin_on {
                    write_builtin(builtin_ads, &old_off);
                }
            } else if !change.builtin_on {
                write_builtin(ads, &off);
            }
            refresh(cx);
        },
    );
    // No running blocker selects the explicit “None” entry. Only a mix leaves the menu unchecked.
    let detail = selected.is_none().then(|| t("browser.settings.profiles.ad_blocker.several"));
    Some(
        controls::setting_row(t("browser.settings.profiles.ad_blocker"), detail, popup, colors)
            .pl(px(34.))
            .into_any_element(),
    )
}

fn open_profile(directory: String, cx: &mut App) {
    let Some(handle) = cx.try_global::<super::OpenWindow>().and_then(|open| open.0) else { return };
    cx.defer(move |cx| {
        if cx.try_global::<super::OpenWindow>().and_then(|open| open.0) != Some(handle) {
            return;
        }
        let message = crate::ui::window::windows::open_profile(&directory, cx).err().map(|error| {
            log::error!("cannot open profile: {error:#}");
            t("browser.settings.profiles.open_failed")
        });
        handle
            .update(cx, |view, _, cx| {
                view.profile_message = message;
                view.saved_space_profiles = None;
                cx.notify();
            })
            .ok();
    });
}

/// The least a profile's name keeps beside its buttons.
const PROFILE_NAME_WIDTH: f32 = 140.;

fn profile_rows(
    owner: &str,
    colors: &Colors,
    unused: &[openarc_core::profiles::CoreProfile],
    can_back_up: bool,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let icon = symbols::symbol("person.crop.circle", 13., Weight::Regular);
    crate::profiles::profiles()
        .into_iter()
        .map(|profile| {
            let directory = profile.directory_name.clone();
            let name = crate::profiles::name(&profile);
            let current = directory == owner;
            let label = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(div().size(px(24.)).flex().items_center().justify_center().child(
                    svg().path(icon.path.clone()).w(icon.size.width).h(icon.size.height).text_color(colors.label),
                ))
                .child(
                    controls::spoken(
                        format!("browser.settings.profile.name.{directory}"),
                        name.clone(),
                        controls::title_detail(
                            name.clone(),
                            current.then(|| t("browser.settings.profiles.current_profile")),
                            colors,
                        ),
                    )
                    .when(current, |label| label.aria_value(t("browser.settings.profiles.current_profile")))
                    .flex_1(),
                );
            let mut actions = div().flex().flex_row().items_center().gap(px(8.));
            if !current {
                let directory = directory.clone();
                actions = actions.child(controls::button(
                    format!("browser.settings.profile.open.{directory}"),
                    t("browser.settings.profiles.open_profile"),
                    crate::ui::window::windows::can_open_profile(&directory, cx),
                    colors,
                    move |_, cx| open_profile(directory.clone(), cx),
                ));
            }
            let renamed = (directory.clone(), profile.name.clone(), name.clone());
            actions = actions.child(controls::button(
                format!("browser.settings.profile.rename.{directory}"),
                t("browser.settings.profiles.rename"),
                true,
                colors,
                move |window, cx| {
                    if !crate::ui::dialogs::can_prompt(window) {
                        return;
                    }
                    let owner = window.window_handle().window_id();
                    let (directory, current_name, shown) = renamed.clone();
                    window
                        .spawn(cx, async move |cx| {
                            let reply = crate::ui::dialogs::profile_name_prompt(
                                cx,
                                &t("browser.settings.profiles.rename_prompt.title"),
                                &shown,
                                &t("browser.settings.profiles.rename_prompt.confirm"),
                                &t("browser.action.cancel"),
                            )
                            .await;
                            cx.update(|_, cx| {
                                let Some(name) = profile_reply(owner, current_settings(cx), reply) else { return };
                                if let Some(store) = profile_store() {
                                    store.rename_profile(directory, current_name, name);
                                    crate::profiles::refresh();
                                    cx.refresh_windows();
                                }
                                refresh(cx);
                            })
                            .ok();
                        })
                        .detach();
                },
            ));
            let backed_up = (directory.clone(), name.clone());
            actions = actions.child(controls::button(
                format!("browser.settings.profile.backup.{directory}"),
                t("browser.settings.profiles.back_up"),
                can_back_up,
                colors,
                move |_, cx| back_up(&backed_up.0, &backed_up.1, cx),
            ));
            let deleted = directory.clone();
            let can_delete = unused.contains(&profile);
            actions = actions.child(
                controls::button(
                    format!("browser.settings.profile.delete.{directory}"),
                    t("browser.settings.profiles.delete"),
                    can_delete,
                    colors,
                    move |window, cx| {
                        let unused = unused_profiles(cx);
                        if let Some(profile) = unused.into_iter().find(|profile| profile.directory_name == deleted) {
                            let title = tf("browser.delete_container.title", &[&crate::profiles::name(&profile)]);
                            confirm_deleting(vec![profile], &title, window, cx);
                        }
                    },
                )
                .when(can_delete, |button| button.text_color(controls::SystemColor::Red.rgba(colors.dark))),
            );
            div()
                .flex()
                .flex_col()
                .child(
                    // Under the name where a language's buttons leave it no room.
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(16.))
                        .gap_y(px(6.))
                        .py(px(8.))
                        .child(label.flex_1().min_w(px(PROFILE_NAME_WIDTH)))
                        .child(actions.flex_none().ml_auto()),
                )
                .children(ad_blocker_row(&directory, colors, window, cx))
                .into_any_element()
        })
        .collect()
}

/// Zips the profile's folder into the user data folder's `Backups`, then shows it in Finder.
fn back_up(directory: &str, name: &str, cx: &mut App) {
    if backing_up(cx).is_some() {
        return;
    }
    let Some(root) = crate::profiles::root() else { return };
    cx.set_global(ProfileBackup(Some(directory.to_owned())));
    refresh(cx);
    let version =
        openarc_native::settings::info_string("CFBundleShortVersionString").unwrap_or_else(|| "unknown".to_owned());
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|now| now.as_secs_f64()).unwrap_or(0.);
    let (directory, name) = (directory.to_owned(), name.to_owned());
    let task = cx.background_executor().spawn(async move {
        openarc_core::profiles::create_backup(&root, &root.join("Backups"), &directory, &name, &version, now)
            .map_err(|error| error.to_string())
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            cx.set_global(ProfileBackup(None));
            let message = match result {
                Ok(path) => {
                    openarc_native::settings::reveal(&path.to_string_lossy());
                    tf(
                        "browser.settings.profiles.backup_created",
                        &[&path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()],
                    )
                }
                Err(error) => tf("browser.settings.profiles.backup_failed", &[&error]),
            };
            if let Some(handle) = cx.try_global::<super::OpenWindow>().and_then(|open| open.0) {
                handle
                    .update(cx, |view, _, cx| {
                        view.profile_message = Some(message);
                        cx.notify();
                    })
                    .ok();
            }
        });
    })
    .detach();
}

fn search_rows(profile: &str, pages: DataPages, colors: &Colors, window: &Window) -> Vec<AnyElement> {
    let settings = prefs::profile_settings(profile);
    let suggestions = {
        let profile = profile.to_owned();
        let title = t("browser.settings.search_suggestions");
        let control = controls::switch(
            "browser.settings.search-suggestions",
            title.clone(),
            settings.search_suggestions,
            true,
            colors,
            move |on, _, cx| {
                prefs::update_profile_settings(&profile, |settings| settings.search_suggestions = on);
                refresh(cx);
            },
        );
        controls::setting_row(title, None, control, colors).into_any_element()
    };
    let mut rows = vec![
        profile_picker(
            "search-engine",
            "browser.settings.search_engine",
            profile,
            prefs::SEARCH_ENGINES,
            &settings.search_engine,
            colors,
            window,
            |settings, value| settings.search_engine = value,
        ),
        suggestions,
        toggle(
            "instant-answers",
            "browser.settings.instant_answers",
            None,
            key::INSTANT_ANSWERS,
            true,
            colors,
            |_, _| {},
        ),
    ];
    let (provider, _, _) = prefs::ai_search_provider();
    rows.push(picker(
        "ai-search-provider",
        "browser.settings.ai_search_provider",
        None,
        prefs::AI_SEARCH_PROVIDERS.iter().map(|(_, id, title)| ((*id).to_owned(), t(title))).collect(),
        prefs::AI_SEARCH_PROVIDERS.iter().position(|(value, ..)| *value == provider),
        true,
        colors,
        window,
        |id, _| prefs::set_text(key::AI_SEARCH_PROVIDER, Some(id)),
    ));
    // Other engines use the search picker and editable site searches in this pane.
    if pages == DataPages::Chromium {
        rows.push(controls::link_row(
            "browser.settings.manage-search",
            t("browser.settings.manage_search"),
            colors,
            data_page(profile, SEARCH_ENGINES_URL),
        ));
    }
    rows
}

/// The stored site searches, or the built-in ones when none are stored.
pub(crate) fn site_searches() -> Vec<CoreSiteSearch> {
    prefs::data(key::SITE_SEARCHES)
        .and_then(|data| openarc_core::preferences::site_searches_read(data.into()))
        .map(|searches| searches.into_iter().map(openarc_core::site_search::with_current_default_color).collect())
        .unwrap_or_else(|| {
            // Each call would make new ids, and an edit finds its search by the id its row was drawn with.
            static DEFAULTS: std::sync::LazyLock<Vec<CoreSiteSearch>> =
                std::sync::LazyLock::new(openarc_core::site_search::defaults);
            DEFAULTS.clone()
        })
}

fn save_site_searches(searches: Vec<CoreSiteSearch>) {
    let data = openarc_core::preferences::site_searches_write(searches);
    prefs::set_data(key::SITE_SEARCHES, Some(&data));
}

fn update_site_search(id: &str, change: impl FnOnce(&mut CoreSiteSearch)) {
    let mut searches = site_searches();
    if let Some(search) = searches.iter_mut().find(|search| search.id == id) {
        change(search);
        save_site_searches(searches);
    }
}

fn site_search_rows(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let searches = site_searches();
    let live: Vec<String> = searches
        .iter()
        .flat_map(|search| ["name", "keyword", "url"].map(|field| format!("site-search.{}.{field}", search.id)))
        .collect();
    view.drop_fields_except("site-search.", &live);
    let mut rows = vec![controls::note(t("browser.settings.site_search.detail"), colors)];
    if !searches.is_empty() {
        let title = |text: String, width: Option<f32>| {
            div().when_some(width, |title, width| title.w(px(width)).flex_none()).child(controls::text(
                text,
                11.,
                FontWeight::MEDIUM,
                colors.tertiary,
            ))
        };
        rows.push(
            div()
                .py(px(6.))
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(title(t("browser.settings.site_search.name"), Some(SITE_SEARCH_NAME_WIDTH)))
                .child(title(t("browser.settings.site_search.keyword"), Some(SITE_SEARCH_KEYWORD_WIDTH)))
                .child(title(t("browser.settings.site_search.url"), None))
                .into_any_element(),
        );
    }
    for search in &searches {
        rows.push(site_search_row(view, search, colors, cx));
    }
    let add = controls::button(
        "browser.settings.site-search.add",
        t("browser.settings.site_search.add"),
        true,
        colors,
        |_, cx| {
            let mut searches = site_searches();
            searches.push(CoreSiteSearch {
                id: crate::session::new_id(),
                name: String::new(),
                keyword: String::new(),
                url_template: String::new(),
                color_hex: None,
            });
            save_site_searches(searches);
            refresh(cx);
        },
    );
    let restore = controls::button(
        "browser.settings.site-search.restore",
        t("browser.settings.site_search.restore_defaults"),
        true,
        colors,
        |_, cx| {
            let current = site_searches();
            let mut searches = current.clone();
            for site in openarc_core::site_search::defaults() {
                let present = current.iter().any(|search| {
                    openarc_core::site_search::normalized_keyword(&search.keyword)
                        == openarc_core::site_search::normalized_keyword(&site.keyword)
                        || openarc_core::site_search::same_address(&search.url_template, &site.url_template)
                });
                if !present {
                    searches.push(CoreSiteSearch { id: crate::session::new_id(), ..site });
                }
            }
            save_site_searches(searches);
            refresh(cx);
        },
    );
    // Import From: the Chromium and Firefox browsers with a profile here.
    let locations = super::advanced::import_locations();
    let sources: Vec<_> = openarc_core::import::CoreImportSource::ALL
        .into_iter()
        .filter(|source| !site_search_directories(*source, &locations).is_empty())
        .collect();
    let mut titles = vec![t("browser.settings.site_search.import")];
    titles.extend(sources.iter().map(|source| source.browser_name().to_owned()));
    let import = controls::popup(
        "browser.settings.site-search.import",
        t("browser.settings.site_search.import"),
        titles,
        Some(0),
        true,
        colors,
        window,
        move |index, _, cx| {
            let Some(source) = index.checked_sub(1).and_then(|index| sources.get(index).copied()) else { return };
            import_site_searches(source, cx);
        },
    );
    rows.push(
        div().py(px(8.)).flex().flex_row().gap(px(8.)).child(add).child(restore).child(import).into_any_element(),
    );
    rows
}

/// `BrowserSiteSearchImport`: the keyword searches of these Chromium or Firefox profiles, the first one's winning a shared
/// keyword, merged into the stored ones. `None` when none of them has a `Web Data` file, else how many came.
pub(crate) fn import_site_searches_from(directories: &[std::path::PathBuf]) -> Option<usize> {
    let mut directories = directories.to_vec();
    // Default first: its search wins a keyword two profiles share.
    directories.sort_by_key(|directory| directory.file_name().is_none_or(|name| name != "Default"));
    let mut found = false;
    let mut imported: Vec<CoreSiteSearch> = Vec::new();
    for directory in &directories {
        let Some(keywords) = openarc_core::import::profile_keywords(directory) else { continue };
        found = true;
        for keyword in keywords {
            let Some(search) = openarc_core::site_search::from_chromium(
                keyword.name.as_deref(),
                keyword.keyword.as_deref(),
                keyword.url.as_deref(),
            ) else {
                continue;
            };
            let key = openarc_core::site_search::normalized_keyword(&search.keyword);
            if !imported.iter().any(|other| openarc_core::site_search::normalized_keyword(&other.keyword) == key) {
                imported.push(search);
            }
        }
    }
    if !found {
        return None;
    }
    if !imported.is_empty() {
        save_site_searches(openarc_core::site_search::merge(&imported, &site_searches()));
    }
    Some(imported.len())
}

/// The profiles of a browser that has site searches.
fn site_search_directories(
    source: openarc_core::import::CoreImportSource,
    locations: &openarc_core::import::CoreImportLocations,
) -> Vec<std::path::PathBuf> {
    use openarc_core::import::CoreImportEngine;
    match source.engine() {
        CoreImportEngine::Chromium => source.chromium_profile_directories(locations),
        CoreImportEngine::Firefox => {
            source.import_profiles(locations).into_iter().map(|profile| profile.directory.into()).collect()
        }
        CoreImportEngine::Safari | CoreImportEngine::Orion => Vec::new(),
    }
}

/// Import From ▸ a browser: its profiles' site searches, and an alert saying what came.
fn import_site_searches(source: openarc_core::import::CoreImportSource, cx: &mut App) {
    let directories = site_search_directories(source, &super::advanced::import_locations());
    let message = match import_site_searches_from(&directories) {
        None => t("browser.settings.site_search.import.missing"),
        Some(0) => t("browser.settings.site_search.import.nothing"),
        Some(count) => tf("browser.settings.site_search.import.result", &[&count.to_string()]),
    };
    refresh(cx);
    cx.defer(move |cx| {
        crate::ui::dialogs::alert_then(
            cx,
            &t("browser.settings.site_search"),
            &message,
            &[crate::ui::settings::ts("browser.js_dialog.ok")],
            |_, _| {},
        );
    });
}

fn site_search_row(
    view: &mut SettingsWindow,
    search: &CoreSiteSearch,
    colors: &Colors,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let id = search.id.clone();
    let field = |view: &mut SettingsWindow,
                 name: &str,
                 text: &str,
                 placeholder: String,
                 cx: &mut Context<SettingsWindow>,
                 set: fn(&mut CoreSiteSearch, &str)| {
        let id = id.clone();
        view.field(
            &format!("site-search.{id}.{name}"),
            text,
            &placeholder,
            colors,
            move |text, _| {
                update_site_search(&id, |search| set(search, text));
            },
            cx,
        )
    };
    let name = field(view, "name", &search.name, t("browser.settings.site_search.name"), cx, |search, text| {
        search.name = text.to_owned()
    });
    let keyword =
        field(view, "keyword", &search.keyword, t("browser.settings.site_search.keyword"), cx, |search, text| {
            search.keyword = text.to_owned()
        });
    let url = field(view, "url", &search.url_template, t("browser.settings.site_search.url"), cx, |search, text| {
        search.url_template = text.to_owned()
    });
    let secondary = colors.secondary;
    url.update(cx, |field, _| field.text_color = secondary.into());
    // The rows look alike to a screen reader and an agent unless each control names its site.
    let site = if search.name.is_empty() { &search.keyword } else { &search.name };
    let labeled = |label: String| if site.is_empty() { label } else { format!("{site}: {label}") };
    for (field, key, label) in [
        (&name, "name", "browser.settings.site_search.name"),
        (&keyword, "keyword", "browser.settings.site_search.keyword"),
        (&url, "url", "browser.settings.site_search.url"),
    ] {
        let label = labeled(t(label));
        field.update(cx, |field, _| field.name(format!("browser.settings.site-search.{id}.{key}"), label));
    }
    let minus = symbols::symbol("minus.circle", 13., Weight::Regular);
    let removed = id.clone();
    let remove = div()
        .id("browser.settings.site-search.remove")
        .role(gpui::Role::Button)
        .accessibility_id("browser.settings.site-search.remove")
        .aria_label(labeled(t("browser.settings.site_search.remove")))
        .flex_none()
        .child(svg().path(minus.path).w(minus.size.width).h(minus.size.height).text_color(colors.secondary))
        .on_click(move |_, _, cx: &mut App| {
            let mut searches = site_searches();
            searches.retain(|search| search.id != removed);
            save_site_searches(searches);
            refresh(cx);
        });
    let quaternary = if colors.dark {
        gpui::Rgba { r: 1., g: 1., b: 1., a: 0.1 }
    } else {
        gpui::Rgba { r: 0., g: 0., b: 0., a: 0.1 }
    };
    div()
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .w(px(SITE_SEARCH_NAME_WIDTH))
                .flex_none()
                .text_size(px(13.))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .child(name),
        )
        .child(
            div()
                .w(px(SITE_SEARCH_KEYWORD_WIDTH))
                .flex_none()
                .px(px(6.))
                .py(px(3.))
                .rounded(px(6.))
                .bg(quaternary)
                .text_size(px(12.))
                .font_family(crate::ui::easel_editor::MONO_FAMILY)
                .line_height(px(15.))
                .child(keyword),
        )
        .child(div().flex_1().min_w_0().text_size(px(12.)).line_height(px(15.)).text_color(colors.secondary).child(url))
        .child(remove)
        .id(SharedString::from(format!("site-search-{}", search.id)))
        .into_any_element()
}

/// A native menu can reply after either window closes. Resolve the original browser again,
/// never a replacement window or whichever profile is now in front.
fn archival_reply<Id: Eq, Owner, Store>(
    dialog: Id,
    current: Option<Id>,
    owner: Option<Owner>,
    resolve: impl FnOnce(Owner) -> Option<Store>,
) -> Option<Store> {
    profile_reply(dialog, current, owner).and_then(resolve)
}

/// Temporary tabs: archive after a time or never, kept with the session as the Mac app keeps them; a profile with an
/// account has the synced setting instead (Off, or a time), which sync's expiry follows on every device.
pub(super) fn temporary_tab_rows(
    view: &SettingsWindow,
    colors: &Colors,
    window: &Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    use crate::ui::window::auto_archive::{LIFETIMES, LOCAL_ARCHIVAL_OFF, TEMPORARY_TAB_LIFETIME};
    use crate::ui::window::windows;
    let owner = view.owner_window;
    let storage = owner.and_then(|handle| windows::window_storage(handle, cx));
    let dialog = window.window_handle().window_id();
    let current_storage = move |cx: &App| {
        archival_reply(dialog, current_settings(cx), owner, |handle| windows::window_storage(handle, cx))
    };
    let lifetime_title = |value: &str| t(&format!("browser.settings.temporary_tabs.lifetime.{value}"));
    let store = storage.as_ref().and_then(|storage| storage.core_store());
    // A store that cannot say whether it syncs counts as synced, as the Mac app's `usesSynchronizedAutomaticArchival`.
    let synchronized = store.as_ref().is_some_and(|store| !matches!(store.sync_owner(), Ok(None)));
    if synchronized {
        let settings = store.as_ref().and_then(|store| store.load_automatic_tab_archival_settings().ok());
        let mut options = vec![(String::new(), t("browser.settings.automatic_archival.off"))];
        options.extend(LIFETIMES.iter().map(|value| {
            let title =
                if *value == "30d" { t("browser.settings.automatic_archival.30d") } else { lifetime_title(value) };
            ((*value).to_owned(), title)
        }));
        let selected = settings.as_ref().map(|settings| {
            let lifetime = settings.lifetime.as_deref().unwrap_or("30d");
            if settings.enabled { options.iter().position(|(value, _)| value == lifetime).unwrap_or(0) } else { 0 }
        });
        let account = store.as_ref().and_then(|store| store.sync_owner().ok().flatten());
        let picker = picker(
            "automatic-tab-archival",
            "browser.settings.temporary_tabs.lifetime_label",
            None,
            options,
            selected,
            account.is_some() && settings.is_some(),
            colors,
            window,
            move |value, cx| {
                let Some(store) = current_storage(cx).and_then(|storage| storage.core_store()) else { return };
                if account.is_none() || store.sync_owner().ok().flatten() != account {
                    return;
                }
                let Ok(settings) = store.load_automatic_tab_archival_settings() else { return };
                let current = settings.lifetime;
                let lifetime =
                    if value.is_empty() { current.unwrap_or_else(|| "30d".to_owned()) } else { value.to_owned() };
                if let Err(error) = store.save_automatic_tab_archival(!value.is_empty(), lifetime) {
                    log::error!("automatic archival not saved: {error}");
                }
                crate::ui::sync::request_expiry_sweep(cx);
            },
        );
        return vec![picker, controls::note(t("browser.settings.automatic_archival.sync_description"), colors)];
    }
    let off = storage.as_ref().is_none_or(|storage| {
        crate::ui::window::auto_archive::local_archival_off(
            storage.preference(LOCAL_ARCHIVAL_OFF),
            storage.preference(TEMPORARY_TAB_LIFETIME),
        )
    });
    let lifetime = storage
        .as_ref()
        .and_then(|storage| storage.preference(TEMPORARY_TAB_LIFETIME))
        .filter(|value| LIFETIMES.contains(&value.as_str()))
        .unwrap_or_else(|| "30d".to_owned());
    let mut options = vec![(String::new(), t("browser.settings.automatic_archival.never"))];
    options.extend(LIFETIMES.iter().map(|value| ((*value).to_owned(), lifetime_title(value))));
    let selected = if off { Some(0) } else { options.iter().position(|(value, _)| *value == lifetime) };
    let picker = picker(
        "temporary-tab-lifetime",
        "browser.settings.temporary_tabs.lifetime_label",
        None,
        options,
        selected,
        storage.is_some(),
        colors,
        window,
        move |value, cx| {
            let Some(storage) = current_storage(cx) else { return };
            if storage.core_store().is_some_and(|store| !matches!(store.sync_owner(), Ok(None))) {
                return;
            }
            storage.set_preference(LOCAL_ARCHIVAL_OFF, Some(if value.is_empty() { "1" } else { "0" }));
            if !value.is_empty() {
                storage.set_preference(TEMPORARY_TAB_LIFETIME, Some(value));
            }
            // A shorter time archives what is already past it, as the Mac app's `setLocalAutomaticArchival` does.
            windows::archive_expired_today_tabs(&storage, cx);
        },
    );
    // The note leads to the choice.
    vec![controls::note(t("browser.settings.temporary_tabs.description"), colors), picker]
}

/// The profile's download folder: the chosen one while it exists, else Downloads (`BrowserDownloadLocation`).
fn download_folder(profile: &str) -> (String, bool) {
    let (folder, custom) = crate::ui::downloads::folder_of(profile);
    (folder.to_string_lossy().into_owned(), custom)
}

fn download_location_row(profile: &str, colors: &Colors) -> AnyElement {
    let (folder, custom) = download_folder(profile);
    let profile = profile.to_owned();
    let reset_profile = profile.clone();
    let home = crate::ui::downloads::home().to_string_lossy().into_owned();
    let shown = match folder.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => folder.clone(),
    };
    let label = controls::title_detail(t("browser.settings.download_location"), None, colors)
        .child(controls::text(shown, 12., FontWeight::NORMAL, colors.secondary).truncate());
    let mut buttons = div().flex().flex_row().gap(px(8.));
    if custom {
        buttons = buttons.child(controls::button(
            "browser.settings.download-location.reset",
            t("browser.settings.download_location.reset"),
            true,
            colors,
            move |_, cx| {
                prefs::update_profile_settings(&reset_profile, |settings| settings.download_directory.clear());
                refresh(cx);
            },
        ));
    }
    buttons = buttons.child(controls::button(
        "browser.settings.download-location.choose",
        t("browser.settings.choose"),
        true,
        colors,
        move |window, cx| {
            let owner = window.window_handle().window_id();
            let profile = profile.clone();
            let prompt = t("browser.settings.choose");
            #[cfg(target_os = "macos")]
            let chosen = {
                let start = folder.clone();
                async move {
                    openarc_native::settings::choose_directory(&start, Some(&prompt)).map(std::path::PathBuf::from)
                }
            };
            #[cfg(not(target_os = "macos"))]
            let chosen = {
                let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(prompt.into()),
                });
                async move { paths.await.ok()?.ok()??.into_iter().next() }
            };
            window
                .spawn(cx, async move |cx| {
                    let Some(path) = chosen.await else { return };
                    cx.update(|_, cx| {
                        let Some(path) = profile_reply(owner, current_settings(cx), Some(path)) else { return };
                        if profile != crate::profiles::WINDOW_PROFILE
                            && !crate::profiles::profiles().iter().any(|item| item.directory_name == profile)
                        {
                            return;
                        }
                        prefs::update_profile_settings(&profile, |settings| {
                            settings.download_directory = path.to_string_lossy().into_owned()
                        });
                        refresh(cx);
                    })
                    .ok();
                })
                .detach();
        },
    ));
    controls::row(label, buttons).into_any_element()
}

/// The keychain service of the window profile's saved items, as the Mac app names it (`BrowserKeychain*Store`), with
/// a copy's runtime suffix (`BrowserRuntimeIdentity.keychainService`).
fn keychain_service(kind: &str, owner: &str) -> String {
    let service = format!("com.levochkaa.OpenArc.{kind}.{owner}");
    match crate::session::runtime_suffix(crate::launch::args()) {
        Some(suffix) => format!("{service}.runtime-{suffix}"),
        None => service,
    }
}

fn empty_note(key: &str, colors: &Colors) -> AnyElement {
    controls::text(t(key), 13., FontWeight::NORMAL, colors.secondary).into_any_element()
}

/// A profile's addresses or cards: one keychain item of JSON, `[{"fields": {...}}]`.
pub(crate) fn saved_fields(kind: &str, owner: &str) -> Vec<HashMap<String, String>> {
    let Some(data) = openarc_native::settings::keychain_data(&keychain_service(kind, owner), kind) else {
        return Vec::new();
    };
    let items: Vec<serde_json::Value> = serde_json::from_slice(&data).unwrap_or_default();
    items.into_iter().filter_map(|item| serde_json::from_value(item.get("fields")?.clone()).ok()).collect()
}

pub(crate) fn save_fields(kind: &str, owner: &str, items: &[HashMap<String, String>]) {
    let service = keychain_service(kind, owner);
    if items.is_empty() {
        openarc_native::settings::set_keychain_data(&service, kind, "", None);
        return;
    }
    let json: Vec<serde_json::Value> = items.iter().map(|fields| serde_json::json!({ "fields": fields })).collect();
    let data = serde_json::to_vec(&json).unwrap_or_default();
    openarc_native::settings::set_keychain_data(&service, kind, &format!("OpenArc: {kind}"), Some(&data));
}

fn field_rows(
    owner: &str,
    kind: &'static str,
    empty: &str,
    summary: fn(HashMap<String, String>) -> String,
    colors: &Colors,
) -> Vec<AnyElement> {
    let items = saved_fields(kind, owner);
    if items.is_empty() {
        return vec![empty_note(empty, colors)];
    }
    items
        .iter()
        .enumerate()
        .map(|(index, fields)| {
            let owner = owner.to_owned();
            let delete = controls::button(
                format!("browser.settings.{kind}.delete"),
                t("browser.password.delete"),
                true,
                colors,
                move |_, cx| {
                    let mut items = saved_fields(kind, &owner);
                    if index < items.len() {
                        items.remove(index);
                    }
                    save_fields(kind, &owner, &items);
                    refresh(cx);
                },
            );
            controls::keyed(
                SharedString::from(format!("{kind}-{index}")),
                controls::row(controls::text(summary(fields.clone()), 13., FontWeight::NORMAL, colors.label), delete),
            )
        })
        .collect()
}

fn address_rows(owner: &str, colors: &Colors) -> Vec<AnyElement> {
    field_rows(owner, "addresses", "browser.address.none_saved", openarc_core::autofill::address_summary, colors)
}

fn card_rows(owner: &str, colors: &Colors) -> Vec<AnyElement> {
    field_rows(owner, "cards", "browser.card.none_saved", openarc_core::autofill::card_summary, colors)
}

#[cfg(test)]
mod tests {
    use super::{DataPages, EngineKind, approved_store, archival_reply, available_profiles, profile_reply};
    use openarc_core::profiles::{CoreProfile, CoreProfileStore};

    #[test]
    fn site_searches_keep_their_ids_until_they_are_saved() {
        let ids = || super::site_searches().into_iter().map(|search| search.id).collect::<Vec<_>>();
        assert_eq!(ids(), ids());
    }

    #[test]
    fn only_chromium_opens_settings_urls_and_only_supported_stores_can_be_cleared() {
        let chromium = DataPages::for_engine(EngineKind::Chrome);
        let system = DataPages::for_engine(EngineKind::WebKit);
        assert_eq!(chromium, DataPages::Chromium);
        assert_eq!(system, DataPages::SystemView);
        let ladybird = DataPages::for_engine(EngineKind::Ladybird);
        let none = DataPages::for_engine(EngineKind::None);
        for directory in ["Default", "Profile 1"] {
            assert!(chromium.can_clear(directory) && system.can_clear(directory));
            assert_eq!(ladybird.can_clear(directory), directory == "Default");
            assert!(!none.can_clear(directory));
        }
    }

    #[test]
    fn clearing_requires_explicit_consent_to_the_same_store_and_window() {
        let key = "/test/Profile 1";
        for reply in [None, Some(0), Some(1), Some(2)] {
            let allowed = |owner, current| approved_store(7, owner, reply, key, current);
            assert_eq!(allowed(Some(7), Some(key)), reply == Some(1));
            assert!(!allowed(Some(8), Some(key)));
            assert!(!allowed(None, Some(key)));
            assert!(!allowed(Some(7), None));
            assert!(!allowed(Some(7), Some("/test/Default")));
        }
        assert!(!approved_store(7, Some(7), Some(1), "", Some("")));
    }

    #[test]
    fn the_download_folder_reply_cannot_cross_settings_windows() {
        let directory = std::path::Path::new("Downloads");
        assert_eq!(profile_reply(7, Some(7), Some(directory)), Some(directory));
        assert_eq!(profile_reply(7, Some(8), Some(directory)), None);
        assert_eq!(profile_reply(7, None, Some(directory)), None);
        assert_eq!(profile_reply(7, Some(7), None::<&std::path::Path>), None);
    }

    #[test]
    fn archive_picker_keeps_its_browser_and_ignores_late_replies() {
        let read = |dialog, owner, windows: &[(u32, &'static str)]| {
            archival_reply(7, dialog, owner, |id| {
                windows.iter().find(|(window, _)| *window == id).map(|(_, lifetime)| *lifetime)
            })
        };
        let windows = [(2, "7d"), (1, "24h")];
        assert_eq!(read(Some(7), Some(1), &windows), Some("24h"));
        assert_eq!(read(Some(7), Some(2), &windows), Some("7d"));
        assert_eq!(read(None, Some(1), &windows), None);
        assert_eq!(read(Some(8), Some(1), &windows), None);
        assert_eq!(read(Some(7), None, &windows), None);
        assert_eq!(read(Some(7), Some(1), &[(2, "7d"), (3, "24h")]), None);
    }

    #[test]
    fn deletion_requires_the_second_button_from_the_original_settings_window() {
        for answer in [None, Some(0), Some(1), Some(2)] {
            let accepted = |window| profile_reply(7, window, answer) == Some(1);
            assert_eq!(accepted(Some(7)), answer == Some(1));
            assert!(!accepted(None));
            assert!(!accepted(Some(8)));
        }
    }

    #[test]
    fn profile_name_is_written_only_for_a_valid_reply_to_the_original_window() {
        let root = std::env::temp_dir().join(format!("openarc-rename-{}", crate::session::new_id()));
        std::fs::create_dir(&root).unwrap();
        let store = CoreProfileStore::new(root.to_string_lossy().into_owned());
        let profile = store.create_profile(Some("Before".into()));
        let rename = |current, answer: Option<&str>| {
            profile_reply(7, current, answer).is_some_and(|name| {
                store.rename_profile(profile.directory_name.clone(), profile.name.clone(), name.to_owned())
            })
        };
        assert!(!rename(Some(7), None));
        assert!(!rename(Some(7), Some("")));
        assert!(!rename(Some(7), Some("  ")));
        assert!(!rename(None, Some("Closed")));
        assert!(!rename(Some(8), Some("Replacement")));
        assert_eq!(store.profile(profile.directory_name.clone()), Some(profile.clone()));
        assert!(rename(Some(7), Some("  After  ")));
        assert_eq!(store.profile(profile.directory_name).unwrap().name, "After");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn confirmation_protects_profiles_taken_by_saved_or_live_spaces_since_the_prompt() {
        let profiles = ["Default", "Profile 1", "Profile 2", "Profile 3", "Profile 4"]
            .map(|name| CoreProfile { directory_name: name.into(), name: name.into() });
        let asked = available_profiles(profiles.to_vec(), &[], |name| name == "Profile 4");
        let still = available_profiles(profiles.to_vec(), &["Profile 1".into()], |name| name == "Profile 2");
        let deleting: Vec<_> = asked.into_iter().filter(|profile| still.contains(profile)).collect();
        assert_eq!(deleting, [profiles[3].clone()]);
    }
}
