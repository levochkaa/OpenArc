//! The app menus, item for item as the AppKit interface's main menu lists them (`BrowserMainMenu`), with its
//! shortcuts. What the shell does works; what it does not do yet shows unavailable, with the shortcut AppKit gives
//! it, so the menus read the same and fill in as the shell grows.

use gpui::{Action, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType};

use super::{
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
    let tasks = [
        (t("browser.dock_menu.new_tab"), "--new-tab"),
        ("New Window".to_owned(), "--new-window"),
        (t("browser.dock_menu.show_small_windows"), "--show-small-windows"),
        (t("browser.dock_menu.close_small_windows"), "--close-small-windows"),
    ];
    let tasks: Vec<(&str, &str)> = tasks.iter().map(|(title, argument)| (title.as_str(), *argument)).collect();
    if let Err(error) = openarc_native::jump_list::set_tasks(openarc_native::app_id(), &program, &tasks) {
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
        MenuItem::action(if extra.chat_shown { "Hide Chat" } else { "Show Chat" }, super::chat::ToggleChat)
            .disabled(!extra.supports_chats)
    } else {
        MenuItem::action("New Chat", super::chat::NewChat).disabled(!extra.supports_chats)
    })
}

fn unavailable(title: &'static str) -> MenuItem {
    MenuItem::action(title, Unavailable(title)).disabled(true)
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
        bindings.push(KeyBinding::new("cmd-alt-f", Unavailable("Find and Replace"), None));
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
        "Open Page in Chromium".to_owned()
    } else {
        format!("Open Page in {}", crate::engine::webkit::display_name())
    }
}

/// The app menus for the window's state.
pub fn menus(state: &MenuState) -> Vec<Menu> {
    use super::{text_services, window::menu_commands as commands};
    let extra = &state.extra;
    let [undo, redo] = text_services::undo_items();
    let spaces = state.spaces.iter().zip(&state.space_ids).enumerate().map(|(index, (title, id))| {
        let title = if title.is_empty() { format!("Space {}", index + 1) } else { title.clone() };
        MenuItem::action(title, SelectSpace(id.clone())).checked(state.extra.selected_space == Some(index))
    });
    vec![
        Menu::new("OpenArc").items([
            MenuItem::action("About OpenArc", super::about::OpenAbout),
            MenuItem::separator(),
            MenuItem::action("Settings…", super::settings::OpenSettings),
            MenuItem::action("Set as Default Browser", commands::SetAsDefaultBrowser)
                .checked(extra.default_browser)
                .disabled(extra.default_browser),
            MenuItem::separator(),
            MenuItem::action("Import from Another Browser…", super::onboarding::ImportFromBrowser),
            // Sparkle's, from the Mac app the shell runs in; the shell's own on Windows and Linux.
            MenuItem::action("Check for Updates…", super::updates::CheckForUpdates)
                .disabled(!super::updates::can_check()),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide OpenArc", HideApp),
            MenuItem::action("Hide Others", HideOtherApps),
            MenuItem::action("Show All", ShowAllApps),
            MenuItem::separator(),
            MenuItem::action("Quit OpenArc", Quit),
        ]),
        Menu::new("File").items(
            [
                MenuItem::action("New Tab…", NewTab),
                MenuItem::action("New Window", super::window::windows::NewWindow),
                MenuItem::action("Blank Window", super::window::windows::NewBlankWindow),
                MenuItem::action("New Incognito Window", super::window::windows::NewIncognitoWindow),
                MenuItem::action("New Small Window", super::small_window::NewSmallWindow),
                MenuItem::action("New Easel", NewEasel),
                MenuItem::action("Restore Last Closed Tab", commands::RestoreLastClosedTab)
                    .disabled(!extra.can_restore_closed),
                MenuItem::separator(),
                MenuItem::action("Open Command Bar", OpenLocation),
                MenuItem::separator(),
                MenuItem::action("New Profile", commands::NewProfile),
                MenuItem::action("New Note", NewNote),
                MenuItem::action("New Note in Split View", NewNoteInSplitView).disabled(!state.can_add_split),
                MenuItem::action("Import Notes…", commands::ImportNotes).disabled(!extra.supports_notes),
                MenuItem::action("Export Notes…", commands::ExportNotes).disabled(!extra.can_export_notes),
                MenuItem::action("Import Easel…", commands::ImportEasel),
            ]
            .into_iter()
            .chain(chat_item(false, extra))
            .chain([
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
                MenuItem::action("Close Tab", CloseTab),
                MenuItem::separator(),
                MenuItem::action("Share…", commands::ShareTab).disabled(!extra.has_tab || !crate::platform::SHARES),
                MenuItem::action("Capture…", CaptureArea).disabled(!state.can_capture_area),
                MenuItem::action("Capture Full Page", commands::CaptureFullPage).disabled(!extra.has_tab),
                MenuItem::action("Capture in Portrait Mode", super::window::CaptureInPortraitMode)
                    .disabled(!state.can_capture_area || !cfg!(target_os = "macos")),
                MenuItem::action("Save Page As", commands::SavePageAs).disabled(!extra.has_tab),
                MenuItem::action("Print", commands::PrintPage).disabled(!extra.has_tab),
                MenuItem::separator(),
                MenuItem::action("Add Bookmark", super::window::ToggleBookmark),
            ])
            // Only for a website with a web app manifest, as AppKit hides it otherwise.
            .chain(state.can_install_site.then(|| {
                MenuItem::action(super::settings::strings::t("browser.web_app.install_action"), InstallCurrentSiteAsApp)
            })),
        ),
        Menu::new("Edit").items(
            vec![
                // A page undoes its own typing; the shell's editors undo theirs.
                undo,
                redo,
                MenuItem::separator(),
                MenuItem::os_action("Cut", text_input::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", text_input::Copy, OsAction::Copy),
                MenuItem::action("Copy URL", CopyUrl),
                MenuItem::action("Copy URL as Markdown", CopyUrlAsMarkdown),
                MenuItem::action("Copy URL as Quote", commands::CopyUrlAsQuote).disabled(!extra.web_page),
                MenuItem::action("Highlight Selection", HighlightSelection).disabled(!state.can_highlight_selection),
                MenuItem::os_action("Paste", text_input::Paste, OsAction::Paste),
                text_services::paste_and_match_style(),
                MenuItem::action("Paste URL as New Tab", commands::PasteUrlAsNewTab).disabled(!extra.can_paste_url),
                text_services::delete(),
                MenuItem::os_action("Select All", text_input::SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::submenu(Menu::new("Find").items([
                    MenuItem::action("Find…", FindInPage),
                    // AppKit's has no action for a browser window either.
                    unavailable("Find and Replace"),
                    MenuItem::action("Find Next", commands::FindNext).disabled(!extra.can_step_find),
                    MenuItem::action("Find Previous", commands::FindPrevious).disabled(!extra.can_step_find),
                    MenuItem::action("Use Selection to Find", commands::UseSelectionToFind).disabled(!extra.has_tab),
                    MenuItem::action("Jump to Selection", commands::JumpToSelection).disabled(!extra.has_tab),
                ])),
            ]
            .into_iter()
            .chain(text_services::submenus())
            .chain([MenuItem::separator()]),
        ),
        Menu::new("View").items(
            [
                MenuItem::submenu(
                    Menu::new("Appearance").items([
                        MenuItem::action("Automatic", commands::UseAutomaticAppearance)
                            .checked(extra.appearance == "system"),
                        MenuItem::action("Light", commands::UseLightAppearance).checked(extra.appearance == "light"),
                        MenuItem::action("Dark", commands::UseDarkAppearance).checked(extra.appearance == "dark"),
                    ]),
                ),
                MenuItem::separator(),
                MenuItem::action(if state.sidebar_visible { "Hide Sidebar" } else { "Show Sidebar" }, ToggleSidebar),
                MenuItem::action(
                    if state.sidebar_on_right { "Move Sidebar to the Left" } else { "Move Sidebar to the Right" },
                    ToggleSidebarPosition,
                ),
            ]
            .into_iter()
            .chain(chat_item(true, extra))
            .chain([
                MenuItem::action(
                    if state.site_toolbar { "Hide Toolbar" } else { "Show Toolbar" },
                    super::window::ToggleSiteToolbar,
                ),
                MenuItem::action("Customize Toolbar…", super::window::CustomizeToolbar),
                MenuItem::action("Show Bookmarks Bar", super::window::ToggleBookmarksBar).checked(state.bookmarks_bar),
                MenuItem::action(
                    if state.pinned_collapsed { "Expand Pinned Tabs" } else { "Collapse Pinned Tabs" },
                    ToggleOpenPinnedTabs,
                ),
                MenuItem::separator(),
                MenuItem::action("Stop Loading", StopLoading),
                MenuItem::action("Refresh the Page", Reload),
                MenuItem::action("Force Refresh the Page", commands::ForceReload).disabled(!extra.has_tab),
                MenuItem::action("Clear Cookies and Refresh", commands::ClearCookiesAndRefresh)
                    .disabled(!extra.has_tab),
                MenuItem::action("Clear Cache and Refresh", commands::ClearCacheAndRefresh).disabled(!extra.has_tab),
                MenuItem::separator(),
                MenuItem::action("Add Split View", AddSplitView).disabled(!state.can_add_split),
                MenuItem::action("Close this Split Pane", CloseSplitPane).disabled(!state.in_split),
                MenuItem::action("Separate Page from Split View", SeparateFromSplit).disabled(!state.in_split),
                MenuItem::action("Separate All Tabs", SeparateSplit).disabled(!state.in_split),
                MenuItem::action(
                    if state.split_vertical {
                        "Convert to Horizontal Split View"
                    } else {
                        "Convert to Vertical Split View"
                    },
                    ToggleSplitOrientation,
                )
                .disabled(!state.in_split),
                MenuItem::action(
                    if state.split_expanded { "Show All Split Panes" } else { "Expand Current Split" },
                    ExpandCurrentSplit,
                )
                .disabled(!state.in_split),
                MenuItem::separator(),
                MenuItem::action("Zoom to Actual Size", super::zoom::ZoomToActualSize),
                MenuItem::action("Zoom In", super::zoom::ZoomIn),
                MenuItem::action("Zoom Out", super::zoom::ZoomOut),
                MenuItem::separator(),
                MenuItem::action("Show Reader", ToggleReader)
                    .checked(state.reader_shown)
                    .disabled(!state.can_use_page_tools),
                MenuItem::action("Summarize Page", SummarizePage).disabled(!state.can_use_page_tools),
                MenuItem::action("Show Video Viewer", ToggleVideoViewer).disabled(!state.can_use_page_tools),
                MenuItem::action("Dark Mode for This Site", ToggleSiteDarkMode)
                    .checked(state.site_dark_mode_on)
                    .disabled(!state.can_use_page_tools),
                MenuItem::action("Hide Distracting Items", HideDistractingItems).disabled(!state.can_edit_boost),
                MenuItem::action("Notify Me…", WatchPage).disabled(!state.can_watch_page),
                MenuItem::action("New Boost from Description…", DescribeBoost).disabled(!state.can_describe_boost),
                MenuItem::separator(),
                MenuItem::action(
                    if extra.in_picture_in_picture { "Close Picture in Picture" } else { "Open Picture in Picture" },
                    commands::TogglePictureInPicture,
                )
                .disabled(!extra.can_picture_in_picture),
                MenuItem::action(crate::ui::settings::t("browser.calendar.join_meeting"), JoinMeeting)
                    .disabled(!extra.can_join_meeting),
                MenuItem::action("Cast", commands::CastPage).disabled(!extra.has_tab),
                MenuItem::action(
                    page_engine_title(extra.page_engine_switch == Some(true)),
                    crate::ui::window::OpenPageInOtherEngine,
                )
                .disabled(extra.page_engine_switch.is_none()),
                MenuItem::action("Add Add-on to WebKit Pages", crate::ui::window::AddAddonToWebKitPages)
                    .disabled(!extra.webkit_addon_page),
                MenuItem::submenu(Menu::new("Add-ons in WebKit Pages").items(if extra.webkit_addons.is_empty() {
                    vec![unavailable("No Add-ons")]
                } else {
                    extra
                        .webkit_addons
                        .iter()
                        .map(|(id, title)| {
                            MenuItem::action(title.clone(), crate::ui::window::RemoveWebKitAddon(id.clone()))
                        })
                        .collect()
                })),
                MenuItem::action(if state.site_has_boost { "Edit Boost" } else { "New Boost" }, EditBoost)
                    .disabled(!state.can_edit_boost),
                MenuItem::separator(),
                MenuItem::submenu(
                    Menu::new("Developer").items(
                        [
                            MenuItem::action("View Source", commands::ViewSource).disabled(!extra.web_page),
                            MenuItem::action("Developer Tools", commands::ShowDeveloperTools).disabled(!extra.has_tab),
                            MenuItem::action("Inspect Elements", commands::InspectElements).disabled(!extra.has_tab),
                            MenuItem::action("JavaScript Console", commands::ShowJavaScriptConsole)
                                .disabled(!extra.has_tab),
                            MenuItem::action("Network Inspector", commands::ShowNetworkInspector)
                                .disabled(!extra.has_tab),
                            MenuItem::action(
                                "Allow JavaScript from Apple Events",
                                commands::ToggleJavaScriptFromAppleEvents,
                            )
                            .checked(extra.javascript_from_apple_events),
                            MenuItem::action(
                                if extra.developer_mode == Some(true) {
                                    "Turn off Developer Mode for this site"
                                } else {
                                    "Turn on Developer Mode for this site"
                                },
                                commands::ToggleDeveloperMode,
                            )
                            .disabled(extra.developer_mode.is_none()),
                        ]
                        .into_iter()
                        // Only while the tools open in a window of their own: the way back to docking them, whose edge menu
                        // is gone then.
                        .chain(extra.devtools_undocked.then(|| {
                            MenuItem::action("Dock Developer Tools to Right", commands::DockDeveloperToolsAgain)
                        })),
                    ),
                ),
                MenuItem::action("Open Extensions", super::window::OpenExtensions),
                MenuItem::separator(),
                MenuItem::os_action("Enter Full Screen", EnterFullScreen, OsAction::ToggleFullScreen),
            ]),
        ),
        Menu::new("Spaces").items(
            [
                MenuItem::action("New Space…", NewSpace),
                MenuItem::action("Edit Theme…", EditSpaceTheme),
                MenuItem::action("Rename Space", RenameSpace),
                MenuItem::submenu(Menu::new("Change Profile").items(if state.profiles.is_empty() {
                    vec![unavailable("Default")]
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
                MenuItem::action("Next Space", NextSpace),
                MenuItem::action("Previous Space", PreviousSpace),
                MenuItem::separator(),
            ]
            .into_iter()
            .chain(spaces)
            .chain([MenuItem::separator(), MenuItem::action("Manage Spaces…", ManageSpaces)]),
        ),
        Menu::new("Tabs").items([
            MenuItem::action("New Tab…", NewTab),
            MenuItem::action(if state.shown_pinned { "Unpin Tab" } else { "Pin Tab" }, commands::TogglePinTab)
                .disabled(!state.shown_pinned && !extra.can_toggle_pin),
            MenuItem::action("New Folder…", NewFolder),
            MenuItem::action("Duplicate Tab", DuplicateTab),
            MenuItem::action("Rename Tab", RenameTab),
            MenuItem::action("Reset Tab to Original URL", ResetTab),
            MenuItem::separator(),
            MenuItem::action("Next Tab", NextTab),
            MenuItem::action("Previous Tab", PreviousTab),
            MenuItem::action("Reveal Tab in Sidebar", RevealCurrentTab),
            MenuItem::separator(),
            MenuItem::action("Collapse All Folders", CollapseAllFolders),
            MenuItem::action("Expand All Folders", ExpandAllFolders),
            MenuItem::separator(),
            MenuItem::action("Clear Today", ClearToday),
            MenuItem::action("Reset all tabs in this Space", commands::ResetSpaceTabs).disabled(!extra.can_reset_space),
        ]),
        Menu::new("Archive").items([
            MenuItem::action("Go Back", GoBack),
            MenuItem::action("Go Forward", GoForward),
            MenuItem::action("Back to Search Results", BackToSearchResults).disabled(!state.can_go_back),
            MenuItem::separator(),
            MenuItem::action("View History", commands::ViewHistory),
            MenuItem::submenu(Menu::new("Recently Closed").items(if state.recently_closed.is_empty() {
                vec![unavailable("No Closed Tabs")]
            } else {
                state
                    .recently_closed
                    .iter()
                    .map(|(id, title)| MenuItem::action(title.clone(), ReopenClosedTab(id.clone())))
                    .collect()
            })),
            MenuItem::submenu(Menu::new("From iPhone").items(if state.mobile_tabs.is_empty() {
                vec![unavailable("No Tabs on iPhone or iPad")]
            } else {
                state
                    .mobile_tabs
                    .iter()
                    .map(|(title, url)| MenuItem::action(title.clone(), OpenMobileTab(url.clone())))
                    .collect()
            })),
            MenuItem::action("View Archive…", commands::ViewArchive).disabled(!extra.can_browse_archive),
            MenuItem::action("Clear Archive…", commands::ClearArchive).disabled(!extra.can_browse_archive),
        ]),
        Menu::new("Extensions").items(
            extra
                .extensions
                .iter()
                .map(|(id, name)| MenuItem::action(name.clone(), commands::OpenExtensionFromMenu(id.clone())))
                .chain((!extra.extensions.is_empty()).then(MenuItem::separator))
                .chain([
                    MenuItem::action("Add Extension…", commands::AddExtension),
                    MenuItem::action("Manage Extensions…", commands::ManageExtensions),
                ])
                .collect::<Vec<_>>(),
        ),
        window_menu(extra),
        Menu::new("Help").items([
            MenuItem::action("Welcome to OpenArc…", commands::ShowWelcome),
            MenuItem::action("Getting Started", commands::GettingStarted),
            MenuItem::action(super::settings::strings::t("browser.menu.whats_new"), commands::WhatsNew),
            MenuItem::action("Essential Keyboard Shortcuts", commands::KeyboardShortcuts),
            MenuItem::action("Contact the Team", commands::ContactTeam),
            MenuItem::action("Report an Issue", commands::ReportIssue),
            MenuItem::action("Restore Data", commands::RestoreData),
            MenuItem::separator(),
            MenuItem::action("Privacy Policy", commands::PrivacyPolicy),
            MenuItem::action("Terms of Use", commands::TermsOfUse),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Troubleshooting").items([
                unavailable("Record Trace…"),
                MenuItem::action("Open Task Manager", super::task_manager::OpenTaskManager),
                MenuItem::action("Reveal OpenArc Data", commands::RevealData),
                MenuItem::action("Copy OpenArc Info", commands::CopyInfo),
            ])),
        ]),
    ]
}

fn window_menu(extra: &super::window::menu_commands::MenuExtras) -> Menu {
    use super::{settings::strings::t, window::menu_commands as commands};
    let library = if extra.library_open { "browser.menu.close_library" } else { "browser.menu.open_library" };
    Menu::new("Window").items([
        MenuItem::action("Stay On Top", commands::ToggleStayOnTop).checked(extra.stay_on_top),
        // AppKit adds Minimize All and Zoom All as their Option alternates.
        MenuItem::os_action("Minimize Window", MinimizeWindow, OsAction::Minimize),
        MenuItem::os_action("Zoom", ZoomWindow, OsAction::Zoom),
        MenuItem::separator(),
        MenuItem::action(t(library), ViewLibrary),
        MenuItem::action(t("browser.menu.view_downloads_ellipsis"), ViewDownloads).disabled(!extra.can_view_downloads),
        MenuItem::action(t("browser.menu.view_easels"), ViewEasels).disabled(!extra.can_view_easels),
        MenuItem::action(t("browser.menu.view_media"), ViewMedia),
        MenuItem::action(t("browser.menu.view_boosts_ellipsis"), ViewBoosts).disabled(!extra.can_view_boosts),
        MenuItem::separator(),
        MenuItem::os_action("Bring All to Front", BringAllToFront, OsAction::BringAllToFront),
    ])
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
