//! The app menus, item for item as the AppKit interface's main menu lists them (`BrowserMainMenu`), with its
//! shortcuts. What the shell does works; what it does not do yet shows unavailable, with the shortcut AppKit gives
//! it, so the menus read the same and fill in as the shell grows.

use gpui::{Action, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType};

/// The Spaces Control-1 to Control-4 go to, the sidebar's first (`BrowserSpaceShortcuts.maximumIndexedSpaces`).
pub(crate) const INDEXED_SPACES: usize = 4;

use super::{
    text_input,
    window::{
        AddSplitView, BackToSearchResults, BringAllToFront, CaptureArea, ChangeSpaceProfile, ClearToday,
        CloseSplitPane, CloseTab, CloseWindow, CollapseAllFolders, CopyUrl, CopyUrlAsMarkdown, DescribeBoost,
        DuplicateTab, EditBoost, EditSpaceTheme, EnterFullScreen, ExpandAllFolders, ExpandCurrentSplit, FindInPage,
        GoBack, GoForward, HideApp, HideDistractingItems, HideOtherApps, HighlightSelection, InstallCurrentSiteAsApp,
        ManageSpaces, MinimizeWindow, NewEasel, NewFolder, NewNote, NewNoteInSplitView, NewSpace, NewTab, NextSpace,
        NextTab, OpenLocation, PreviousSpace, PreviousTab, Quit, Reload, RenameSpace, RenameTab, ReopenClosedTab,
        ResetTab, RevealCurrentTab, SelectSpace, SeparateFromSplit, SeparateSplit, ShowAllApps, StopLoading,
        SummarizePage, ToggleOpenPinnedTabs, ToggleReader, ToggleSidebar, ToggleSiteDarkMode, ToggleSplitOrientation,
        ToggleVideoViewer, UnpinTab, ViewBoosts, ViewDownloads, ViewEasels, ViewLibrary, ViewMedia, WatchPage,
        ZoomWindow,
    },
};

gpui::actions!(
    openarc,
    [
        /// View ▸ Move Sidebar to the Right or Left: the sidebar changes sides in every window.
        ToggleSidebarPosition
    ]
);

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
}

/// Archive ▸ From iPhone ▸ a tab: its page opens here as a new tab of the front window, the phone keeping its own.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct OpenMobileTab(pub String);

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
        KeyBinding::new(key(format!("{p}-shift-c")), CopyUrl, None),
        KeyBinding::new(key(format!("ctrl-{p}-h")), HighlightSelection, None),
        KeyBinding::new(key(format!("{p}-alt-s")), BackToSearchResults, None),
        KeyBinding::new(key(format!("{p}-alt-shift-c")), CopyUrlAsMarkdown, None),
        KeyBinding::new(key(format!("{p}-.")), StopLoading, None),
        KeyBinding::new(key(format!("{p}-alt-down")), NextTab, None),
        KeyBinding::new(key(format!("{p}-alt-up")), PreviousTab, None),
        KeyBinding::new(key(format!("{p}-shift-]")), NextTab, None),
        KeyBinding::new(key(format!("{p}-shift-[")), PreviousTab, None),
        KeyBinding::new(key(format!("{p}-shift-k")), ClearToday, None),
        KeyBinding::new(key(format!("{p}-d")), UnpinTab, None),
        KeyBinding::new(key(format!("{p}-shift-j")), ViewDownloads, None),
        KeyBinding::new(key(format!("{p}-shift-l")), ViewLibrary, None),
        KeyBinding::new("ctrl-shift-=", AddSplitView, None),
        KeyBinding::new("ctrl-shift--", CloseSplitPane, None),
        KeyBinding::new("ctrl-shift-e", NewEasel, None),
        KeyBinding::new(key(format!("{p}-shift-d")), super::window::ToggleSiteToolbar, None),
        KeyBinding::new(key(format!("{p}-shift-b")), super::window::ToggleBookmarksBar, None),
    ];
    bindings.extend(super::zoom::key_bindings(primary));
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("cmd-h", HideApp, None),
            KeyBinding::new("cmd-alt-h", HideOtherApps, None),
            KeyBinding::new("cmd-m", MinimizeWindow, None),
            KeyBinding::new("ctrl-cmd-f", EnterFullScreen, None),
            KeyBinding::new("ctrl-cmd-r", ToggleReader, None),
            KeyBinding::new("cmd-shift-2", CaptureArea, None),
            KeyBinding::new("ctrl-shift-n", NewNote, None),
            KeyBinding::new("ctrl-alt-n", NewNoteInSplitView, None),
        ]);
    }
    for index in 0..INDEXED_SPACES {
        bindings.push(KeyBinding::new(key(format!("ctrl-{}", index + 1)), SelectSpace(index), None));
    }
    let unavailable_keys: &[(&str, &'static str)] = &[
        ("cmd-z", "Undo"),
        ("cmd-shift-z", "Redo"),
        ("cmd-shift-v", "Paste and Match Style"),
        ("cmd-:", "Show Spelling and Grammar"),
        ("cmd-;", "Check Document Now"),
        ("cmd-b", "Bold"),
        ("cmd-i", "Italic"),
        ("cmd-u", "Underline"),
        ("cmd-shift-t", "Restore Last Closed Tab"),
        ("cmd-shift-s", "Save Page As"),
        ("cmd-p", "Print"),
        ("ctrl-cmd-shift-c", "Copy URL as Quote"),
        ("cmd-alt-f", "Find and Replace"),
        ("cmd-g", "Find Next"),
        ("cmd-shift-g", "Find Previous"),
        ("cmd-j", "Jump to Selection"),
        ("cmd-shift-r", "Force Refresh the Page"),
        ("cmd-0", "Zoom to Actual Size"),
        ("cmd-=", "Zoom In"),
        ("cmd--", "Zoom Out"),
        ("cmd-alt-u", "View Source"),
        ("cmd-alt-i", "Developer Tools"),
        ("cmd-alt-c", "Inspect Elements"),
        ("cmd-alt-j", "JavaScript Console"),
        ("ctrl-d", "Turn on Developer Mode for this site"),
        ("cmd-y", "View History"),
        ("cmd-♡", "Set as Default Browser"),
    ];
    // Only the Mac shows these items; elsewhere their keys stay the page's.
    if cfg!(target_os = "macos") {
        bindings.push(KeyBinding::new("ctrl-cmd-n", super::window::windows::NewBlankWindow, None));
        bindings.extend(unavailable_keys.iter().map(|(keys, title)| KeyBinding::new(keys, Unavailable(title), None)));
    }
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

/// The app menus for the window's state.
pub fn menus(state: &MenuState) -> Vec<Menu> {
    let spaces = state.spaces.iter().enumerate().map(|(index, title)| {
        let title = if title.is_empty() { format!("Space {}", index + 1) } else { title.clone() };
        MenuItem::action(title, SelectSpace(index))
    });
    vec![
        Menu::new("OpenArc").items([
            MenuItem::action("About OpenArc", super::about::OpenAbout),
            MenuItem::separator(),
            MenuItem::action("Settings…", super::settings::OpenSettings),
            unavailable("Set as Default Browser"),
            MenuItem::separator(),
            MenuItem::action("Import from Another Browser…", super::onboarding::ImportFromBrowser),
            unavailable("Check for Updates…"),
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
                unavailable("Restore Last Closed Tab"),
                MenuItem::separator(),
                MenuItem::action("Open Command Bar", OpenLocation),
                MenuItem::separator(),
                unavailable("New Profile"),
                MenuItem::action("New Note", NewNote),
                MenuItem::action("New Note in Split View", NewNoteInSplitView).disabled(!state.can_add_split),
                unavailable("Import Notes…"),
                unavailable("Export Notes…"),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
                MenuItem::action("Close Tab", CloseTab),
                MenuItem::separator(),
                unavailable("Share…"),
                MenuItem::action("Capture…", CaptureArea).disabled(!state.can_capture_area),
                unavailable("Capture Full Page"),
                unavailable("Capture in Portrait Mode"),
                unavailable("Save Page As"),
                unavailable("Print"),
                MenuItem::separator(),
                unavailable("Add Bookmark"),
            ]
            .into_iter()
            // Only for a website with a web app manifest, as AppKit hides it otherwise.
            .chain(state.can_install_site.then(|| {
                MenuItem::action(super::settings::strings::t("browser.web_app.install_action"), InstallCurrentSiteAsApp)
            })),
        ),
        Menu::new("Edit").items([
            // A page undoes its own typing: its view takes ⌘Z before the menu.
            unavailable("Undo"),
            unavailable("Redo"),
            MenuItem::separator(),
            MenuItem::os_action("Cut", text_input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", text_input::Copy, OsAction::Copy),
            MenuItem::action("Copy URL", CopyUrl),
            MenuItem::action("Copy URL as Markdown", CopyUrlAsMarkdown),
            unavailable("Copy URL as Quote"),
            MenuItem::action("Highlight Selection", HighlightSelection).disabled(!state.can_highlight_selection),
            MenuItem::os_action("Paste", text_input::Paste, OsAction::Paste),
            unavailable("Paste and Match Style"),
            unavailable("Delete"),
            MenuItem::os_action("Select All", text_input::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Find").items([
                MenuItem::action("Find…", FindInPage),
                unavailable("Find and Replace"),
                unavailable("Find Next"),
                unavailable("Find Previous"),
                unavailable("Use Selection to Find"),
                unavailable("Jump to Selection"),
            ])),
            MenuItem::submenu(Menu::new("Spelling and Grammar").items([
                unavailable("Show Spelling and Grammar"),
                unavailable("Check Document Now"),
                unavailable("Check Spelling While Typing"),
                unavailable("Check Grammar With Spelling"),
                unavailable("Correct Spelling Automatically"),
            ])),
            MenuItem::submenu(Menu::new("Substitutions").items([
                unavailable("Show Substitutions"),
                unavailable("Smart Copy/Paste"),
                unavailable("Smart Quotes"),
                unavailable("Smart Dashes"),
                unavailable("Smart Links"),
                unavailable("Data Detectors"),
                unavailable("Text Replacement"),
            ])),
            MenuItem::submenu(Menu::new("Transformations").items([
                unavailable("Make Upper Case"),
                unavailable("Make Lower Case"),
                unavailable("Capitalize"),
            ])),
            MenuItem::submenu(Menu::new("Speech").items([unavailable("Start Speaking"), unavailable("Stop Speaking")])),
            MenuItem::submenu(Menu::new("Format").items([MenuItem::submenu(Menu::new("Font").items([
                unavailable("Bold"),
                unavailable("Italic"),
                unavailable("Underline"),
            ]))])),
            MenuItem::separator(),
        ]),
        Menu::new("View").items([
            MenuItem::submenu(Menu::new("Appearance").items([
                unavailable("Automatic"),
                unavailable("Light"),
                unavailable("Dark"),
            ])),
            MenuItem::separator(),
            MenuItem::action(if state.sidebar_visible { "Hide Sidebar" } else { "Show Sidebar" }, ToggleSidebar),
            MenuItem::action(
                if state.sidebar_on_right { "Move Sidebar to the Left" } else { "Move Sidebar to the Right" },
                ToggleSidebarPosition,
            ),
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
            unavailable("Force Refresh the Page"),
            unavailable("Clear Cookies and Refresh"),
            unavailable("Clear Cache and Refresh"),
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
            unavailable("Open Picture in Picture"),
            unavailable("Cast"),
            unavailable("Open Page in WebKit"),
            unavailable("Add Add-on to WebKit Pages"),
            MenuItem::submenu(Menu::new("Add-ons in WebKit Pages").items([unavailable("No Add-ons")])),
            MenuItem::action(if state.site_has_boost { "Edit Boost" } else { "New Boost" }, EditBoost)
                .disabled(!state.can_edit_boost),
            MenuItem::action("View Boosts", ViewBoosts),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Developer").items([
                unavailable("View Source"),
                unavailable("Developer Tools"),
                unavailable("Inspect Elements"),
                unavailable("JavaScript Console"),
                unavailable("Network Inspector"),
                unavailable("Allow JavaScript from Apple Events"),
                unavailable("Turn on Developer Mode for this site"),
            ])),
            MenuItem::action("Open Extensions", super::window::OpenExtensions),
            MenuItem::separator(),
            MenuItem::os_action("Enter Full Screen", EnterFullScreen, OsAction::ToggleFullScreen),
        ]),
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
            if state.shown_pinned {
                MenuItem::action("Unpin Tab", UnpinTab)
            } else {
                MenuItem::action("Pin Tab", Unavailable("Pin Tab")).disabled(true)
            },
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
            unavailable("Reset all tabs in this Space"),
        ]),
        Menu::new("Archive").items([
            MenuItem::action("Go Back", GoBack),
            MenuItem::action("Go Forward", GoForward),
            MenuItem::action("Back to Search Results", BackToSearchResults).disabled(!state.can_go_back),
            MenuItem::separator(),
            unavailable("View History"),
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
            unavailable("View Archive…"),
            unavailable("Clear Archive…"),
        ]),
        Menu::new("Extensions").items([unavailable("Add Extension…"), unavailable("Manage Extensions…")]),
        Menu::new("Window").items([
            unavailable("Stay On Top"),
            // AppKit adds Minimize All and Zoom All as their Option alternates.
            MenuItem::os_action("Minimize Window", MinimizeWindow, OsAction::Minimize),
            MenuItem::os_action("Zoom", ZoomWindow, OsAction::Zoom),
            MenuItem::separator(),
            MenuItem::action("View Easels…", ViewEasels),
            MenuItem::separator(),
            MenuItem::action("Open Library…", ViewLibrary),
            MenuItem::action("View Downloads…", ViewDownloads),
            MenuItem::action("View Media…", ViewMedia),
            MenuItem::separator(),
            MenuItem::os_action("Bring All to Front", BringAllToFront, OsAction::BringAllToFront),
        ]),
        Menu::new("Help").items([
            unavailable("Welcome to OpenArc…"),
            unavailable("Getting Started"),
            unavailable("Essential Keyboard Shortcuts"),
            unavailable("Contact the Team"),
            unavailable("Report an Issue"),
            unavailable("Restore Data"),
            MenuItem::separator(),
            unavailable("Privacy Policy"),
            unavailable("Terms of Use"),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Troubleshooting").items([
                unavailable("Record Trace…"),
                MenuItem::action("Open Task Manager", super::task_manager::OpenTaskManager),
                unavailable("Reveal OpenArc Data"),
                unavailable("Copy OpenArc Info"),
            ])),
        ]),
    ]
}

/// Sets the menus again for the last state, as after the shortcuts changed.
pub fn refresh(cx: &gpui::App) {
    let state = LAST.with(|last| last.borrow().clone());
    set(&state, cx);
}
