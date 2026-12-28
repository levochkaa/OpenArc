//! The app menus, item for item as the AppKit interface's main menu lists them (`BrowserMainMenu`), with its
//! shortcuts. What the shell does works; what it does not do yet shows unavailable, with the shortcut AppKit gives
//! it, so the menus read the same and fill in as the shell grows.

use gpui::{Action, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType};

use super::{
    settings::strings::{t, tf},
    text_input,
    window::{
        AddSplitView, BackToSearchResults, BringAllToFront, CaptureArea, ChangeSpaceProfile, ClearToday,
        CloseSplitPane, CloseTab, CloseWindow, CollapseAllFolders, CopyUrl, CopyUrlAsMarkdown, DescribeBoost,
        DuplicateTab, EditBoost, EditSpaceTheme, EnterFullScreen, ExpandAllFolders, ExpandCurrentSplit, FindInPage,
        GoBack, GoForward, HideApp, HideDistractingItems, HideOtherApps, HighlightSelection, InstallCurrentSiteAsApp,
        JoinMeeting, ManageSpaces, MinimizeWindow, NewEasel, NewFolder, NewNote, NewNoteInSplitView, NewSpace, NewTab,
        NextSpace, NextTab, OpenLocation, PreviousSpace, PreviousTab, Quit, Reload, RenameSpace, RenameTab,
        ReopenClosedTab, ResetTab, RevealCurrentTab, SelectSpace, SeparateFromSplit, SeparateSplit, ShowAllApps,
        StopLoading, SummarizePage, ToggleOpenPinnedTabs, ToggleReader, ToggleSidebar, ToggleSiteDarkMode,
        ToggleSplitOrientation, ToggleVideoViewer, ViewBoosts, ViewDownloads, ViewEasels, ViewLibrary, ViewMedia,
        WatchPage, ZoomWindow,
    },
};
use crate::ui::settings::ts;

gpui::actions!(
    openarc,
    [
        /// View ▸ Move Sidebar to the Right or Left: the sidebar changes sides in every window.
        ToggleSidebarPosition,
        /// The Dock's New Tab: the command bar in the front window, or a new window.
        DockNewTab,
        /// The Dock's New Window.
        DockNewWindow
    ]
);

/// The Dock icon's menu on the Mac, as the AppKit interface's `applicationDockMenu`: New Tab and New Window, then Show
/// and Close Small Windows. The system adds the window list.
pub fn set_dock_menu(cx: &gpui::App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let t = super::settings::strings::t;
    let mut items = vec![
        MenuItem::action(t("browser.dock_menu.new_tab"), DockNewTab),
        MenuItem::action(t("browser.menu.new_window"), DockNewWindow),
    ];
    if !super::small_window::handles(cx).is_empty() {
        items.extend([
            MenuItem::separator(),
            MenuItem::action(t("browser.dock_menu.show_small_windows"), super::small_window::ShowSmallWindows),
            MenuItem::action(t("browser.dock_menu.close_small_windows"), super::small_window::CloseSmallWindows),
        ]);
    }
    cx.set_dock_menu(items);
}

/// Windows: the taskbar button's jump list, the same tasks as the Mac's Dock menu. Each starts the launcher beside the
/// engine's folder with a switch the running shell takes over its socket (`crate::instance`).
#[cfg(windows)]
pub fn set_jump_list() {
    let t = super::settings::strings::t;
    let Some(program) = std::env::current_exe()
        .ok()
        .and_then(|chrome| Some(chrome.parent()?.parent()?.join("openarc.exe")))
        .filter(|program| program.exists())
    else {
        return;
    };
    // The package's alias has no icon of its own.
    let icon = program;
    let program = openarc_native::store_package::program().unwrap_or_else(|| icon.clone());
    let app_id = openarc_native::store_package::app_user_model_id().unwrap_or(openarc_native::app_id());
    let tasks = [
        (t("browser.dock_menu.new_tab"), "--new-tab"),
        (crate::ui::settings::t("browser.menu.new_window"), "--new-window"),
        (t("browser.dock_menu.show_small_windows"), "--show-small-windows"),
        (t("browser.dock_menu.close_small_windows"), "--close-small-windows"),
    ];
    let tasks: Vec<(&str, &str)> = tasks.iter().map(|(title, argument)| (title.as_str(), *argument)).collect();
    if let Err(error) = openarc_native::jump_list::set_tasks(app_id, &program, &icon, &tasks) {
        log::warn!("cannot set the taskbar's jump list: {error}");
    }
}

/// A menu item the shell does not do yet. Nothing handles it, so its item shows unavailable.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = openarc_menu, no_json)]
pub struct Unavailable(pub &'static str);

/// What the menus show that changes with the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuState {
    pub sidebar_visible: bool,
    pub sidebar_on_right: bool,
    pub sidebar_rail: bool,
    pub pinned_collapsed: bool,
    /// The shown tab is pinned: Tabs offers Unpin Tab instead of Pin Tab.
    pub shown_pinned: bool,
    pub spaces: Vec<String>,
    /// The Spaces' ids, beside their titles.
    pub space_ids: Vec<String>,
    /// The shown tab can take another pane, is in a Split View, and how that one shows.
    pub can_add_split: bool,
    pub in_split: bool,
    pub split_vertical: bool,
    pub split_expanded: bool,
    /// Spaces ▸ Change Profile: the profiles, by folder and name, and the selected Space's.
    pub profiles: Vec<(String, String)>,
    pub space_profile: String,
    /// The shown page is a website, whose Boost the editor can make or edit, and whether its site has one.
    pub can_edit_boost: bool,
    pub site_has_boost: bool,
    /// Archive ▸ Recently Closed: the latest closed tabs, by Archive entry and title.
    pub recently_closed: Vec<(String, String)>,
    /// Archive ▸ From iPhone: the account's phone and tablet tabs, the latest used first, by title and address.
    pub mobile_tabs: Vec<(String, String)>,
    /// Notify Me and New Boost from Description can show their sheets for the shown page.
    pub can_watch_page: bool,
    pub can_describe_boost: bool,
    /// The page tools work on the shown page; Reader shows and the site is dark, which their items check.
    pub can_use_page_tools: bool,
    /// Capture… outlines part of the shown page.
    pub can_capture_area: bool,
    pub reader_shown: bool,
    pub site_dark_mode_on: bool,
    /// The shown page is a website with a web app manifest: File offers Install Current Site as App.
    pub can_install_site: bool,
    /// Highlight Selection works on the shown page; it can go back, as Back to Search Results does.
    pub can_highlight_selection: bool,
    pub can_go_back: bool,
    /// View ▸ Show Toolbar and Show Bookmarks Bar are on.
    pub site_toolbar: bool,
    pub bookmarks_bar: bool,
    /// The state of the menus' other commands (`window::menu_commands`).
    pub extra: super::window::menu_commands::MenuExtras,
}

/// Archive ▸ From iPhone ▸ a tab: its page opens here as a new tab of the front window, the phone keeping its own.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct OpenMobileTab(pub String);

/// File ▸ New Chat (⌘⇧O) or View ▸ Show Chat (⌘B), as the Mac app has them.
fn chat_item(toggle: bool, extra: &super::window::menu_commands::MenuExtras) -> Option<MenuItem> {
    Some(if toggle {
        MenuItem::action(
            if extra.chat_shown { t("browser.menu.hide_chat") } else { t("browser.menu.show_chat") },
            super::chat::ToggleChat,
        )
        .disabled(!extra.supports_chats)
    } else {
        MenuItem::action(t("browser.menu.new_chat"), super::chat::NewChat).disabled(!extra.supports_chats)
    })
}

pub(super) fn unavailable(title: &'static str) -> MenuItem {
    MenuItem::action(t(title), Unavailable(title)).disabled(true)
}

/// The keys of the items that have them, as AppKit's `BrowserKeyboardShortcuts` gives them: the working items' and
/// the unavailable ones', so each item shows its shortcut.
pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    let key = |keys: String| super::keys(keys);
    let p = primary;
    let mut bindings = vec![
        KeyBinding::new(key(format!("{p}-shift-w")), CloseWindow, None),
        KeyBinding::new(key(format!("{p}-,")), super::settings::OpenSettings, None),
        KeyBinding::new(key(format!("{p}-n")), super::window::windows::NewWindow, None),
        KeyBinding::new(key(format!("{p}-shift-n")), super::window::windows::NewIncognitoWindow, None),
        KeyBinding::new(key(format!("ctrl-{p}-h")), HighlightSelection, None),
        KeyBinding::new(key(format!("{p}-alt-s")), BackToSearchResults, None),
        KeyBinding::new(key(format!("{p}-alt-v")), super::window::menu_commands::PasteUrlAsNewTab, None),
        KeyBinding::new(key(format!("{p}-.")), StopLoading, None),
        KeyBinding::new(key(format!("{p}-alt-down")), NextTab, None),
        KeyBinding::new(key(format!("{p}-alt-up")), PreviousTab, None),
        KeyBinding::new(key(format!("{p}-shift-]")), NextTab, None),
        KeyBinding::new(key(format!("{p}-shift-[")), PreviousTab, None),
        KeyBinding::new(key(format!("{p}-shift-k")), ClearToday, None),
        KeyBinding::new(key(format!("{p}-d")), super::window::menu_commands::TogglePinTab, None),
        KeyBinding::new(key(format!("{p}-shift-j")), ViewDownloads, None),
        KeyBinding::new(key(format!("{p}-shift-l")), ViewLibrary, None),
        KeyBinding::new("ctrl-shift-=", AddSplitView, None),
        KeyBinding::new("ctrl-shift--", CloseSplitPane, None),
        KeyBinding::new("ctrl-shift-e", NewEasel, None),
        KeyBinding::new(key(format!("{p}-shift-d")), super::window::ToggleSiteToolbar, None),
        KeyBinding::new(key(format!("{p}-shift-b")), super::window::ToggleBookmarksBar, None),
        KeyBinding::new(key(format!("{p}-shift-2")), CaptureArea, None),
    ];
    bindings.extend(super::zoom::key_bindings(primary));
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("cmd-h", HideApp, None),
            KeyBinding::new("cmd-alt-h", HideOtherApps, None),
            KeyBinding::new("cmd-m", MinimizeWindow, None),
            KeyBinding::new("ctrl-cmd-f", EnterFullScreen, None),
            KeyBinding::new("ctrl-cmd-j", JoinMeeting, None),
            KeyBinding::new("ctrl-cmd-r", ToggleReader, None),
            KeyBinding::new("ctrl-shift-n", NewNote, None),
            KeyBinding::new("ctrl-alt-n", NewNoteInSplitView, None),
        ]);
    }
    // Only the Mac shows these items; elsewhere their keys stay the page's.
    if cfg!(target_os = "macos") {
        use super::window::menu_commands as commands;
        bindings.push(KeyBinding::new("ctrl-cmd-n", super::window::windows::NewBlankWindow, None));
        // Find and Replace has no action for a browser window.
        bindings.push(KeyBinding::new("cmd-alt-f", Unavailable("browser.menu.find_and_replace"), None));
        bindings.extend([
            KeyBinding::new("cmd-shift-t", commands::RestoreLastClosedTab, None),
            KeyBinding::new("cmd-shift-s", commands::SavePageAs, None),
            KeyBinding::new("cmd-p", commands::PrintPage, None),
            KeyBinding::new("ctrl-cmd-shift-c", commands::CopyUrlAsQuote, None),
            KeyBinding::new("cmd-g", commands::FindNext, None),
            KeyBinding::new("cmd-shift-g", commands::FindPrevious, None),
            KeyBinding::new("cmd-j", commands::JumpToSelection, None),
            KeyBinding::new("cmd-shift-r", commands::ForceReload, None),
            KeyBinding::new("cmd-alt-u", commands::ViewSource, None),
            KeyBinding::new("cmd-alt-i", commands::ShowDeveloperTools, None),
            KeyBinding::new("cmd-alt-c", commands::InspectElements, None),
            KeyBinding::new("cmd-alt-j", commands::ShowJavaScriptConsole, None),
            KeyBinding::new("ctrl-d", commands::ToggleDeveloperMode, None),
            KeyBinding::new("cmd-y", commands::ViewHistory, None),
            KeyBinding::new("cmd-♡", commands::SetAsDefaultBrowser, None),
        ]);
    }
    bindings.extend(super::text_services::key_bindings(primary));
    // After Format's Bold, which a page or a text field takes first: ⌘B shows the chat, as in the Mac app.
    bindings.extend([
        KeyBinding::new(key(format!("{p}-b")), super::chat::ToggleChat, None),
        KeyBinding::new(key(format!("{p}-shift-o")), super::chat::NewChat, None),
    ]);
    bindings
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PanelMenu {
    pub available: bool,
    pub navigation: super::panel_actions::Navigation,
    pub web: bool,
    pub matches: bool,
}

thread_local! {
    static PANEL:std::cell::Cell<Option<(gpui::WindowId,PanelMenu)>>=const{std::cell::Cell::new(None)};
}

pub(super) fn panel(id: gpui::WindowId, state: PanelMenu, cx: &gpui::App) {
    if PANEL.replace(Some((id, state))) != Some((id, state)) {
        refresh(cx);
    }
}
pub(super) fn clear_panel(id: gpui::WindowId, cx: &gpui::App) {
    if PANEL.get().is_some_and(|(owner, _)| owner == id) {
        PANEL.set(None);
        refresh(cx);
    }
}

thread_local! {
    /// The state the menus were set for last, so they can be set again as the keys change.
    static LAST: std::cell::RefCell<MenuState> = std::cell::RefCell::new(MenuState::default());
}

/// Sets the app menus for the window's state.
pub fn set(state: &MenuState, cx: &gpui::App) {
    LAST.with(|last| last.replace(state.clone()));
    cx.set_menus(menus(state));
    openarc_native::full_screen_shortcut();
    // AppKit lists the windows anew, front first; the Window menu keeps them oldest first.
    openarc_native::order_windows_menu();
    openarc_native::place_writing_tools();
}

pub(crate) fn page_engine_title(on_webkit: bool) -> String {
    if on_webkit {
        t("browser.menu.open_page_in_chromium")
    } else {
        // The system's web view by its own name on Windows and Linux.
        t("browser.menu.open_page_in_webkit").replace("WebKit", crate::engine::webkit::display_name())
    }
}

/// The app menus for the window's state.
pub fn menus(state: &MenuState) -> Vec<Menu> {
    use super::{text_services, window::menu_commands as commands};
    let extra = &state.extra;
    let panel = PANEL.get().map(|(_, state)| state);
    let has_page = panel.map_or(extra.has_tab, |p| p.available);
    let [undo, redo] = text_services::undo_items();
    let spaces = state.spaces.iter().zip(&state.space_ids).enumerate().map(|(index, (title, id))| {
        let title = if title.is_empty() {
            tf("browser.space.default_title", &[&(index + 1).to_string()])
        } else {
            title.clone()
        };
        MenuItem::action(title, SelectSpace(id.clone())).checked(state.extra.selected_space == Some(index))
    });
    vec![
        Menu::new(t("browser.settings.general.theme.default")).items([
            MenuItem::action(tf("browser.menu.about", &["OpenArc"]), super::about::OpenAbout),
            MenuItem::separator(),
            MenuItem::action(t("browser.menu.settings"), super::settings::OpenSettings),
            MenuItem::action(t("browser.menu.set_as_default_browser"), commands::SetAsDefaultBrowser)
                .checked(extra.default_browser)
                .disabled(extra.default_browser),
            MenuItem::separator(),
            MenuItem::action(t("browser.menu.import_from_browser"), super::onboarding::ImportFromBrowser),
            // Sparkle's, from the Mac app the shell runs in; the shell's own on Windows and Linux.
            MenuItem::action(t("browser.menu.check_for_updates"), super::updates::CheckForUpdates),
            MenuItem::separator(),
            MenuItem::os_submenu(t("browser.menu.services"), SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(tf("browser.menu.hide", &["OpenArc"]), HideApp),
            MenuItem::action(t("browser.menu.hide_others"), HideOtherApps),
            MenuItem::action(t("browser.menu.show_all"), ShowAllApps),
            MenuItem::separator(),
            MenuItem::action(tf("browser.menu.quit", &["OpenArc"]), Quit),
        ]),
        Menu::new(t("browser.menu.file")).items(
            [
                MenuItem::action(t("browser.menu.new_tab"), NewTab),
                MenuItem::action(t("browser.menu.new_window"), super::window::windows::NewWindow),
                MenuItem::action(t("browser.menu.blank_window"), super::window::windows::NewBlankWindow),
                MenuItem::action(t("browser.menu.new_incognito_window"), super::window::windows::NewIncognitoWindow),
                MenuItem::action(t("browser.menu.new_little_window"), super::small_window::NewSmallWindow),
                MenuItem::action(t("browser.menu.new_easel"), NewEasel),
                MenuItem::action(t("browser.menu.restore_last_closed_tab"), commands::RestoreLastClosedTab)
                    .disabled(!extra.can_restore_closed),
                MenuItem::separator(),
                MenuItem::action(t("browser.menu.open_location"), OpenLocation),
                MenuItem::separator(),
                MenuItem::action(t("browser.menu.new_profile"), commands::NewProfile),
                MenuItem::action(t("browser.menu.new_note"), NewNote),
                MenuItem::action(t("browser.menu.new_note_in_split"), NewNoteInSplitView)
                    .disabled(!state.can_add_split),
                MenuItem::action(t("browser.menu.import_notes"), commands::ImportNotes).disabled(!extra.supports_notes),
                MenuItem::action(t("browser.menu.export_notes"), commands::ExportNotes)
                    .disabled(!extra.can_export_notes),
                MenuItem::action(t("browser.menu.import_easel"), commands::ImportEasel),
            ]
            .into_iter()
            .chain(chat_item(false, extra))
            .chain([
                MenuItem::separator(),
                MenuItem::action(t("browser.web_app.close_window_action"), CloseWindow),
                MenuItem::action(t("browser.menu.close_tab"), CloseTab),
                MenuItem::separator(),
                MenuItem::action(t("browser.menu.share_tab"), commands::ShareTab)
                    .disabled(!extra.has_tab || !crate::platform::SHARES),
                MenuItem::action(t("browser.menu.capture_area"), CaptureArea).disabled(!state.can_capture_area),
                MenuItem::action(t("browser.site.capture_full_page"), commands::CaptureFullPage)
                    .disabled(!extra.has_tab),
                MenuItem::action(t("browser.capture.portrait"), super::window::CaptureInPortraitMode)
                    .disabled(!state.can_capture_area),
                MenuItem::action(t("browser.menu.save_page_as"), commands::SavePageAs).disabled(!has_page),
                MenuItem::action(t("browser.menu.print"), commands::PrintPage).disabled(!has_page),
                MenuItem::separator(),
                MenuItem::action(t("browser.bookmarks.add_page_title"), super::window::ToggleBookmark),
            ])
            // Only for a website with a web app manifest, as AppKit hides it otherwise.
            .chain(state.can_install_site.then(|| {
                MenuItem::action(super::settings::strings::t("browser.web_app.install_action"), InstallCurrentSiteAsApp)
            })),
        ),
        Menu::new(t("browser.menu.edit")).items(
            vec![
                // A page undoes its own typing; the shell's editors undo theirs.
                undo,
                redo,
                MenuItem::separator(),
                MenuItem::os_action(t("browser.menu.cut"), text_input::Cut, OsAction::Cut),
                MenuItem::os_action(t("browser.menu.copy"), text_input::Copy, OsAction::Copy),
                MenuItem::action(t("browser.library.capture.copy_url"), CopyUrl),
                MenuItem::action(t("browser.menu.copy_link_as_markdown"), CopyUrlAsMarkdown),
                MenuItem::action(t("browser.menu.copy_link_as_quote"), commands::CopyUrlAsQuote)
                    .disabled(!extra.web_page),
                MenuItem::action(t("browser.menu.highlight_selection"), HighlightSelection)
                    .disabled(!state.can_highlight_selection),
                MenuItem::os_action(t("browser.menu.paste"), text_input::Paste, OsAction::Paste),
                text_services::paste_and_match_style(),
                MenuItem::action(t("browser.menu.paste_url_as_new_tab"), commands::PasteUrlAsNewTab)
                    .disabled(!extra.can_paste_url),
                text_services::delete(),
                MenuItem::os_action(t("browser.menu.select_all"), text_input::SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::submenu(
                    Menu::new(t("browser.menu.find.title")).items([
                        MenuItem::action(t("browser.menu.find"), FindInPage),
                        // AppKit's has no action for a browser window either.
                        unavailable("browser.menu.find_and_replace"),
                        MenuItem::action(t("browser.menu.find_next"), commands::FindNext)
                            .disabled(!panel.map_or(extra.can_step_find, |p| p.matches)),
                        MenuItem::action(t("browser.menu.find_previous"), commands::FindPrevious)
                            .disabled(!panel.map_or(extra.can_step_find, |p| p.matches)),
                        MenuItem::action(t("browser.menu.use_selection_to_find"), commands::UseSelectionToFind)
                            .disabled(!extra.has_tab),
                        MenuItem::action(t("browser.menu.jump_to_selection"), commands::JumpToSelection)
                            .disabled(!extra.has_tab),
                    ]),
                ),
            ]
            .into_iter()
            .chain(text_services::submenus())
            .chain([MenuItem::separator()]),
        ),
        Menu::new(t("browser.menu.view")).items(
            [
                MenuItem::submenu(
                    Menu::new(t("browser.menu.appearance")).items([
                        MenuItem::action(
                            t("browser.settings.chat.dictation_language_automatic"),
                            commands::UseAutomaticAppearance,
                        )
                        .checked(extra.appearance == "system"),
                        MenuItem::action(t("browser.reader.theme.light"), commands::UseLightAppearance)
                            .checked(extra.appearance == "light"),
                        MenuItem::action(t("browser.reader.theme.dark"), commands::UseDarkAppearance)
                            .checked(extra.appearance == "dark"),
                    ]),
                ),
                MenuItem::separator(),
                MenuItem::action(
                    if state.sidebar_visible { t("browser.menu.hide_sidebar") } else { t("browser.menu.show_sidebar") },
                    ToggleSidebar,
                ),
                MenuItem::action(
                    if state.sidebar_rail {
                        t("browser.menu.show_sidebar_titles")
                    } else {
                        t("browser.menu.show_only_sidebar_icons")
                    },
                    super::window::sidebar_width::ToggleSidebarRail,
                ),
                MenuItem::action(
                    if state.sidebar_on_right {
                        t("browser.menu.move_sidebar_left")
                    } else {
                        t("browser.menu.move_sidebar_right")
                    },
                    ToggleSidebarPosition,
                ),
            ]
            .into_iter()
            .chain(chat_item(true, extra))
            .chain([
                MenuItem::action(
                    if state.site_toolbar { t("browser.menu.hide_toolbar") } else { t("browser.menu.show_toolbar") },
                    super::window::ToggleSiteToolbar,
                ),
                MenuItem::action(t("browser.menu.customize_toolbar"), super::window::CustomizeToolbar),
                MenuItem::action(t("browser.settings.content.show_bookmarks_bar"), super::window::ToggleBookmarksBar)
                    .checked(state.bookmarks_bar),
                MenuItem::action(
                    if state.pinned_collapsed {
                        t("browser.menu.expand_pinned")
                    } else {
                        t("browser.menu.collapse_pinned")
                    },
                    ToggleOpenPinnedTabs,
                ),
                MenuItem::separator(),
                MenuItem::action(t("browser.navigation.stop_loading"), StopLoading)
                    .disabled(panel.is_some_and(|p| !p.navigation.loading)),
                MenuItem::action(t("browser.menu.refresh_page"), Reload).disabled(panel.is_some_and(|p| !p.available)),
                MenuItem::action(t("browser.menu.force_refresh"), commands::ForceReload).disabled(!has_page),
                MenuItem::action(t("browser.menu.clear_cookies_and_refresh"), commands::ClearCookiesAndRefresh)
                    .disabled(!extra.has_tab),
                MenuItem::action(t("browser.menu.clear_cache_and_refresh"), commands::ClearCacheAndRefresh)
                    .disabled(!extra.has_tab),
                MenuItem::separator(),
                MenuItem::action(t("browser.menu.add_split_view"), AddSplitView).disabled(!state.can_add_split),
                MenuItem::action(t("browser.menu.close_split_pane"), CloseSplitPane).disabled(!state.in_split),
                MenuItem::action(t("browser.menu.separate_page_from_split_view"), SeparateFromSplit)
                    .disabled(!state.in_split),
                MenuItem::action(t("browser.split.separate_all_tabs"), SeparateSplit).disabled(!state.in_split),
                MenuItem::action(
                    if state.split_vertical {
                        t("browser.split.convert_to_horizontal")
                    } else {
                        t("browser.split.convert_to_vertical")
                    },
                    ToggleSplitOrientation,
                )
                .disabled(!state.in_split),
                MenuItem::action(
                    if state.split_expanded {
                        t("browser.menu.show_all_split_panes")
                    } else {
                        t("browser.menu.expand_current_split")
                    },
                    ExpandCurrentSplit,
                )
                .disabled(!state.in_split),
                MenuItem::separator(),
                MenuItem::action(t("browser.web_app.zoom_reset_action"), super::zoom::ZoomToActualSize),
                MenuItem::action(t("browser.web_app.zoom_in_action"), super::zoom::ZoomIn),
                MenuItem::action(t("browser.web_app.zoom_out_action"), super::zoom::ZoomOut),
                MenuItem::separator(),
                MenuItem::action(t("browser.menu.toggle_reader"), ToggleReader)
                    .checked(state.reader_shown)
                    .disabled(!state.can_use_page_tools),
                MenuItem::action(t("browser.menu.summarize_page"), SummarizePage).disabled(!state.can_use_page_tools),
                MenuItem::action(t("browser.menu.toggle_video_viewer"), ToggleVideoViewer)
                    .disabled(!state.can_use_page_tools),
                MenuItem::action(t("browser.menu.toggle_site_dark_mode"), ToggleSiteDarkMode)
                    .checked(state.site_dark_mode_on)
                    .disabled(!state.can_use_page_tools),
                MenuItem::action(t("browser.menu.hide_distracting_items"), HideDistractingItems)
                    .disabled(!state.can_edit_boost),
                MenuItem::action(t("browser.menu.watch_page"), WatchPage).disabled(!state.can_watch_page),
                MenuItem::action(t("browser.menu.describe_boost"), DescribeBoost).disabled(!state.can_describe_boost),
                MenuItem::separator(),
                MenuItem::action(
                    if extra.in_picture_in_picture {
                        t("browser.menu.close_picture_in_picture")
                    } else {
                        t("browser.menu.open_picture_in_picture")
                    },
                    commands::TogglePictureInPicture,
                )
                .disabled(!extra.can_picture_in_picture),
                MenuItem::action(crate::ui::settings::t("browser.calendar.join_meeting"), JoinMeeting)
                    .disabled(!extra.can_join_meeting),
                MenuItem::action(t("browser.menu.cast"), commands::CastPage).disabled(!extra.can_cast),
                MenuItem::action(
                    page_engine_title(extra.page_engine_switch == Some(true)),
                    crate::ui::window::OpenPageInOtherEngine,
                )
                .disabled(extra.page_engine_switch.is_none()),
            ])
            .chain(
                crate::platform::supports_webkit_addons()
                    .then(|| {
                        [
                            MenuItem::action(
                                t("browser.menu.add_addon_to_webkit"),
                                crate::ui::window::AddAddonToWebKitPages,
                            )
                            .disabled(!extra.webkit_addon_page),
                            MenuItem::submenu(Menu::new(t("browser.menu.webkit_addons")).items(
                                if extra.webkit_addons.is_empty() {
                                    vec![unavailable("browser.menu.webkit_addons.empty")]
                                } else {
                                    extra
                                        .webkit_addons
                                        .iter()
                                        .map(|(id, title)| {
                                            MenuItem::action(
                                                title.clone(),
                                                crate::ui::window::RemoveWebKitAddon(id.clone()),
                                            )
                                        })
                                        .collect()
                                },
                            )),
                        ]
                    })
                    .into_iter()
                    .flatten(),
            )
            .chain([
                MenuItem::action(
                    if state.site_has_boost { t("browser.menu.edit_boost") } else { t("browser.menu.boost_this_site") },
                    EditBoost,
                )
                .disabled(!state.can_edit_boost),
                MenuItem::separator(),
                MenuItem::submenu(
                    Menu::new(t("browser.menu.developer")).items(
                        [
                            MenuItem::action(t("browser.menu.view_source"), commands::ViewSource)
                                .disabled(!panel.map_or(extra.web_page, |p| p.web)),
                            MenuItem::action(t("browser.menu.developer_tools"), commands::ShowDeveloperTools)
                                .disabled(!extra.has_tab),
                            MenuItem::action(t("browser.menu.inspect_elements"), commands::InspectElements)
                                .disabled(!extra.has_tab),
                            MenuItem::action(t("browser.menu.javascript_console"), commands::ShowJavaScriptConsole)
                                .disabled(!extra.has_tab),
                            MenuItem::action(t("browser.menu.network_inspector"), commands::ShowNetworkInspector)
                                .disabled(!extra.has_tab),
                            MenuItem::action(
                                ts("browser.menu.allow_javascript_from_apple_events"),
                                commands::ToggleJavaScriptFromAppleEvents,
                            )
                            .checked(extra.javascript_from_apple_events),
                            MenuItem::action(
                                if extra.developer_mode == Some(true) {
                                    ts("browser.menu.developer_mode_off")
                                } else {
                                    ts("browser.menu.developer_mode_on")
                                },
                                commands::ToggleDeveloperMode,
                            )
                            .disabled(extra.developer_mode.is_none()),
                        ]
                        .into_iter()
                        // Only while the tools open in a window of their own: the way back to docking them, whose edge menu
                        // is gone then.
                        .chain(extra.devtools_undocked.then(|| {
                            MenuItem::action(t("browser.devtools.dock_back"), commands::DockDeveloperToolsAgain)
                        })),
                    ),
                ),
                MenuItem::action(t("browser.menu.open_extensions"), super::window::OpenExtensions),
                MenuItem::separator(),
                MenuItem::os_action(t("browser.menu.enter_full_screen"), EnterFullScreen, OsAction::ToggleFullScreen),
            ]),
        ),
        Menu::new(t("browser.menu.spaces")).items(
            [
                MenuItem::action(t("browser.menu.new_space_ellipsis"), NewSpace),
                MenuItem::action(t("browser.menu.edit_theme"), EditSpaceTheme),
                MenuItem::action(t("browser.menu.rename_space"), RenameSpace),
                MenuItem::submenu(Menu::new(t("browser.menu.change_profile")).items(if state.profiles.is_empty() {
                    vec![unavailable("browser.context.direction_default")]
                } else {
                    state
                        .profiles
                        .iter()
                        .map(|(directory, name)| {
                            MenuItem::action(name.clone(), ChangeSpaceProfile(directory.clone()))
                                .checked(*directory == state.space_profile)
                        })
                        .collect()
                })),
                MenuItem::separator(),
                MenuItem::action(t("browser.menu.select_next_space"), NextSpace),
                MenuItem::action(t("browser.menu.select_previous_space"), PreviousSpace),
                MenuItem::separator(),
            ]
            .into_iter()
            .chain(spaces)
            .chain([MenuItem::separator(), MenuItem::action(t("browser.menu.manage_spaces"), ManageSpaces)]),
        ),
        Menu::new(t("browser.menu.tabs")).items([
            MenuItem::action(t("browser.menu.new_tab"), NewTab),
            MenuItem::action(
                if state.shown_pinned { t("browser.menu.unpin_tab") } else { t("browser.menu.pin_tab") },
                commands::TogglePinTab,
            )
            .disabled(!state.shown_pinned && !extra.can_toggle_pin),
            MenuItem::action(t("browser.menu.new_folder_ellipsis"), NewFolder),
            MenuItem::action(t("browser.menu.duplicate_tab"), DuplicateTab),
            MenuItem::action(t("browser.menu.rename_tab"), RenameTab),
            MenuItem::action(t("browser.menu.reset_tab_to_pinned_url"), ResetTab),
            MenuItem::separator(),
            MenuItem::action(t("browser.menu.select_next_tab"), NextTab),
            MenuItem::action(t("browser.menu.select_previous_tab"), PreviousTab),
            MenuItem::action(t("browser.menu.reveal_current_tab"), RevealCurrentTab),
            MenuItem::separator(),
            MenuItem::action(t("browser.menu.collapse_all_folders"), CollapseAllFolders),
            MenuItem::action(t("browser.menu.expand_all_folders"), ExpandAllFolders),
            MenuItem::separator(),
            MenuItem::action(t("browser.menu.clear_temporary_tabs"), ClearToday),
            MenuItem::action(t("browser.menu.reset_space_tabs"), commands::ResetSpaceTabs)
                .disabled(!extra.can_reset_space),
        ]),
        Menu::new(t("browser.menu.archive")).items([
            MenuItem::action(t("browser.menu.go_back"), GoBack).disabled(panel.is_some_and(|p| !p.navigation.back)),
            MenuItem::action(t("browser.menu.go_forward"), GoForward)
                .disabled(panel.is_some_and(|p| !p.navigation.forward)),
            MenuItem::action(t("browser.menu.back_to_search_results"), BackToSearchResults)
                .disabled(!state.can_go_back),
            MenuItem::separator(),
            MenuItem::action(t("browser.menu.history"), commands::ViewHistory),
            MenuItem::submenu(Menu::new(t("browser.menu.recently_closed")).items(
                if state.recently_closed.is_empty() {
                    vec![unavailable("browser.menu.recently_closed_empty")]
                } else {
                    state
                        .recently_closed
                        .iter()
                        .map(|(id, title)| MenuItem::action(title.clone(), ReopenClosedTab(id.clone())))
                        .collect()
                },
            )),
            MenuItem::submenu(Menu::new(t("browser.menu.from_iphone")).items(if state.mobile_tabs.is_empty() {
                vec![unavailable("browser.menu.from_iphone.empty")]
            } else {
                state
                    .mobile_tabs
                    .iter()
                    .map(|(title, url)| MenuItem::action(title.clone(), OpenMobileTab(url.clone())))
                    .collect()
            })),
            MenuItem::action(t("browser.archive.view"), commands::ViewArchive).disabled(!extra.can_browse_archive),
            MenuItem::action(t("browser.archive.clear"), commands::ClearArchive).disabled(!extra.can_browse_archive),
        ]),
        Menu::new(t("browser.menu.extensions")).items(
            extra
                .extensions
                .iter()
                .map(|(id, name)| MenuItem::action(name.clone(), commands::OpenExtensionFromMenu(id.clone())))
                .chain((!extra.extensions.is_empty()).then(MenuItem::separator))
                .chain([
                    MenuItem::action(t("browser.extensions.add"), commands::AddExtension),
                    MenuItem::action(t("browser.menu.manage_extensions"), commands::ManageExtensions),
                ])
                .collect::<Vec<_>>(),
        ),
        window_menu(extra),
        Menu::new(t("browser.menu.help")).items([
            MenuItem::action(t("browser.menu.show_welcome"), commands::ShowWelcome),
            MenuItem::action(t("browser.menu.getting_started"), commands::GettingStarted),
            MenuItem::action(super::settings::strings::t("browser.menu.whats_new"), commands::WhatsNew),
            MenuItem::action(t("browser.menu.keyboard_shortcuts"), commands::KeyboardShortcuts),
            MenuItem::action(t("browser.menu.contact_team"), commands::ContactTeam),
            MenuItem::action(t("browser.menu.report_issue"), commands::ReportIssue),
            MenuItem::action(t("browser.menu.support_openarc"), commands::SupportOpenArc),
            MenuItem::action(t("browser.menu.restore_data"), commands::RestoreData).disabled(!extra.can_restore_data),
            MenuItem::separator(),
            MenuItem::action(t("browser.menu.privacy_policy"), commands::PrivacyPolicy),
            MenuItem::action(t("browser.menu.terms_of_use"), commands::TermsOfUse),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new(t("browser.menu.troubleshooting")).items([
                #[cfg(target_os = "macos")]
                super::trace::menu_item(),
                #[cfg(not(target_os = "macos"))]
                unavailable("browser.menu.record_trace"),
                MenuItem::action(t("browser.menu.task_manager"), super::task_manager::OpenTaskManager),
                MenuItem::action(t("browser.menu.reveal_data"), commands::RevealData),
                MenuItem::action(t("browser.menu.copy_info"), commands::CopyInfo),
            ])),
        ]),
    ]
}

fn window_menu(extra: &super::window::menu_commands::MenuExtras) -> Menu {
    use super::window::menu_commands as commands;
    let library = if extra.library_open { "browser.menu.close_library" } else { "browser.menu.open_library" };
    Menu::new(t("browser.menu.window")).items([
        MenuItem::action(t("browser.menu.stay_on_top"), commands::ToggleStayOnTop)
            .disabled(!extra.can_stay_on_top)
            .checked(extra.stay_on_top),
        // AppKit adds Minimize All and Zoom All as their Option alternates.
        MenuItem::os_action(t("browser.menu.minimize"), MinimizeWindow, OsAction::Minimize),
        MenuItem::os_action(t("browser.menu.zoom"), ZoomWindow, OsAction::Zoom),
        MenuItem::separator(),
        MenuItem::action(t(library), ViewLibrary),
        MenuItem::action(t("browser.menu.view_downloads_ellipsis"), ViewDownloads).disabled(!extra.can_view_downloads),
        MenuItem::action(t("browser.menu.view_easels"), ViewEasels).disabled(!extra.can_view_easels),
        MenuItem::action(t("browser.menu.view_media"), ViewMedia),
        MenuItem::action(t("browser.menu.view_boosts_ellipsis"), ViewBoosts).disabled(!extra.can_view_boosts),
        MenuItem::separator(),
        MenuItem::os_action(t("browser.menu.bring_all_to_front"), BringAllToFront, OsAction::BringAllToFront),
    ])
}

/// The menu of the app's button in the window's title strip (`window/title_strip.rs`), where no menu bar shows: the
/// commands the Mac has in its menu bar. The everyday ones come first and the app's own last, the menus themselves
/// between them as submenus. Leaves out what a page or a field does by its own keys (Copy, Paste) and what only the
/// Mac has. With each item the action it runs, or none.
pub(super) fn window_menu_items(
    state: &MenuState,
    window: &gpui::Window,
    cx: &gpui::App,
) -> (Vec<openarc_native::MenuItem>, Vec<Option<Box<dyn Action>>>) {
    use super::window::{menu_commands as commands, windows};
    let mut menus = menus(state);
    // Taken out of the menus, so no command is listed twice.
    let mut take = |actions: &[&dyn Action]| -> Vec<MenuItem> {
        actions
            .iter()
            .filter_map(|wanted| {
                let mut found = None;
                for menu in &mut menus {
                    menu.items.retain(|item| {
                        let same = matches!(item, MenuItem::Action { action, .. } if action.partial_eq(*wanted));
                        if same && found.is_none() {
                            found = Some(item.clone());
                        }
                        !same
                    });
                }
                found
            })
            .collect()
    };
    let new = take(&[
        &NewTab,
        &OpenLocation,
        &windows::NewWindow,
        &windows::NewIncognitoWindow,
        &super::small_window::NewSmallWindow,
    ]);
    let view = take(&[&ToggleSidebar, &super::window::ToggleSiteToolbar, &EnterFullScreen]);
    let app = take(&[
        &super::onboarding::ImportFromBrowser,
        &commands::SetAsDefaultBrowser,
        &super::settings::OpenSettings,
        &super::updates::CheckForUpdates,
        &super::about::OpenAbout,
    ]);
    let end = take(&[&CloseWindow, &Quit]);
    // The first menu is the app's own.
    let submenus = menus.into_iter().skip(1).map(MenuItem::Submenu).collect();
    let symbols = SUBMENU_SYMBOLS.iter().rev().copied().collect();
    let mut rows = MenuRows { window, cx, submenu_symbols: symbols, items: Vec::new(), actions: Vec::new() };
    for group in [new, view, submenus, app, end] {
        rows.separator(0);
        rows.add(group, 0);
    }
    (rows.items, rows.actions)
}

/// The symbols of the menus after the app's own, in the menu bar's order: File, Edit, View, Spaces, Tabs, Archive,
/// Extensions, Window and Help.
const SUBMENU_SYMBOLS: [&str; 9] = [
    "doc",
    "pencil",
    "eyeglasses",
    "square.stack",
    "menubar.rectangle",
    "archivebox",
    "puzzlepiece.extension",
    "macwindow.on.rectangle",
    "questionmark.circle",
];

/// The rows of [`window_menu_items`] as they are made.
struct MenuRows<'a> {
    window: &'a gpui::Window,
    cx: &'a gpui::App,
    /// What is left of [`SUBMENU_SYMBOLS`], the next one last.
    submenu_symbols: Vec<&'static str>,
    items: Vec<openarc_native::MenuItem>,
    actions: Vec<Option<Box<dyn Action>>>,
}

impl MenuRows<'_> {
    fn separator(&mut self, depth: i32) {
        // The menu itself drops separators at an end and beside each other.
        self.items.push(openarc_native::MenuItem::separator().nested(depth));
        self.actions.push(None);
    }

    fn add(&mut self, items: Vec<MenuItem>, depth: i32) {
        let alone = items.len() == 1;
        for item in items {
            match item {
                MenuItem::Separator => self.separator(depth),
                MenuItem::Submenu(menu) => {
                    let place = self.items.len();
                    let mut row = openarc_native::MenuItem::new(menu.name.to_string(), true).nested(depth);
                    row.symbol = if depth == 0 { self.submenu_symbols.pop().map(str::to_owned) } else { None };
                    self.items.push(row);
                    self.actions.push(None);
                    self.add(menu.items, depth + 1);
                    if self.actions[place + 1..].iter().all(Option::is_none) {
                        self.items.truncate(place);
                        self.actions.truncate(place);
                    }
                }
                MenuItem::SystemMenu(_) => {}
                MenuItem::Action { name, action, os_action, checked, disabled } => {
                    // An empty list says so in its only row.
                    let listed = alone || action.as_any().downcast_ref::<Unavailable>().is_none();
                    let kept = matches!(os_action, None | Some(OsAction::Minimize | OsAction::Zoom))
                        || action.partial_eq(&EnterFullScreen);
                    if !listed || !kept || mac_only(action.as_ref()) {
                        continue;
                    }
                    let enabled = !disabled && self.window.is_action_available(action.as_ref(), self.cx);
                    let mut row = openarc_native::MenuItem::new(name.to_string(), enabled).nested(depth);
                    row.checked = checked;
                    let command = command_of(action.as_ref());
                    row.symbol = window_menu_symbol(action.as_ref())
                        .or_else(|| command.and_then(super::settings::shortcuts::command_symbol))
                        .map(str::to_owned);
                    row.shortcut = command
                        .and_then(super::settings::shortcuts::menu_shortcut)
                        // No keyboard types the default browser's.
                        .filter(|(key, _)| key != "♡")
                        .or_else(|| bound_shortcut(action.as_ref(), self.window));
                    row.own_shortcut = true;
                    self.items.push(row);
                    self.actions.push(Some(action));
                }
            }
        }
    }
}

/// The symbol of a command whose own does not fit the window's menu, or that has none.
fn window_menu_symbol(action: &dyn Action) -> Option<&'static str> {
    use super::window::{menu_commands as commands, windows};
    let symbols: [(&dyn Action, &str); 9] = [
        (&OpenLocation, "magnifyingglass"),
        (&windows::NewWindow, "macwindow.badge.plus"),
        (&EnterFullScreen, "arrow.up.left.and.arrow.down.right"),
        (&super::onboarding::ImportFromBrowser, "square.and.arrow.down"),
        (&commands::SetAsDefaultBrowser, "globe"),
        (&super::updates::CheckForUpdates, "arrow.triangle.2.circlepath"),
        (&super::about::OpenAbout, "info.circle"),
        (&CloseWindow, "xmark"),
        (&Quit, "power"),
    ];
    symbols.into_iter().find(|(own, _)| action.partial_eq(*own)).map(|(_, symbol)| symbol)
}

fn mac_only(action: &dyn Action) -> bool {
    let actions: [&dyn Action; 5] = [
        &HideApp,
        &HideOtherApps,
        &ShowAllApps,
        &BringAllToFront,
        &super::window::menu_commands::ToggleJavaScriptFromAppleEvents,
    ];
    actions.iter().any(|own| action.partial_eq(*own))
}

/// The command of Settings ▸ Shortcuts an action does.
fn command_of(action: &dyn Action) -> Option<&'static str> {
    super::settings::shortcut_catalog::COMMANDS
        .iter()
        .map(|(command, ..)| *command)
        .find(|command| super::shortcut_overrides::action(command).is_some_and(|own| own.partial_eq(action)))
}

/// The keys bound to an action that is no command of Settings ▸ Shortcuts, as Full Screen's.
fn bound_shortcut(action: &dyn Action, window: &gpui::Window) -> Option<(String, u32)> {
    use openarc_native::modifiers;
    let binding = window.highest_precedence_binding_for_action(action)?;
    let [stroke] = binding.keystrokes() else { return None };
    let (key, held) = (stroke.key(), stroke.modifiers());
    let function = key.strip_prefix('f').and_then(|number| number.parse::<u32>().ok()).filter(|n| (1..=24).contains(n));
    let key = match function {
        Some(number) => char::from_u32(0xf703 + number)?.to_string(),
        None if key.chars().count() == 1 => key.to_owned(),
        None => return None,
    };
    let flags = [
        (held.control || held.platform, modifiers::COMMAND),
        (held.alt, modifiers::OPTION),
        (held.shift, modifiers::SHIFT),
    ];
    Some((key, flags.into_iter().filter(|(on, _)| *on).fold(0, |flags, (_, flag)| flags | flag)))
}

/// Sets the menus again for the last state, as after the shortcuts changed.
pub fn refresh(cx: &gpui::App) {
    let state = LAST.with(|last| last.borrow().clone());
    set(&state, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::zoom::{ZoomIn, ZoomOut, ZoomToActualSize};

    #[test]
    fn window_groups_the_available_library_commands_in_order() {
        for open in [false, true] {
            for (restricted, incognito) in [(false, false), (true, false), (true, true)] {
                let mut state = MenuState::default();
                state.extra.library_open = open;
                state.extra.can_view_downloads = !incognito;
                state.extra.can_view_easels = !restricted;
                state.extra.can_view_boosts = !restricted;
                let menu = window_menu(&state.extra);
                let expected: [(&str, &dyn Action, bool); 5] = [
                    (if open { "Close Library" } else { "Open Library…" }, &ViewLibrary, false),
                    ("View Downloads…", &ViewDownloads, incognito),
                    ("View Easels…", &ViewEasels, restricted),
                    ("View Media…", &ViewMedia, false),
                    ("View Boosts…", &ViewBoosts, restricted),
                ];
                let group = menu.items.split(|item| matches!(item, MenuItem::Separator)).nth(1).unwrap();
                assert_eq!(group.len(), expected.len());
                for (item, (title, command, unavailable)) in group.iter().zip(expected) {
                    let MenuItem::Action { name, action, disabled, .. } = item else { panic!("expected {title}") };
                    assert_eq!(name.as_ref(), title);
                    assert!(action.partial_eq(command), "{title}");
                    assert_eq!(*disabled, unavailable, "{title}");
                }
            }
        }
    }

    #[test]
    fn every_submenu_of_the_window_menu_has_its_symbol() {
        let menus = menus(&MenuState::default());
        let names: Vec<&str> = menus.iter().skip(1).map(|menu| menu.name.as_ref()).collect();
        assert_eq!(names, ["File", "Edit", "View", "Spaces", "Tabs", "Archive", "Extensions", "Window", "Help"]);
        assert_eq!(names.len(), SUBMENU_SYMBOLS.len());
    }

    #[test]
    fn menu_bindings_leave_the_zoom_keys_reserved_for_pages() {
        let primary = crate::ui::primary_modifier();
        let mut bindings = crate::ui::small_window::key_bindings(primary);
        bindings.extend(crate::ui::peek::key_bindings(primary));
        bindings.extend(key_bindings(primary));
        let map = gpui::Keymap::new(bindings);
        for context in ["Peek", "SmallWindow", "BrowserWindow"] {
            let stack = [gpui::KeyContext::parse(context).unwrap()];
            for (key, action) in [("=", &ZoomIn as &dyn Action), ("-", &ZoomOut), ("0", &ZoomToActualSize)] {
                let stroke = gpui::Keystroke::parse(crate::ui::keys(format!("{primary}-{key}"))).unwrap();
                let (matches, _) = map.bindings_for_input(&[stroke], &stack);
                // NativeView checks the highest-priority match before handing the key to the page.
                assert!(matches.first().is_some_and(|binding| binding.action().partial_eq(action)), "{context}: {key}");
            }
        }
    }
}
