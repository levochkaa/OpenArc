//! Profiles: the engine's profiles, search, site searches, temporary tabs, new documents, downloads, the saved
//! passwords, addresses and cards, and links to the engine's data pages (`configureProfiles`).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*,
    px, svg,
};
use openarc_core::{profiles::CoreProfileStore, site_search::CoreSiteSearch};

use super::{
    SettingsWindow, controls, controls::Colors, picker, prefs, prefs::key, refresh, string_picker, t, tf, toggle,
};
use crate::ui::symbols::{self, Weight};

const SEARCH_ENGINES_URL: &str = "openarc://settings/searchEngines";
const PRIVACY_URL: &str = "openarc://settings/privacy";
const NOTIFICATIONS_URL: &str = "openarc://settings/content/notifications";
const SITE_SEARCH_NAME_WIDTH: f32 = 140.;
const SITE_SEARCH_KEYWORD_WIDTH: f32 = 120.;
const TEMPORARY_TAB_LIFETIME: &str = "browser.settings.temporaryTabLifetime";
const LOCAL_ARCHIVAL_OFF: &str = "browser.settings.localAutomaticTabArchivalOff";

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
            crate::profiles::create(&next_profile_name());
            refresh(cx);
        },
    );
    let mut sections = vec![
        controls::text(t("browser.settings.profiles.intro"), 13., FontWeight::NORMAL, colors.secondary)
            .into_any_element(),
        controls::section(t("browser.settings.profiles"), profile_rows(colors), colors).into_any_element(),
    ];
    if let Some(message) = &view.profile_message {
        sections.push(controls::text(message.clone(), 12., FontWeight::NORMAL, colors.secondary).into_any_element());
    }
    sections.extend([
        div().flex().flex_row().child(new_profile).into_any_element(),
        controls::section(t("browser.settings.search"), search_rows(colors, window), colors).into_any_element(),
        controls::section(t("browser.settings.site_search"), site_search_rows(view, colors, window, cx), colors)
            .into_any_element(),
        controls::section(t("browser.settings.temporary_tabs.title"), temporary_tab_rows(colors, window, cx), colors)
            .into_any_element(),
        controls::section(
            t("browser.settings.new_documents.title"),
            vec![string_picker(
                "new-documents-app",
                "browser.settings.new_documents.app",
                None,
                key::NEW_DOCUMENTS_APP,
                &[
                    ("googleDocs", "browser.new_documents_app.google_docs"),
                    ("word", "browser.new_documents_app.word"),
                    ("notion", "browser.new_documents_app.notion"),
                ],
                "googleDocs",
                colors,
                window,
            )],
            colors,
        )
        .into_any_element(),
        controls::section(t("browser.settings.downloads"), vec![download_location_row(colors)], colors)
            .into_any_element(),
        controls::section(t("browser.settings.profiles.passwords"), password_rows(colors), colors).into_any_element(),
        controls::section(t("browser.settings.addresses"), address_rows(colors), colors).into_any_element(),
        controls::section(t("browser.settings.cards"), card_rows(colors), colors).into_any_element(),
        controls::section(
            t("browser.settings.your_data"),
            vec![
                controls::link_row(
                    "browser.settings.privacy-and-security",
                    t("browser.settings.profiles.privacy_and_security"),
                    colors,
                    |_, cx| super::open_url(PRIVACY_URL, cx),
                ),
                controls::link_row(
                    "browser.settings.notifications",
                    t("browser.settings.profiles.notifications"),
                    colors,
                    |_, cx| super::open_url(NOTIFICATIONS_URL, cx),
                ),
                controls::link_row(
                    "browser.settings.clear-browsing-data",
                    t("browser.settings.profiles.clear_browsing_data"),
                    colors,
                    |_, cx| super::open_url(PRIVACY_URL, cx),
                ),
            ],
            colors,
        )
        .into_any_element(),
    ]);
    sections
}

/// The next free "Profile N", as the core names a profile made without a name.
fn next_profile_name() -> String {
    let taken: Vec<String> = crate::profiles::profiles().iter().map(crate::profiles::name).collect();
    (2..).map(|number| format!("Profile {number}")).find(|name| !taken.contains(name)).unwrap_or_default()
}

fn profile_store() -> Option<std::sync::Arc<CoreProfileStore>> {
    crate::profiles::root().map(|root| CoreProfileStore::new(root.to_string_lossy().into_owned()))
}

/// Whether a profile is in use by a Space of an open window, so it cannot go.
fn profile_in_use(directory: &str, cx: &App) -> bool {
    directory == crate::profiles::WINDOW_PROFILE
        || crate::ui::window::windows::front_spaces(cx)
            .0
            .iter()
            .any(|space| space.profile_directory.as_deref() == Some(directory))
}

fn profile_rows(colors: &Colors) -> Vec<AnyElement> {
    let icon = symbols::symbol("person.crop.circle", 13., Weight::Regular);
    crate::profiles::profiles()
        .into_iter()
        .map(|profile| {
            let directory = profile.directory_name.clone();
            let name = crate::profiles::name(&profile);
            let current = directory == crate::profiles::WINDOW_PROFILE;
            let label = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(div().size(px(24.)).flex().items_center().justify_center().child(
                    svg().path(icon.path.clone()).w(icon.size.width).h(icon.size.height).text_color(colors.label),
                ))
                .child(controls::title_detail(name.clone(), None, colors));
            let mut actions = div().flex().flex_row().items_center().gap(px(16.));
            actions = if current {
                actions.child(controls::text(
                    t("browser.settings.profiles.current_profile"),
                    12.,
                    FontWeight::SEMIBOLD,
                    colors.secondary,
                ))
            } else {
                // A profile opens in a window of its own in the AppKit interface; the shell's profiles belong to
                // Spaces.
                actions.child(controls::button(
                    format!("browser.settings.profile.open.{directory}"),
                    t("browser.settings.profiles.open_profile"),
                    false,
                    colors,
                    |_, _| {},
                ))
            };
            let renamed = (directory.clone(), profile.name.clone(), name.clone());
            actions = actions.child(controls::button(
                format!("browser.settings.profile.rename.{directory}"),
                t("browser.settings.profiles.rename"),
                true,
                colors,
                move |_, cx| {
                    let (directory, current_name, shown) = renamed.clone();
                    cx.defer(move |cx| {
                        let Some(name) = openarc_native::name_prompt(
                            &t("browser.settings.profiles.rename_prompt.title"),
                            &shown,
                            &shown,
                            &t("browser.settings.profiles.rename_prompt.confirm"),
                        ) else {
                            return;
                        };
                        if let Some(store) = profile_store() {
                            store.rename_profile(directory, current_name, name);
                            crate::profiles::refresh();
                        }
                        refresh(cx);
                    });
                },
            ));
            let backed_up = (directory.clone(), name.clone());
            actions = actions.child(controls::button(
                format!("browser.settings.profile.backup.{directory}"),
                t("browser.settings.profiles.back_up"),
                true,
                colors,
                move |_, cx| back_up(&backed_up.0, &backed_up.1, cx),
            ));
            let deleted = directory.clone();
            let directory_is_custom = directory != crate::profiles::WINDOW_PROFILE;
            actions = actions.child(
                controls::button(
                    format!("browser.settings.profile.delete.{directory}"),
                    t("browser.settings.profiles.delete"),
                    !current && directory != crate::profiles::WINDOW_PROFILE,
                    colors,
                    move |_, cx| {
                        if profile_in_use(&deleted, cx) {
                            return;
                        }
                        if let Some(store) = profile_store() {
                            store.delete_profile(deleted.clone());
                            crate::profiles::refresh();
                        }
                        refresh(cx);
                    },
                )
                .when(!current && directory_is_custom, |button| {
                    button.text_color(controls::SystemColor::Red.rgba(colors.dark))
                }),
            );
            controls::row(label, actions).into_any_element()
        })
        .collect()
}

/// Zips the profile's folder into the user data folder's `Backups`, then shows it in Finder.
fn back_up(directory: &str, name: &str, cx: &mut App) {
    let Some(root) = crate::profiles::root() else { return };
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

fn search_rows(colors: &Colors, window: &Window) -> Vec<AnyElement> {
    let ai_default =
        if prefs::text(key::SEARCH_ENGINE).as_deref() == Some("perplexity") { "perplexity" } else { "chatGPT" };
    vec![
        string_picker(
            "search-engine",
            "browser.settings.search_engine",
            None,
            key::SEARCH_ENGINE,
            &[
                ("google", "browser.settings.search_engine.google"),
                ("microsoftBing", "browser.settings.search_engine.microsoft_bing"),
                ("yahoo", "browser.settings.search_engine.yahoo"),
                ("duckDuckGo", "browser.settings.search_engine.duckduckgo"),
                ("ecosia", "browser.settings.search_engine.ecosia"),
                ("brave", "browser.settings.search_engine.brave"),
                ("qwant", "browser.settings.search_engine.qwant"),
                ("yandex", "browser.settings.search_engine.yandex"),
                ("baidu", "browser.settings.search_engine.baidu"),
            ],
            "google",
            colors,
            window,
        ),
        toggle(
            "search-suggestions",
            "browser.settings.search_suggestions",
            None,
            key::SEARCH_SUGGESTIONS,
            true,
            colors,
            |_, _| {},
        ),
        string_picker(
            "ai-search-provider",
            "browser.settings.ai_search_provider",
            None,
            key::AI_SEARCH_PROVIDER,
            &[
                ("chatGPT", "browser.settings.ai_search_provider.chatgpt"),
                ("claude", "browser.settings.ai_search_provider.claude"),
                ("gemini", "browser.settings.ai_search_provider.gemini"),
                ("perplexity", "browser.settings.ai_search_provider.perplexity"),
                ("deepSeek", "browser.settings.ai_search_provider.deepseek"),
            ],
            ai_default,
            colors,
            window,
        ),
        controls::link_row("browser.settings.manage-search", t("browser.settings.manage_search"), colors, |_, cx| {
            super::open_url(SEARCH_ENGINES_URL, cx)
        }),
    ]
}

/// The stored site searches, or the built-in ones when none are stored.
fn site_searches() -> Vec<CoreSiteSearch> {
    prefs::data(key::SITE_SEARCHES)
        .and_then(|data| openarc_core::preferences::site_searches_read(data.into()))
        .map(|searches| searches.into_iter().map(openarc_core::site_search::with_current_default_color).collect())
        .unwrap_or_else(openarc_core::site_search::defaults)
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
    // Import From: the Chromium browsers with a profile here.
    let locations = super::advanced::import_locations();
    let sources: Vec<_> = openarc_core::import::CoreImportSource::ALL
        .into_iter()
        .filter(|source| {
            source.engine() == openarc_core::import::CoreImportEngine::Chromium
                && !source.chromium_profile_directories(&locations).is_empty()
        })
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

/// `BrowserSiteSearchImport`: the keyword searches of these Chromium profiles, the first one's winning a shared
/// keyword, merged into the stored ones. `None` when none of them has a `Web Data` file, else how many came.
pub(crate) fn import_site_searches_from(directories: &[std::path::PathBuf]) -> Option<usize> {
    let mut directories = directories.to_vec();
    // Default first: its search wins a keyword two profiles share.
    directories.sort_by_key(|directory| directory.file_name().is_none_or(|name| name != "Default"));
    let files: Vec<_> =
        directories.iter().map(|directory| directory.join("Web Data")).filter(|file| file.exists()).collect();
    if files.is_empty() {
        return None;
    }
    let mut imported: Vec<CoreSiteSearch> = Vec::new();
    for file in &files {
        for keyword in openarc_core::import::chromium::keywords(file).unwrap_or_default() {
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
    if !imported.is_empty() {
        save_site_searches(openarc_core::site_search::merge(&imported, &site_searches()));
    }
    Some(imported.len())
}

/// Import From ▸ a browser: its profiles' site searches, and an alert saying what came.
fn import_site_searches(source: openarc_core::import::CoreImportSource, cx: &mut App) {
    let directories = source.chromium_profile_directories(&super::advanced::import_locations());
    let message = match import_site_searches_from(&directories) {
        None => t("browser.settings.site_search.import.missing"),
        Some(0) => t("browser.settings.site_search.import.nothing"),
        Some(count) => tf("browser.settings.site_search.import.result", &[&count.to_string()]),
    };
    refresh(cx);
    cx.defer(move |_| {
        openarc_native::settings::alert(&t("browser.settings.site_search"), &message, &["OK"]);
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
    let minus = symbols::symbol("minus.circle", 13., Weight::Regular);
    let removed = id.clone();
    let remove = div()
        .id("browser.settings.site-search.remove")
        .role(gpui::Role::Button)
        .accessibility_id("browser.settings.site-search.remove")
        .aria_label(t("browser.settings.site_search.remove"))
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

/// Temporary tabs: archive after a time or never, kept with the session as the Mac app keeps them.
fn temporary_tab_rows(colors: &Colors, window: &Window, cx: &mut Context<SettingsWindow>) -> Vec<AnyElement> {
    let storage = crate::ui::window::windows::front_storage(cx);
    let lifetimes = [
        ("12h", "browser.settings.temporary_tabs.lifetime.12h"),
        ("24h", "browser.settings.temporary_tabs.lifetime.24h"),
        ("3d", "browser.settings.temporary_tabs.lifetime.3d"),
        ("7d", "browser.settings.temporary_tabs.lifetime.7d"),
        ("30d", "browser.settings.temporary_tabs.lifetime.30d"),
    ];
    let off = storage.as_ref().and_then(|storage| storage.preference(LOCAL_ARCHIVAL_OFF)).as_deref() == Some("1");
    let lifetime = storage
        .as_ref()
        .and_then(|storage| storage.preference(TEMPORARY_TAB_LIFETIME))
        .filter(|value| lifetimes.iter().any(|(stored, _)| stored == value))
        .unwrap_or_else(|| "30d".to_owned());
    let mut options = vec![(String::new(), t("browser.settings.automatic_archival.never"))];
    options.extend(lifetimes.iter().map(|(value, title)| ((*value).to_owned(), t(title))));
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
        move |value, _| {
            let Some(storage) = &storage else { return };
            storage.set_preference(LOCAL_ARCHIVAL_OFF, value.is_empty().then_some("1"));
            if !value.is_empty() {
                storage.set_preference(TEMPORARY_TAB_LIFETIME, Some(value));
            }
        },
    );
    vec![picker, controls::note(t("browser.settings.temporary_tabs.description"), colors)]
}

/// The download folder: the chosen one while it exists, else Downloads (`BrowserDownloadLocation`).
fn download_folder() -> (String, bool) {
    let custom = prefs::text(key::DOWNLOAD_DIRECTORY).filter(|path| std::path::Path::new(path).is_dir());
    let home = std::env::var("HOME").unwrap_or_default();
    match custom {
        Some(path) => (path, true),
        None => (format!("{home}/Downloads"), false),
    }
}

fn download_location_row(colors: &Colors) -> AnyElement {
    let (folder, custom) = download_folder();
    let home = std::env::var("HOME").unwrap_or_default();
    let shown = match folder.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => folder.clone(),
    };
    let label = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_w_0()
        .child(controls::text(t("browser.settings.download_location"), 13., FontWeight::NORMAL, colors.label))
        .child(controls::text(shown, 12., FontWeight::NORMAL, colors.secondary).truncate());
    let mut buttons = div().flex().flex_row().gap(px(8.));
    if custom {
        buttons = buttons.child(controls::button(
            "browser.settings.download-location.reset",
            t("browser.settings.download_location.reset"),
            true,
            colors,
            |_, cx| {
                prefs::set_text(key::DOWNLOAD_DIRECTORY, None);
                refresh(cx);
            },
        ));
    }
    buttons = buttons.child(controls::button(
        "browser.settings.download-location.choose",
        t("browser.settings.download_location.choose"),
        true,
        colors,
        move |_, cx| {
            let start = folder.clone();
            cx.defer(move |cx| {
                if let Some(path) = openarc_native::settings::choose_directory(
                    &start,
                    Some(&t("browser.settings.download_location.choose")),
                ) {
                    prefs::set_text(key::DOWNLOAD_DIRECTORY, Some(&path));
                }
                refresh(cx);
            });
        },
    ));
    controls::row(controls::with_badge(Some("download-location"), label, colors), buttons).into_any_element()
}

/// The keychain service of the window profile's saved items, as the Mac app names it (`BrowserKeychain*Store`), with
/// a copy's runtime suffix (`BrowserRuntimeIdentity.keychainService`).
pub(super) fn keychain_service(kind: &str) -> String {
    let service = format!("com.levochkaa.OpenArc.{kind}.{}", crate::profiles::WINDOW_PROFILE);
    match crate::session::runtime_suffix(std::env::args()) {
        Some(suffix) => format!("{service}.runtime-{suffix}"),
        None => service,
    }
}

/// The saved sign-ins, by origin and username, read without their passwords.
fn logins() -> Vec<(String, String)> {
    let mut logins: Vec<(String, String)> = openarc_native::settings::keychain_accounts(&keychain_service("passwords"))
        .into_iter()
        .filter_map(|account| {
            let (origin, username) = account.split_once('\n')?;
            Some((origin.to_owned(), username.to_owned()))
        })
        .collect();
    logins.sort_by(|left, right| (host(&left.0), &left.1).cmp(&(host(&right.0), &right.1)));
    logins
}

fn host(origin: &str) -> String {
    origin.split_once("://").map_or(origin, |(_, rest)| rest).split(['/', ':']).next().unwrap_or(origin).to_owned()
}

fn empty_note(key: &str, colors: &Colors) -> AnyElement {
    controls::text(t(key), 13., FontWeight::NORMAL, colors.secondary).into_any_element()
}

fn password_rows(colors: &Colors) -> Vec<AnyElement> {
    let logins = logins();
    if logins.is_empty() {
        return vec![empty_note("browser.password.none_saved", colors)];
    }
    let copy = symbols::symbol("doc.on.doc", 12., Weight::Regular);
    logins
        .into_iter()
        .map(|(origin, username)| {
            let account = format!("{origin}\n{username}");
            let label = controls::title_detail(host(&origin), (!username.is_empty()).then(|| username.clone()), colors);
            let copy_button = controls::button("browser.settings.password.copy", "", true, colors, move |_, _| {
                if let Some(password) =
                    openarc_native::settings::keychain_data(&keychain_service("passwords"), &account)
                {
                    openarc_native::settings::copy_text(&String::from_utf8_lossy(&password));
                }
            })
            .child(svg().path(copy.path.clone()).w(copy.size.width).h(copy.size.height).text_color(colors.label));
            controls::keyed(
                SharedString::from(format!("login-{origin}-{username}")),
                controls::row(
                    div().flex().flex_row().items_center().gap(px(10.)).child(div().size(px(20.))).child(label),
                    copy_button,
                ),
            )
        })
        .collect()
}

/// A profile's addresses or cards: one keychain item of JSON, `[{"fields": {...}}]`.
fn saved_fields(kind: &str) -> Vec<HashMap<String, String>> {
    let Some(data) = openarc_native::settings::keychain_data(&keychain_service(kind), kind) else { return Vec::new() };
    let items: Vec<serde_json::Value> = serde_json::from_slice(&data).unwrap_or_default();
    items.into_iter().filter_map(|item| serde_json::from_value(item.get("fields")?.clone()).ok()).collect()
}

fn save_fields(kind: &str, items: &[HashMap<String, String>]) {
    let service = keychain_service(kind);
    if items.is_empty() {
        openarc_native::settings::set_keychain_data(&service, kind, "", None);
        return;
    }
    let json: Vec<serde_json::Value> = items.iter().map(|fields| serde_json::json!({ "fields": fields })).collect();
    let data = serde_json::to_vec(&json).unwrap_or_default();
    openarc_native::settings::set_keychain_data(&service, kind, &format!("OpenArc: {kind}"), Some(&data));
}

fn field_rows(
    kind: &'static str,
    empty: &str,
    summary: fn(HashMap<String, String>) -> String,
    colors: &Colors,
) -> Vec<AnyElement> {
    let items = saved_fields(kind);
    if items.is_empty() {
        return vec![empty_note(empty, colors)];
    }
    items
        .iter()
        .enumerate()
        .map(|(index, fields)| {
            let delete = controls::button(
                format!("browser.settings.{kind}.delete"),
                t("browser.password.delete"),
                true,
                colors,
                move |_, cx| {
                    let mut items = saved_fields(kind);
                    if index < items.len() {
                        items.remove(index);
                    }
                    save_fields(kind, &items);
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

fn address_rows(colors: &Colors) -> Vec<AnyElement> {
    field_rows("addresses", "browser.address.none_saved", openarc_core::autofill::address_summary, colors)
}

fn card_rows(colors: &Colors) -> Vec<AnyElement> {
    field_rows("cards", "browser.card.none_saved", openarc_core::autofill::card_summary, colors)
}
