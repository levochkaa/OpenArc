//! The app menus' commands that the Mac app's `BrowserApplicationController` does for the front window and the
//! shell does here: Restore Last Closed Tab, Share…, the captures, Save Page As, Print, Copy URL as Quote, the Find
//! items, the refreshes, Picture in Picture, Cast, View Source and the Developer Tools, Developer Mode, Pin Tab,
//! Reset all tabs in this Space, View History, the Archive's items, Extensions, Stay On Top and the Help menu's pages;
//! and the app's own (Set as Default Browser, Appearance, Allow JavaScript from Apple Events, the welcome, the
//! troubleshooting items), which need no window.

use std::{cell::RefCell, collections::HashMap};

use gpui::{App, Context, EntityId, Window, actions};

use super::{BrowserWindow, library::LibrarySection, site_controls::SiteControlsHost as _};
use crate::ui::settings::strings::t;

pub(crate) mod command_rows;
mod easel_import;
mod notes_transfer;

pub use easel_import::ImportEasel;
pub use notes_transfer::{ExportNotes, ImportNotes};

actions!(
    openarc,
    [
        SetAsDefaultBrowser,
        RestoreLastClosedTab,
        NewProfile,
        ShareTab,
        CaptureFullPage,
        SavePageAs,
        PrintPage,
        CopyUrlAsQuote,
        FindNext,
        FindPrevious,
        UseSelectionToFind,
        JumpToSelection,
        ForceReload,
        ClearCookiesAndRefresh,
        ClearCacheAndRefresh,
        TogglePictureInPicture,
        CastPage,
        ViewSource,
        ShowDeveloperTools,
        InspectElements,
        ShowJavaScriptConsole,
        ShowNetworkInspector,
        DockDeveloperToolsAgain,
        ToggleJavaScriptFromAppleEvents,
        ToggleDeveloperMode,
        TogglePinTab,
        PasteUrlAsNewTab,
        ResetSpaceTabs,
        ViewHistory,
        ViewArchive,
        ClearArchive,
        AddExtension,
        ManageExtensions,
        ToggleStayOnTop,
        ShowWelcome,
        GettingStarted,
        WhatsNew,
        KeyboardShortcuts,
        ContactTeam,
        ReportIssue,
        SupportOpenArc,
        RestoreData,
        PrivacyPolicy,
        TermsOfUse,
        RevealData,
        CopyInfo,
        UseAutomaticAppearance,
        UseLightAppearance,
        UseDarkAppearance,
    ]
);

/// Extensions ▸ an extension: its toolbar action, as its button runs it.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct OpenExtensionFromMenu(pub String);

/// What Capture Full Page asks a page that reports no layout for: its whole content, as its engine draws it.
const FULL_PAGE_WITHOUT_LAYOUT: &str = r#"{"format":"png","fromSurface":true,"captureBeyondViewport":true}"#;

const APPEARANCE: &str = "browser.settings.appearancePreference";
pub(super) const JAVASCRIPT_FROM_APPLE_EVENTS: &str = "browser.settings.allowsJavaScriptFromAppleEvents";
const HISTORY_URL: &str = "openarc://history/";
const EXTENSIONS_URL: &str = "openarc://extensions/";
const WEB_STORE_URL: &str = "https://chromewebstore.google.com/";
const CONTACT_URL: &str = "mailto:support@openarcbrowser.app";
/// Takes one-time and monthly tips.
pub(crate) const TIPS_URL: &str = "https://ko-fi.com/levochka";
const PRIVACY_URL: &str = "https://openarcbrowser.app/privacy/";
const TERMS_URL: &str = "https://openarcbrowser.app/terms/";
/// How long Use Selection to Find waits for the page to write its selection to the find pasteboard, which Chromium
/// does on its own time.
const FIND_PASTEBOARD_WAIT: std::time::Duration = std::time::Duration::from_millis(50);
const FIND_PASTEBOARD_ATTEMPTS: usize = 10;

/// What the menus of these commands show for the front window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuExtras {
    pub default_browser: bool,
    pub can_restore_closed: bool,
    /// A tab is shown, which Share, Save Page As, Print, the refreshes and the Developer Tools work on.
    pub has_tab: bool,
    /// The shown page is on the web: View Source and Copy URL as Quote.
    pub web_page: bool,
    pub can_step_find: bool,
    pub can_cast: bool,
    pub can_picture_in_picture: bool,
    pub in_picture_in_picture: bool,
    /// View ▸ Open Page in WebKit (`Some(false)`) or in Chromium (`Some(true)`, a WebKit page), where the shown page
    /// can move.
    pub page_engine_switch: Option<bool>,
    /// Developer Mode for the shown site: on or off, or `None` where the site has none.
    pub developer_mode: Option<bool>,
    pub javascript_from_apple_events: bool,
    pub appearance: String,
    pub can_toggle_pin: bool,
    /// Paste URL as New Tab can open a tab.
    pub can_paste_url: bool,
    pub can_reset_space: bool,
    pub can_browse_archive: bool,
    /// Notes can come in, and there are notes to export.
    pub supports_notes: bool,
    pub can_export_notes: bool,
    pub can_restore_data: bool,
    pub can_stay_on_top: bool,
    pub stay_on_top: bool,
    /// The selected Space's place among the Spaces, which its Spaces item ticks.
    pub selected_space: Option<usize>,
    /// The Library shows, which Window ▸ Open Library… closes as Close Library.
    pub library_open: bool,
    pub supports_spaces: bool,
    pub can_view_downloads: bool,
    pub can_view_easels: bool,
    pub can_view_boosts: bool,
    /// The window profile's extensions that are on, by ID and name.
    pub extensions: Vec<(String, String)>,
    /// The shown page is an AMO add-on's, which View ▸ Add Add-on to WebKit Pages installs.
    pub webkit_addon_page: bool,
    /// The selected Space's profile's add-ons for WebKit pages, by ID and "name version".
    pub webkit_addons: Vec<(String, String)>,
    /// Max's Tidy Tabs can sort the shown Space's Today tabs.
    pub can_tidy_tabs: bool,
    /// A meeting with a call is on or about to start in one of the window's calendars: Join Meeting.
    pub can_join_meeting: bool,
    /// Developer Tools open in a window of their own: Dock Developer Tools to Right shows.
    pub devtools_undocked: bool,
    /// The window has the chat, and its panel shows (macOS).
    pub supports_chats: bool,
    pub chat_shown: bool,
}

/// The app's own commands, which work without a window.
pub fn install(cx: &mut App) {
    super::windows::install_command_fallbacks(cx);
    cx.on_action(|_: &DockDeveloperToolsAgain, cx| {
        super::devtools_dock::dock_again(cx);
        crate::ui::app_menu::refresh(cx);
    });
    cx.on_action(|_: &SetAsDefaultBrowser, cx| {
        if !openarc_native::settings::is_default_browser() {
            crate::ui::default_browser_prompt::make_default();
        }
        crate::ui::app_menu::refresh(cx);
    });
    // View ▸ Appearance ▸ Automatic, Light or Dark: the app's own appearance (`BrowserAppearancePreference`), over
    // the system's.
    let appearance = |preference: &'static str, cx: &mut App| {
        openarc_native::settings::set_defaults_string(APPEARANCE, Some(preference));
        crate::platform::set_app_appearance(preference, cx);
        super::windows::redraw_all(cx);
        crate::ui::settings::refresh(cx);
        crate::ui::app_menu::refresh(cx);
    };
    cx.on_action(move |_: &UseAutomaticAppearance, cx| appearance("system", cx));
    cx.on_action(move |_: &UseLightAppearance, cx| appearance("light", cx));
    cx.on_action(move |_: &UseDarkAppearance, cx| appearance("dark", cx));
    cx.on_action(|_: &ToggleJavaScriptFromAppleEvents, cx| {
        let on = openarc_native::defaults_bool(JAVASCRIPT_FROM_APPLE_EVENTS, false);
        openarc_native::set_defaults_bool(JAVASCRIPT_FROM_APPLE_EVENTS, !on);
        crate::ui::app_menu::refresh(cx);
    });
    cx.on_action(|_: &NewProfile, cx| {
        crate::ui::settings::open(Some(crate::ui::settings::Pane::Profiles), cx);
    });
    cx.on_action(|_: &KeyboardShortcuts, cx| {
        crate::ui::settings::open(Some(crate::ui::settings::Pane::Shortcuts), cx);
    });
    cx.on_action(|_: &ShowWelcome, cx| cx.defer(crate::ui::onboarding::open_welcome));
    cx.on_action(|_: &ContactTeam, cx| cx.open_url(CONTACT_URL));
    cx.on_action(|_: &ReportIssue, cx| cx.defer(super::issue::open));
    cx.on_action(|_: &RevealData, _| {
        if let Some(path) = crate::profiles::root() {
            openarc_native::settings::reveal(&path.to_string_lossy());
        }
    });
    cx.on_action(|_: &CopyInfo, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(application_info()));
        if let Some(handle) = BrowserWindow::front_window(cx) {
            // A menu action routed through the active window already borrows it. Keep its
            // handle and show the confirmation once dispatch has released the window.
            cx.defer(move |cx| {
                handle
                    .update(cx, |browser, _, cx| browser.show_page_tool_note(t("browser.toast.basic_info_copied"), cx))
                    .ok();
            });
        }
    });
}

/// What Copy OpenArc Info puts on the clipboard: the app's version and build, and the system's.
pub(super) fn application_info() -> String {
    let (version, build) = crate::ui::whats_new::current_version();
    let system = openarc_native::commands::system_name();
    format!("OpenArc {version} ({build})\n{system} {}", openarc_native::commands::system_version())
}

/// The bundled Getting Started page, beside the app's other resources.
fn getting_started_url() -> Option<String> {
    let executable = std::env::current_exe().ok()?;
    let page = executable.parent()?.parent()?.join("Resources").join("GettingStarted.html");
    page.exists().then(|| format!("file://{}", page.display()))
}

/// File ▸ Save Page As: the save panel, then the engine saves the page in the chosen format. Windows' and
/// Linux's save dialogs have no format menu: the name's extension chooses, `.mhtml` one file, `.htm` the HTML
/// alone, anything else the complete page.
#[cfg(not(target_os = "macos"))]
pub(crate) fn save_page<T: 'static>(
    engine: std::rc::Rc<dyn crate::engine::PageEngine>,
    page: crate::engine::PageId,
    title: &str,
    url: &str,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let name = format!("{}.html", save_page_base_name(title, url));
    let title = t("browser.save_page.title");
    let panel = crate::ui::dialogs::FilePanel { types: &["html", "htm", "mhtml"], title: &title, message: "" };
    let chosen = crate::ui::dialogs::save_path(window, cx, &name, &panel, &crate::ui::downloads::folder().0);
    cx.spawn_in(window, async move |_, cx| {
        let Some(path) = chosen.await else { return };
        let format = save_page_format(&path);
        if !engine.save_page(page, &path.to_string_lossy(), format) {
            crate::ui::dialogs::alert(
                cx,
                &t("browser.save_page.error.title"),
                &t("browser.save_page.error.browser_save_failed"),
                &[&t("browser.js_dialog.ok")],
            )
            .await;
        }
    })
    .detach();
}

/// File ▸ Save Page As: the save panel, then the engine saves the page in the chosen format.
#[cfg(target_os = "macos")]
pub(crate) fn save_page<T: 'static>(
    engine: std::rc::Rc<dyn crate::engine::PageEngine>,
    page: crate::engine::PageId,
    title: &str,
    url: &str,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let base_name = save_page_base_name(title, url);
    let Some(view) = crate::platform::native_view(window) else { return };
    let text = openarc_native::commands::SavePanelText {
        title: &t("browser.save_page.title"),
        prompt: &t("browser.save_page.prompt"),
        format: &t("browser.save_page.format"),
        complete: &t("browser.save_page.format.complete"),
        single_file: &t("browser.save_page.format.single_file"),
        html_only: &t("browser.save_page.format.html_only"),
    };
    let _ = cx;
    // SAFETY: the window's own view, on the main thread.
    unsafe {
        openarc_native::commands::save_page_panel(view, &base_name, &text, move |chosen| {
            let Some((path, format)) = chosen else { return };
            if !engine.save_page(page, &path, format) {
                openarc_native::settings::alert(
                    &t("browser.save_page.error.title"),
                    &t("browser.save_page.error.browser_save_failed"),
                    &[&t("browser.js_dialog.ok")],
                );
            }
        })
    };
}

impl BrowserWindow {
    /// The menus' state of these commands for this window.
    pub(super) fn menu_extras(&self, window: &Window, cx: &Context<Self>) -> MenuExtras {
        // Edit's ticks and undo names come from a note editor with the keyboard, and from the window's browser steps
        // without one.
        let note_editor = self.note_editor_has_focus(window, cx);
        if !note_editor {
            crate::ui::text_services::set_checks(Default::default(), cx);
        }
        self.show_browser_undo(note_editor, window, cx);
        let shown = self.session.shown_tab();
        let url = shown.map(|tab| tab.url().to_owned()).unwrap_or_default();
        let web_page = {
            let lower = url.to_ascii_lowercase();
            lower.starts_with("http://") || lower.starts_with("https://")
        };
        let space = self.session.selected_space().id.clone();
        let incognito = self.is_incognito();
        let extensions = self
            .extensions
            .iter()
            .filter(|extension| extension.enabled)
            .map(|extension| (extension.id.clone(), extension.name.clone()))
            .collect();
        let sections = LibrarySection::available(self.is_spaceless());
        MenuExtras {
            default_browser: is_default_browser(),
            can_restore_closed: self.last_closed_this_launch(cx.entity_id()).is_some()
                || matches!(
                    self.session.undo_name(false),
                    Some(crate::session::ARCHIVE_TAB | crate::session::CLEAR | crate::session::PEEK_CLOSE)
                ),
            has_tab: shown.is_some(),
            supports_chats: !self.windows.incognito && crate::ui::chat::is_available(cx),
            chat_shown: self.chat_pinned(),
            devtools_undocked: super::devtools_dock::dock_side() == super::devtools_dock::DockSide::Window,
            web_page,
            can_step_find: self.find_bar.as_ref().is_some_and(|(bar, ..)| bar.read(cx).has_matches()),
            can_cast: self.shown_page_id().is_some_and(|page| self.engine.can_cast(page)),
            can_picture_in_picture: shown
                .is_some_and(|tab| self.tab_media.state(tab.id()).is_some_and(|state| state.video)),
            in_picture_in_picture: shown.is_some_and(|tab| self.tab_media.in_picture_in_picture(tab.id())),
            page_engine_switch: self.page_engine_switch(),
            developer_mode: super::site_controls::developer_mode_on(&url),
            javascript_from_apple_events: openarc_native::defaults_bool(JAVASCRIPT_FROM_APPLE_EVENTS, false),
            appearance: openarc_native::defaults_string(None, APPEARANCE).unwrap_or_else(|| "system".to_owned()),
            can_toggle_pin: shown.is_some_and(|tab| !tab.is_favorite() && tab.space_id() == space),
            // Offered whenever a tab can open, as the Mac app's: the clipboard is read only when it is chosen.
            can_paste_url: true,
            can_reset_space: !self.session.resettable_tabs(&space).is_empty(),
            can_browse_archive: self.archive_store().is_some(),
            supports_notes: !incognito,
            can_export_notes: !incognito && self.notes.count() > 0,
            can_restore_data: !incognito && self.storage.as_ref().and_then(|store| store.database_path()).is_some(),
            can_stay_on_top: crate::platform::can_stay_on_top(window),
            stay_on_top: crate::platform::native_view(window)
                // SAFETY: the window's own view, on the main thread.
                .is_some_and(|view| unsafe { openarc_native::commands::window_floating(view) }),
            selected_space: self.session.spaces().iter().position(|candidate| candidate.id == space),
            library_open: self.library.section.is_some(),
            supports_spaces: !self.is_spaceless(),
            can_view_downloads: !incognito,
            can_view_easels: sections.contains(&LibrarySection::Easels),
            can_view_boosts: sections.contains(&LibrarySection::Boosts),
            extensions,
            webkit_addon_page: self.webkit_addon_slug().is_some(),
            webkit_addons: if crate::platform::supports_webkit_addons() {
                self.webkit_addon_items()
            } else {
                Vec::new()
            },
            can_tidy_tabs: self.can_tidy_tabs(&space),
            can_join_meeting: self.meeting_to_join().is_some(),
        }
    }

    /// The newest tab closed into the Archive in this run of the app, which Restore Last Closed Tab brings back; read
    /// again only when the Archive changed, as the menus ask on every change of the window.
    fn last_closed_this_launch(&self, window_id: EntityId) -> Option<String> {
        let revision = self.library.archive_revision;
        if let Some((read_at, entry)) = LAST_CLOSED.with(|cache| cache.borrow().get(&window_id).cloned())
            && read_at == revision
        {
            return entry;
        }
        let entry = self.storage.as_ref().and_then(|storage| last_tab_id(|limit| storage.archived("", limit)));
        LAST_CLOSED.with(|cache| cache.borrow_mut().insert(window_id, (revision, entry.clone())));
        entry
    }

    pub(super) fn shown_page_id(&self) -> Option<crate::engine::PageId> {
        self.shown_page
    }

    pub(super) fn open_in_new_tab(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.session.open_tab(url);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    fn restore_last_closed_tab(&mut self, _: &RestoreLastClosedTab, window: &mut Window, cx: &mut Context<Self>) {
        // Explicitly restoring a panel must not undo typing in the browser page that gained focus.
        while self.session.small_window_closed_last() {
            if self.restore_last_closed_panel(cx) {
                return;
            }
        }
        // Undo, when the latest step closed tabs, as the Mac app's: the tab comes back where it was.
        if matches!(
            self.session.undo_name(false),
            Some(crate::session::ARCHIVE_TAB | crate::session::CLEAR | crate::session::PEEK_CLOSE)
        ) {
            // Restore names a browser action even when the page has newer typing.
            self.undo_browser_step(false, window, cx);
            return;
        }
        if let Some(id) = self.last_closed_this_launch(cx.entity_id()) {
            self.reopen_closed_tab(&super::page_extras::ReopenClosedTab(id), window, cx);
        }
    }

    /// File ▸ Share…: the system's share picker for the page's address, under the window's toolbar.
    #[cfg(target_os = "macos")]
    fn share_tab(&mut self, _: &ShareTab, window: &mut Window, _: &mut Context<Self>) {
        let Some(url) = self.session.shown_tab().map(|tab| tab.url().to_owned()).filter(|url| !url.is_empty()) else {
            return;
        };
        let Some(view) = crate::platform::native_view(window) else { return };
        let size = window.viewport_size();
        let (left, width) = (f64::from(f32::from(self.sidebar_room())), f64::from(f32::from(size.width)));
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::share(view, (left, 0., (width - left).max(1.), 1.), &url) };
    }

    /// Windows: the system's share window for the page's address; Linux has none, and the item shows unavailable.
    #[cfg(not(target_os = "macos"))]
    fn share_tab(&mut self, _: &ShareTab, window: &mut Window, _: &mut Context<Self>) {
        let Some(url) = self.session.shown_tab().map(|tab| tab.url().to_owned()).filter(|url| !url.is_empty()) else {
            return;
        };
        crate::platform::share(window, gpui::Bounds::default(), &url);
    }

    /// File ▸ Capture Full Page: the whole page, as tall as its content, on the clipboard. A page whose engine reports
    /// no layout (Ladybird) is asked for its whole content as it draws it ([`FULL_PAGE_WITHOUT_LAYOUT`]).
    fn capture_full_page(&mut self, _: &CaptureFullPage, _: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown_page_id() else { return };
        self.show_page_tool_note(t("browser.toast.capturing_full_page"), cx);
        let capture = self.engine.clone();
        let mut app = cx.to_async();
        let browser = cx.entity().downgrade();
        self.engine.devtools(
            page,
            "Page.getLayoutMetrics",
            "{}",
            Box::new(move |metrics| {
                // The content at the page's zoom, as the Mac app's capture asks for it; a page that reports no layout
                // (Ladybird's) draws its whole content itself.
                let params = match metrics {
                    Some(metrics) => match openarc_core::captures::full_page_screenshot_params(metrics) {
                        Some(params) => params,
                        None => return,
                    },
                    None => FULL_PAGE_WITHOUT_LAYOUT.to_owned(),
                };
                capture.devtools(
                    page,
                    "Page.captureScreenshot",
                    &params,
                    Box::new(move |answer| {
                        let Some(png) = answer
                            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                            .and_then(|value| value.get("data")?.as_str().map(str::to_owned))
                            .and_then(|data| openarc_core::base64::decode(&data))
                        else {
                            return;
                        };
                        browser
                            .update(&mut app, |this, cx| {
                                this.copy_full_page_capture(png, cx);
                            })
                            .ok();
                    }),
                );
            }),
        );
    }

    /// Help ▸ Restore Data: choose a dated copy of this profile. The next launch applies the confirmed choice
    /// before opening the database, after making a copy of the current one.
    fn restore_data(&mut self, _: &RestoreData, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_core::store::snapshots::{CoreSessionSnapshots, session_snapshot_date};
        if self.is_incognito() {
            return;
        }
        let Some(database) = self.storage.as_ref().and_then(|storage| storage.database_path()) else { return };
        let snapshots = CoreSessionSnapshots::new(database.to_string_lossy().into_owned());
        let files = snapshots.snapshots();
        let copies: Vec<(Option<f64>, String)> = files
            .iter()
            .map(|file| {
                let name = std::path::Path::new(file)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (session_snapshot_date(name.clone()), name)
            })
            .collect();
        #[cfg(not(target_os = "macos"))]
        cx.spawn_in(window, async move |browser, cx| {
            use crate::ui::{dialogs, settings::tf};
            let title = t("browser.menu.restore_data");
            if files.is_empty() {
                dialogs::alert(cx, &title, &t("browser.restore_data.none"), &[]).await;
                return;
            }
            let dates: Vec<_> = copies
                .into_iter()
                .map(|(date, name)| date.map(super::archive::archived_date).unwrap_or(name))
                .collect();
            let mut selected = 0;
            loop {
                let Some(index) = dialogs::select(
                    cx,
                    &title,
                    &t("browser.restore_data.note"),
                    dates.clone(),
                    &t("browser.restore_data.restore"),
                    selected,
                )
                .await
                else {
                    return;
                };
                let Some(file) = files.get(index) else { return };
                selected = index;
                let answer = dialogs::choose(
                    cx,
                    &tf("browser.restore_data.confirm", &[&dates[index]]),
                    &t("browser.restore_data.confirm_detail"),
                    &[&t("browser.restore_data.restart"), &t("browser.js_dialog.cancel")],
                    1,
                )
                .await;
                match answer {
                    Some(0) => {}
                    Some(_) => continue,
                    None => return,
                }
                // An async sheet can outlive the window or its profile. Recheck ownership before writing.
                let same_profile = browser
                    .update(cx, |this, _| {
                        !this.is_incognito()
                            && this.storage.as_ref().and_then(|store| store.database_path()).as_ref() == Some(&database)
                    })
                    .unwrap_or(false);
                if !same_profile {
                    return;
                }
                let mut error = None;
                schedule_restore(
                    &snapshots,
                    file,
                    || {
                        cx.update(|_, app| app.defer(crate::ui::settings::advanced::relaunch)).ok();
                    },
                    |message| error = Some(message.to_owned()),
                );
                let Some(error) = error else { return };
                dialogs::alert(cx, &title, &error, &[]).await;
            }
        })
        .detach();

        #[cfg(target_os = "macos")]
        {
            let _ = window;
            let text = [
                "browser.menu.restore_data",
                "browser.restore_data.note",
                "browser.restore_data.none",
                "browser.restore_data.restore",
                "browser.restore_data.confirm",
                "browser.restore_data.confirm_detail",
                "browser.restore_data.restart",
                "browser.js_dialog.cancel",
            ]
            .map(t);
            let app = cx.to_async();
            openarc_native::commands::show_restore_data(
                &openarc_native::commands::RestoreDataText {
                    title: &text[0],
                    note: &text[1],
                    none: &text[2],
                    restore: &text[3],
                    confirm: &text[4],
                    confirm_detail: &text[5],
                    restart: &text[6],
                    cancel: &text[7],
                },
                &copies,
                move |index| {
                    let Some(file) = files.get(index) else { return };
                    schedule_restore(
                        &snapshots,
                        file,
                        || app.update(crate::ui::settings::advanced::relaunch),
                        |reason| {
                            openarc_native::settings::alert(
                                &t("browser.menu.restore_data"),
                                reason,
                                &[&t("browser.js_dialog.ok")],
                            );
                        },
                    );
                },
            );
        }
    }

    fn save_page_as(&mut self, _: &SavePageAs, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown_page_id() else { return };
        let Some(tab) = self.session.shown_tab() else { return };
        save_page(self.engine.clone(), page, &tab.display_title(), tab.url(), window, cx);
    }

    fn print_page(&mut self, _: &PrintPage, _: &mut Window, _: &mut Context<Self>) {
        if let Some(page) = self.shown_page_id() {
            self.engine.print(page);
        }
    }

    /// Edit ▸ Copy URL as Quote: the page's address with a text fragment for its selection, widened to whole words.
    fn copy_url_as_quote(&mut self, _: &CopyUrlAsQuote, _: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown_page_id() else { return };
        let Some(tab) = self.session.shown_tab() else { return };
        let (tab_id, url, title) = (tab.id().to_owned(), tab.url().to_owned(), tab.display_title());
        let account = (!self.is_incognito() && self.session.window_profile() == crate::profiles::WINDOW_PROFILE)
            .then(crate::account::load_session)
            .flatten();
        let browser = cx.entity().downgrade();
        let mut app = cx.to_async();
        self.engine.evaluate(
            page,
            SELECTED_TEXT_SCRIPT,
            Box::new(move |text| {
                let text = text.unwrap_or_default();
                let text = serde_json::from_str::<String>(&text).unwrap_or(text);
                let Some(fragment) = quote_link(&url, &text) else { return };
                // A late answer must not copy a page left since.
                let still_shown = browser
                    .update(&mut app, |this, _| {
                        this.session.shown_tab().is_some_and(|tab| tab.id() == tab_id && tab.url() == url)
                    })
                    .unwrap_or(false);
                if !still_shown {
                    return;
                }
                // Signed in, the quote is published and its link copied, as the Mac app does; else the page's link.
                let Some((session, server)) = account
                    .filter(|session| crate::account::load_session().as_ref() == Some(session))
                    .and_then(|session| Some((session, crate::share::ShareServer::current()?)))
                else {
                    browser.update(&mut app, |_, cx| crate::ui::page_link::copy_plain(fragment, cx)).ok();
                    return;
                };
                let quote: String = text.chars().take(QUOTE_LIMIT).collect();
                let background = app.background_executor().clone();
                app.spawn(async move |cx| {
                    let fallback = fragment.clone();
                    let publishing = {
                        let session = session.clone();
                        background.spawn(async move { server.publish_quote(&title, &quote, &fragment, &session) })
                    };
                    let published = publishing.await;
                    if crate::account::load_session().as_ref() != Some(&session) {
                        return;
                    }
                    let link = published
                        .ok()
                        .map(|shared| shared.share_url)
                        .filter(|url| openarc_core::share::is_web_address(url));
                    browser
                        .update(cx, |this, cx| {
                            if this.session.shown_tab().is_some_and(|tab| tab.id() == tab_id && tab.url() == url) {
                                if let Some(link) = link {
                                    crate::ui::page_link::copy_plain(link, cx);
                                    this.show_page_tool_note(t("browser.toast.copied_quote"), cx);
                                } else {
                                    crate::ui::page_link::copy_plain(fallback, cx);
                                }
                            }
                        })
                        .ok();
                })
                .detach();
            }),
        );
    }

    fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let (Some(page), Some((bar, ..))) = (self.shown_page_id(), &self.find_bar) else { return };
        let text = bar.read(cx).text(cx);
        if !text.is_empty() {
            self.engine.find(page, &text, forward, true);
        }
    }

    /// Edit ▸ Find ▸ Use Selection to Find: the page writes its selection to the find pasteboard, and the find bar
    /// takes it, as AppKit's text views do.
    fn use_selection_to_find(&mut self, _: &UseSelectionToFind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown_page_id() else { return };
        let before = openarc_native::commands::find_pasteboard_change_count();
        if !self.engine.send_action(page, "copyToFindPboard:") {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..FIND_PASTEBOARD_ATTEMPTS {
                cx.background_executor().timer(FIND_PASTEBOARD_WAIT).await;
                if openarc_native::commands::find_pasteboard_change_count() == before {
                    continue;
                }
                let Some(text) = openarc_native::commands::find_pasteboard_string() else { return };
                this.update_in(cx, |this, window, cx| {
                    this.find_in_page(&super::FindInPage, window, cx);
                    if let Some((bar, ..)) = &this.find_bar {
                        bar.update(cx, |bar, cx| bar.set_text(&text, cx));
                    }
                })
                .ok();
                return;
            }
        })
        .detach();
    }

    fn jump_to_selection(&mut self, _: &JumpToSelection, _: &mut Window, _: &mut Context<Self>) {
        if let Some(page) = self.shown_page_id() {
            self.engine.send_action(page, "centerSelectionInVisibleArea:");
        }
    }

    fn force_reload(&mut self, _: &ForceReload, _: &mut Window, _: &mut Context<Self>) {
        if let Some(page) = self.shown_page_id() {
            self.engine.reload_ignoring_cache(page);
        }
    }

    fn clear_site_data(&mut self, cookies: bool) {
        let (Some(page), Some(tab)) = (self.shown_page_id(), self.session.shown_tab()) else { return };
        let url = tab.url().to_owned();
        super::site_controls::clear_site_data(self.engine.clone(), page, &url, cookies);
    }

    /// View ▸ Open Picture in Picture: the shown tab's video goes into its own window, or comes back.
    fn toggle_picture_in_picture(&mut self, _: &TogglePictureInPicture, _: &mut Window, _: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let Some(page) = self.shown_page_id() else { return };
        self.engine.toggle_picture_in_picture(page, self.tab_media.in_picture_in_picture(&tab));
    }

    fn cast_page(&mut self, _: &CastPage, _: &mut Window, _: &mut Context<Self>) {
        if let Some(page) = self.shown_page_id().filter(|&id| self.engine.can_cast(id)) {
            self.engine.cast(page);
        }
    }

    /// View Source opens the page's source as a new tab.
    fn view_source(&mut self, _: &ViewSource, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.session.shown_tab().map(|tab| tab.url().to_owned()) else { return };
        self.open_in_new_tab(&format!("view-source:{url}"), window, cx);
    }

    fn show_devtools(&mut self, panel: Option<&str>, cx: &mut Context<Self>) {
        if let Some(page) = self.shown_page_id() {
            // The window the tools open in docks beside the page: the windows are noted before the engine opens
            // it, which it may do at once.
            self.expect_devtools(cx);
            self.engine.show_devtools(page, panel);
        }
    }

    fn toggle_developer_mode(&mut self, _: &ToggleDeveloperMode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.session.shown_tab().map(|tab| tab.url().to_owned()) else { return };
        super::site_controls::toggle_developer_mode(&url, None);
        if let Some(page) = self.shown_page_id() {
            self.engine.command(page, crate::engine::PageCommand::Reload);
        }
        let _ = window;
        cx.notify();
    }

    /// Tabs ▸ Pin Tab or Unpin Tab for the shown tab.
    fn toggle_pin_tab(&mut self, _: &TogglePinTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        self.agent_toggle_pin(&tab, window, cx);
    }

    /// Edit ▸ Paste URL as New Tab (⌥⌘V): the clipboard's address, or a search for its text, in a new tab.
    fn paste_url_as_new_tab(&mut self, _: &PasteUrlAsNewTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(resolution) = pasted_navigation(cx).and_then(|text| self.session.resolve(&text)) else { return };
        // A new private window starts with its own command bar. Pasting here needs no click to dismiss it.
        self.dismiss_command_bar(window, cx);
        // At the top of Today, as a tab the person opens.
        self.session.open_tab_at_top(&resolution.resolved_url);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    fn reset_space_tabs_from_menu(&mut self, _: &ResetSpaceTabs, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        self.reset_space_tabs(&space, window, cx);
    }

    fn view_history(&mut self, _: &ViewHistory, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_startup_bar(window, cx);
        self.open_in_new_tab(HISTORY_URL, window, cx);
    }

    fn view_archive(&mut self, _: &ViewArchive, window: &mut Window, cx: &mut Context<Self>) {
        self.show_archive(false, window, cx);
    }

    fn clear_archive(&mut self, _: &ClearArchive, window: &mut Window, cx: &mut Context<Self>) {
        self.show_archive(true, window, cx);
    }

    fn open_extension_from_menu(
        &mut self,
        action: &OpenExtensionFromMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_extension(&action.0, window, cx);
    }

    /// Window ▸ Stay On Top: the window floats over other apps' windows, or goes back among them.
    fn toggle_stay_on_top(&mut self, _: &ToggleStayOnTop, window: &mut Window, cx: &mut Context<Self>) {
        crate::platform::toggle_stay_on_top(window);
        cx.notify();
    }

    /// Help ▸ What's New in OpenArc: the release notes at the running version, in a new tab; the card goes.
    fn whats_new(&mut self, _: &WhatsNew, window: &mut Window, cx: &mut Context<Self>) {
        self.open_in_new_tab(&crate::ui::whats_new::release_notes_url(None), window, cx);
        crate::ui::whats_new::dismiss(cx);
    }

    fn getting_started(&mut self, _: &GettingStarted, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(url) = getting_started_url() {
            self.open_in_new_tab(&url, window, cx);
        }
    }

    /// Format ▸ Font on a page: the page's own editing command on its selection.
    fn format_page(&mut self, command: &str) {
        if let Some(page) = self.shown_page_id() {
            self.engine.evaluate(page, &format!("document.execCommand('{command}'); undefined"), Box::new(|_| {}));
        }
    }

    /// The actions of this file, on the window's root.
    pub(super) fn menu_command_actions(
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        use crate::ui::text_services;
        use gpui::InteractiveElement as _;
        root.on_action(cx.listener(Self::restore_last_closed_tab))
            .on_action(cx.listener(Self::import_notes))
            .on_action(cx.listener(Self::import_easel))
            .on_action(cx.listener(Self::export_notes))
            .on_action(cx.listener(Self::share_tab))
            .on_action(cx.listener(Self::capture_full_page))
            .on_action(cx.listener(Self::capture_in_portrait_mode))
            .on_action(cx.listener(Self::restore_data))
            .on_action(cx.listener(Self::save_page_as))
            .on_action(cx.listener(Self::print_page))
            .on_action(cx.listener(Self::copy_url_as_quote))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| this.find_step(true, cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, _, cx| this.find_step(false, cx)))
            .on_action(cx.listener(Self::use_selection_to_find))
            .on_action(cx.listener(Self::jump_to_selection))
            .on_action(cx.listener(Self::force_reload))
            .on_action(cx.listener(|this, _: &ClearCookiesAndRefresh, _, _| this.clear_site_data(true)))
            .on_action(cx.listener(|this, _: &ClearCacheAndRefresh, _, _| this.clear_site_data(false)))
            .on_action(cx.listener(Self::toggle_picture_in_picture))
            .on_action(cx.listener(Self::open_page_in_other_engine))
            .on_action(cx.listener(Self::add_addon_to_webkit_pages))
            .on_action(cx.listener(Self::remove_webkit_addon))
            .on_action(cx.listener(Self::cast_page))
            .on_action(cx.listener(Self::view_source))
            .on_action(cx.listener(|this, _: &ShowDeveloperTools, _, cx| this.show_devtools(None, cx)))
            .on_action(cx.listener(|this, _: &crate::ui::chat::ToggleChat, window, cx| this.toggle_chat(window, cx)))
            .on_action(
                cx.listener(|this, _: &crate::ui::chat::NewChat, window, cx| this.show_chat(true, None, window, cx)),
            )
            .on_action(cx.listener(|this, _: &InspectElements, _, cx| this.show_devtools(Some("inspect"), cx)))
            .on_action(cx.listener(|this, _: &ShowJavaScriptConsole, _, cx| this.show_devtools(Some("console"), cx)))
            .on_action(cx.listener(|this, _: &ShowNetworkInspector, _, cx| this.show_devtools(Some("network"), cx)))
            .on_action(cx.listener(Self::toggle_developer_mode))
            .on_action(cx.listener(Self::toggle_pin_tab))
            .on_action(cx.listener(Self::paste_url_as_new_tab))
            .on_action(cx.listener(Self::reset_space_tabs_from_menu))
            .on_action(cx.listener(Self::view_history))
            .on_action(cx.listener(Self::view_archive))
            .on_action(cx.listener(Self::clear_archive))
            .on_action(
                cx.listener(|this, _: &AddExtension, window, cx| this.open_in_new_tab(WEB_STORE_URL, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ManageExtensions, window, cx| this.open_in_new_tab(EXTENSIONS_URL, window, cx)),
            )
            .on_action(cx.listener(Self::open_extension_from_menu))
            .on_action(cx.listener(Self::toggle_stay_on_top))
            .on_action(cx.listener(Self::getting_started))
            .on_action(cx.listener(Self::whats_new))
            .on_action(cx.listener(|this, _: &SupportOpenArc, window, cx| this.open_in_new_tab(TIPS_URL, window, cx)))
            .on_action(cx.listener(|this, _: &PrivacyPolicy, window, cx| this.open_in_new_tab(PRIVACY_URL, window, cx)))
            .on_action(cx.listener(|this, _: &TermsOfUse, window, cx| this.open_in_new_tab(TERMS_URL, window, cx)))
            .on_action(cx.listener(|this, _: &text_services::Bold, _, _| this.format_page("bold")))
            .on_action(cx.listener(|this, _: &text_services::Italic, _, _| this.format_page("italic")))
            .on_action(cx.listener(|this, _: &text_services::Underline, _, _| this.format_page("underline")))
    }
}

/// The clipboard's text for Paste URL as New Tab, trimmed; `None` without text or with more than a page's worth.
pub(super) fn pasted_navigation(cx: &App) -> Option<String> {
    // On the Mac each test copy already has its own named pasteboard.
    #[cfg(target_os = "macos")]
    let text = cx.read_from_clipboard()?.text()?;
    #[cfg(not(target_os = "macos"))]
    let text = crate::ui::settings::passwords::clipboard_text(cx)?;
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= 8192).then(|| text.to_owned())
}

thread_local! {
    /// Only for this launch. Even when Undo expires, a panel must not fall back to an ordinary tab.
    static PANEL_IDS: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// Each window's newest closed tab of this run, by the Archive revision it was read at.
    static LAST_CLOSED: RefCell<HashMap<EntityId, (u64, Option<String>)>> = RefCell::new(HashMap::new());
    /// Whether the app is the default browser, and when that was asked.
    static DEFAULT_BROWSER: std::cell::Cell<Option<(crate::clock::Instant, bool)>> = const { std::cell::Cell::new(None) };
}

pub(super) fn note_closed_panel(id: &str) {
    PANEL_IDS.with(|ids| ids.borrow_mut().insert(id.to_owned()));
}

fn last_tab_id(load: impl Fn(usize) -> Vec<openarc_core::sync::model::CoreTabArchiveEntry>) -> Option<String> {
    let newest = load(1).into_iter().next()?;
    if newest.archived_at < launch_time() {
        return None;
    }
    PANEL_IDS.with(|ids| {
        let ids = ids.borrow();
        if !ids.contains(&newest.id) {
            return Some(newest.id);
        }
        // The first real tab can be at most one row past the panels. Read in pages, not one query per panel.
        load(ids.len() + 1)
            .into_iter()
            .find(|entry| !ids.contains(&entry.id))
            .filter(|entry| entry.archived_at >= launch_time())
            .map(|entry| entry.id)
    })
}

/// Whether the app is the default browser, asked of the system at most every 2 s, as the menus ask on every change.
fn is_default_browser() -> bool {
    DEFAULT_BROWSER.with(|cached| {
        if let Some((asked, answer)) = cached.get()
            && asked.elapsed() < std::time::Duration::from_secs(2)
        {
            return answer;
        }
        let answer = openarc_native::settings::is_default_browser();
        cached.set(Some((crate::clock::Instant::now(), answer)));
        answer
    })
}

/// When this run of the app started, in seconds since 1970, as the Archive dates its entries.
fn launch_time() -> f64 {
    static LAUNCH: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *LAUNCH.get_or_init(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64())
    })
}

/// Notes the run's start, before any tab can close.
pub(crate) fn note_launch() {
    launch_time();
}

/// A published quote keeps at most this many characters (`BrowserShareConversion.maximumQuoteLength`).
const QUOTE_LIMIT: usize = 2000;

/// The selected text, widened to whole words at its ends as a text fragment needs; the person's selection is put
/// back before anything paints (the Mac app's `kSelectedTextExpression`).
const SELECTED_TEXT_SCRIPT: &str = r#"(() => {
  const selection = window.getSelection();
  if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
    return '';
  }
  const original = selection.getRangeAt(0);
  const range = original.cloneRange();
  if (typeof Intl.Segmenter === 'function') {
    const words = new Intl.Segmenter(undefined, { granularity: 'word' });
    const snap = (node, offset, toStart) => {
      if (node.nodeType !== Node.TEXT_NODE) {
        return offset;
      }
      for (const part of words.segment(node.data)) {
        const end = part.index + part.segment.length;
        if (part.isWordLike && part.index < offset && offset < end) {
          return toStart ? part.index : end;
        }
      }
      return offset;
    };
    range.setStart(range.startContainer, snap(range.startContainer, range.startOffset, true));
    range.setEnd(range.endContainer, snap(range.endContainer, range.endOffset, false));
  }
  selection.removeAllRanges();
  selection.addRange(range);
  const text = String(selection);
  selection.removeAllRanges();
  selection.addRange(original);
  return text;
})()"#;

/// The page's address with a text fragment for `quote`, its lines and words as the core's `quote_link_url` takes
/// them (`BrowserQuoteLink.urlString`).
fn quote_link(page_url: &str, quote: &str) -> Option<String> {
    use openarc_core::web::links::{CoreQuoteLine, CoreTextRange, quote_link_url};
    use unicode_segmentation::UnicodeSegmentation as _;
    let lines = quote
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .map(|line| {
            let words = line
                .split_word_bound_indices()
                .filter(|(_, word)| word.chars().any(char::is_alphanumeric))
                .map(|(start, word)| {
                    let utf16 = |end: usize| line[..end].encode_utf16().count() as u64;
                    CoreTextRange { start: utf16(start), end: utf16(start + word.len()) }
                })
                .collect();
            CoreQuoteLine { text: line, words }
        })
        .collect();
    quote_link_url(page_url.to_owned(), lines)
}

/// The name Save Page As suggests: the page's title, else the last part of its address or its host, without the
/// characters a file name cannot hold (`SavePageSuggestedBaseName`).
fn save_page_base_name(title: &str, url: &str) -> String {
    let candidate = if !title.is_empty() {
        title.to_owned()
    } else {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(host).to_owned()
    };
    let invalid = |character: char| matches!(character, '/' | ':' | '\\' | '?' | '%' | '*' | '|' | '"' | '<' | '>');
    let mut name: String =
        candidate.chars().map(|character| if invalid(character) { '-' } else { character }).collect();
    name = name.trim().to_owned();
    while name.contains("--") {
        name = name.replace("--", "-");
    }
    if name.is_empty() { crate::ui::settings::t("browser.save_page.default_filename") } else { name }
}

/// The format a page saves in for the name chosen off the Mac, as the engines number them: 1 one MHTML file, 2 the
/// HTML alone, 0 the complete page with its files.
#[cfg(any(not(target_os = "macos"), test))]
fn save_page_format(path: &std::path::Path) -> i32 {
    match path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mhtml" | "mht") => 1,
        Some("htm") => 2,
        _ => 0,
    }
}

/// Restart only once the choice is on disk. If the write failed, keep the picker open for another attempt.
fn schedule_restore(
    snapshots: &openarc_core::store::snapshots::CoreSessionSnapshots,
    file: &str,
    relaunch: impl FnOnce(),
    report: impl FnOnce(&str),
) {
    // A copy may have gone away while the confirmation was open. Don't restart into a missing restore point.
    if let Err(error) = std::fs::File::open(file) {
        report(&error.to_string());
        return;
    }
    match snapshots.schedule_restore(file.to_owned()) {
        Ok(()) => relaunch(),
        Err(error) => {
            log::error!("cannot restore {file}: {error}");
            report(&error.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_restore_reports_the_error_without_restarting() {
        // An ordinary file cannot contain a Restore Points directory, even when the test runs as root.
        let database = std::env::current_exe().unwrap().join("Session.sqlite");
        let snapshots =
            openarc_core::store::snapshots::CoreSessionSnapshots::new(database.to_string_lossy().into_owned());
        let mut message = String::new();
        let readable = std::env::current_exe().unwrap();
        schedule_restore(
            &snapshots,
            &readable.to_string_lossy(),
            || panic!("unexpected restart"),
            |error| message.push_str(error),
        );
        assert!(!message.is_empty());
    }

    #[test]
    fn only_a_readable_copy_can_schedule_a_restart() {
        use openarc_core::store::snapshots::CoreSessionSnapshots;
        let root = std::env::temp_dir().join(format!("openarc-restore-choice-{}", openarc_core::sync::uuid::random()));
        let database = root.join("Session.sqlite");
        let snapshots = CoreSessionSnapshots::new(database.to_string_lossy().into_owned());
        let directory = std::path::PathBuf::from(snapshots.directory_path());
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join("2026-12-20-12-34-00.sqlite");
        let mut restarts = 0;
        let mut failed = false;
        schedule_restore(&snapshots, &file.to_string_lossy(), || restarts += 1, |_| failed = true);
        assert!(failed);
        assert_eq!(restarts, 0);
        std::fs::write(&file, []).unwrap();
        schedule_restore(&snapshots, &file.to_string_lossy(), || restarts += 1, |error| panic!("{error}"));
        assert_eq!(restarts, 1);
        assert_eq!(std::fs::read_to_string(directory.join("restore-pending")).unwrap(), "2026-12-20-12-34-00.sqlite");
        assert!(!database.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_chosen_extension_picks_the_saved_format() {
        let format = |name: &str| save_page_format(std::path::Path::new(name));
        assert_eq!(format("Page.html"), 0);
        assert_eq!(format("Page"), 0);
        assert_eq!(format("Page.MHTML"), 1);
        assert_eq!(format("Page.mht"), 1);
        assert_eq!(format("Page.htm"), 2);
    }

    #[test]
    fn a_skipped_panel_never_reappears_as_a_tab_or_hides_an_older_tab_at_the_same_url() {
        let entry = |id: &str, time| {
            openarc_core::sync::archive::small_window_archive_entry(
                id.into(),
                format!("tab-{id}"),
                "https://example.test/same".into(),
                None,
                Some("space".into()),
                time,
            )
            .unwrap()
        };
        let now = launch_time();
        note_closed_panel("panel");
        let latest = |time| {
            last_tab_id(|limit| vec![entry("panel", now + 1.), entry("older", time)].into_iter().take(limit).collect())
        };
        assert_eq!(latest(now).as_deref(), Some("older"));
        assert_eq!(latest(now - 1.), None);
        PANEL_IDS.with(|ids| ids.borrow_mut().remove("panel"));
    }

    #[test]
    fn a_quote_links_to_its_text() {
        let link = quote_link("https://example.com/a", "hello world").unwrap();
        assert!(link.ends_with("#:~:text=hello%20world"), "{link}");
        assert!(quote_link("https://example.com/a", "  ").is_none());
    }

    #[test]
    fn save_page_names_the_file_after_the_page() {
        assert_eq!(save_page_base_name("A/B: C", "https://x.test/"), "A-B- C");
        assert_eq!(save_page_base_name("", "https://x.test/docs/page.html"), "page.html");
        assert_eq!(save_page_base_name("", "https://x.test/"), "x.test");
    }
}
