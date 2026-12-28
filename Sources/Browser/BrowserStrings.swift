// BrowserStrings.swift

import Foundation

// MARK: - BrowserStrings

enum BrowserStrings {
    static var webKitDialogOK: String { BrowserAppLanguage.localized(
        "browser.webkit.dialog.ok",
        comment: "Accept a page's alert.",
    ) }

    static var archiveViewAction: String { BrowserAppLanguage.localized(
        "browser.archive.view",
        comment: "Command Bar action to open the profile Archive.",
    ) }
    static var archiveClear: String { BrowserAppLanguage.localized(
        "browser.archive.clear",
        comment: "Clear local archive entries.",
    ) }

    static var sessionRecoveryRetryMessage: String { BrowserAppLanguage.localized(
        "browser.session.recovery.retry_message",
        comment: "Temporary persistence failure.",
    ) }
    static var applicationName: String { BrowserAppLanguage.localized(
        "browser.app.name",
        comment: "The localized application name.",
    ) }

    static var sidebarNewTab: String { BrowserAppLanguage.localized(
        "browser.sidebar.new_tab",
        comment: "Sidebar button title for creating a new tab.",
    ) }

    static var spaceNewAction: String { BrowserAppLanguage.localized(
        "browser.space.new_action",
        comment: "Tooltip title for creating a new space.",
    ) }

    static var pinnedTabFolderNewAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.new_action",
        comment: "Context menu title for creating a pinned tab folder from a pinned tab or selected pinned tabs.",
    ) }

    static var sidebarHide: String { BrowserAppLanguage.localized(
        "browser.sidebar.hide",
        comment: "Tooltip for hiding the sidebar.",
    ) }

    static var navigationBack: String { BrowserAppLanguage.localized(
        "browser.navigation.back",
        comment: "Title for back navigation actions.",
    ) }

    static var navigationForward: String { BrowserAppLanguage.localized(
        "browser.navigation.forward",
        comment: "Title for forward navigation actions.",
    ) }

    static var navigationRefresh: String { BrowserAppLanguage.localized(
        "browser.navigation.refresh",
        comment: "Title for refresh actions.",
    ) }

    static var menuExit: String { BrowserAppLanguage.localized(
        "browser.menu.exit",
        comment: "Shortcut list title for leaving the browser's top layer, Escape by default.",
    ) }

    static var navigationStopLoading: String { BrowserAppLanguage.localized(
        "browser.navigation.stop_loading",
        comment: "Title for stop loading actions.",
    ) }

    static var commandBarClose: String { BrowserAppLanguage.localized(
        "browser.command_bar.close",
        comment: "Button beside the small window bar's field that closes the bar.",
    ) }
    static var commandBarPlaceholder: String { BrowserAppLanguage.localized(
        "browser.command_bar.placeholder",
        comment: "Placeholder shown in the command bar search field.",
    ) }

    static var sitePermissionCamera: String { BrowserAppLanguage.localized(
        "browser.site_permission.camera",
        comment: "Site permission prompt line: the page wants the camera.",
    ) }

    static var sitePermissionMicrophone: String { BrowserAppLanguage.localized(
        "browser.site_permission.microphone",
        comment: "Site permission prompt line: the page wants the microphone.",
    ) }

    static var sitePermissionLocation: String { BrowserAppLanguage.localized(
        "browser.site_permission.location",
        comment: "Site permission prompt line: the page wants the location.",
    ) }

    static var sitePermissionNotifications: String { BrowserAppLanguage.localized(
        "browser.site_permission.notifications",
        comment: "Site permission prompt line: the page wants to show notifications.",
    ) }

    static var sitePermissionClipboard: String { BrowserAppLanguage.localized(
        "browser.site_permission.clipboard",
        comment: "Site permission prompt line: the page wants to read the clipboard.",
    ) }

    static var sitePermissionMIDI: String { BrowserAppLanguage.localized(
        "browser.site_permission.midi",
        comment: "Site permission prompt line: the page wants full MIDI access.",
    ) }

    static var sitePermissionWindowManagement: String { BrowserAppLanguage.localized(
        "browser.site_permission.window_management",
        comment: "Site permission prompt line: the page wants to place windows.",
    ) }

    static var sitePermissionLocalFonts: String { BrowserAppLanguage.localized(
        "browser.site_permission.local_fonts",
        comment: "Site permission prompt line: the page wants the installed fonts.",
    ) }

    static var sitePermissionIdleDetection: String { BrowserAppLanguage.localized(
        "browser.site_permission.idle_detection",
        comment: "Site permission prompt line: the page wants idle detection.",
    ) }

    static var sitePermissionStorageAccess: String { BrowserAppLanguage.localized(
        "browser.site_permission.storage_access",
        comment: "Site permission prompt line: embedded content wants its cookies.",
    ) }

    static var sitePermissionMultipleDownloads: String { BrowserAppLanguage.localized(
        "browser.site_permission.multiple_downloads",
        comment: "Site permission prompt line: the page wants to download more than one file.",
    ) }

    static var sitePermissionOther: String { BrowserAppLanguage.localized(
        "browser.site_permission.other",
        comment: "Site permission prompt line for a request without its own name.",
    ) }

    static var newDocumentGoogleDoc: String { BrowserAppLanguage.localized(
        "browser.new_document.google_doc",
        comment: "Command bar entry that opens a new Google Doc.",
    ) }

    static var newDocumentGoogleSheet: String { BrowserAppLanguage.localized(
        "browser.new_document.google_sheet",
        comment: "Command bar entry that opens a new Google Sheet.",
    ) }

    static var newDocumentGoogleSlides: String { BrowserAppLanguage.localized(
        "browser.new_document.google_slides",
        comment: "Command bar entry that opens new Google Slides.",
    ) }

    static var newDocumentWord: String { BrowserAppLanguage.localized(
        "browser.new_document.word",
        comment: "Command bar entry that opens a new Word document.",
    ) }

    static var newDocumentNotion: String { BrowserAppLanguage.localized(
        "browser.new_document.notion",
        comment: "Command bar entry that opens a new Notion page.",
    ) }

    static var newDocumentFigma: String { BrowserAppLanguage.localized(
        "browser.new_document.figma",
        comment: "Command bar entry that opens a new Figma file.",
    ) }

    static var newDocumentFigJam: String { BrowserAppLanguage.localized(
        "browser.new_document.figjam",
        comment: "Command bar entry that opens a new FigJam board.",
    ) }

    static var newDocumentMeeting: String { BrowserAppLanguage.localized(
        "browser.new_document.meeting",
        comment: "Command bar entry that starts a new Google Meet.",
    ) }

    static var newDocumentsAppGoogleDocs: String { BrowserAppLanguage.localized(
        "browser.new_documents_app.google_docs",
        comment: "Settings option: new documents open in Google Docs.",
    ) }

    static var newDocumentsAppWord: String { BrowserAppLanguage.localized(
        "browser.new_documents_app.word",
        comment: "Settings option: new documents open in Word.",
    ) }

    static var newDocumentsAppNotion: String { BrowserAppLanguage.localized(
        "browser.new_documents_app.notion",
        comment: "Settings option: new documents open in Notion.",
    ) }

    static var settingsSmallWindowLifetimeOneHour: String { BrowserAppLanguage.localized(
        "browser.settings.small_window.lifetime.one_hour",
        comment: "Option: unused small windows close after one hour.",
    ) }

    static var settingsSmallWindowLifetimeTwelveHours: String { BrowserAppLanguage.localized(
        "browser.settings.small_window.lifetime.twelve_hours",
        comment: "Option: unused small windows close after twelve hours.",
    ) }

    static var settingsSmallWindowLifetimeOneDay: String { BrowserAppLanguage.localized(
        "browser.settings.small_window.lifetime.one_day",
        comment: "Option: unused small windows close after a day.",
    ) }

    static var settingsSmallWindowLifetimeNever: String { BrowserAppLanguage.localized(
        "browser.settings.small_window.lifetime.never",
        comment: "Option: unused small windows stay open.",
    ) }

    static var bookmarksAddCurrentPage: String { BrowserAppLanguage.localized(
        "browser.bookmarks.add_current_page",
        comment: "Tooltip for adding the selected page to bookmarks.",
    ) }

    static var bookmarksCancel: String { BrowserAppLanguage.localized(
        "browser.bookmarks.cancel",
        comment: "Button that closes the bookmark editor without saving.",
    ) }

    static var findBarPlaceholder: String { BrowserAppLanguage.localized(
        "browser.find_bar.placeholder",
        comment: "Placeholder shown in the page find field.",
    ) }

    static var findBarNotFound: String { BrowserAppLanguage.localized(
        "browser.find_bar.not_found",
        comment: "Shown in capitals in the find bar when the page has no match.",
    ) }

    static var menuSettings: String { BrowserAppLanguage.localized(
        "browser.menu.settings",
        comment: "Settings menu item title.",
    ) }

    static var menuSetAsDefaultBrowser: String { BrowserAppLanguage.localized(
        "browser.menu.set_as_default_browser",
        comment: "Set as Default Browser menu item title.",
    ) }

    static var menuUndo: String { BrowserAppLanguage.localized(
        "browser.menu.undo",
        comment: "Undo menu item title.",
    ) }

    static var menuRedo: String { BrowserAppLanguage.localized(
        "browser.menu.redo",
        comment: "Redo menu item title.",
    ) }

    static var menuCut: String { BrowserAppLanguage.localized(
        "browser.menu.cut",
        comment: "Cut menu item title.",
    ) }

    static var menuCopy: String { BrowserAppLanguage.localized(
        "browser.menu.copy",
        comment: "Copy menu item title.",
    ) }

    static var menuPaste: String { BrowserAppLanguage.localized(
        "browser.menu.paste",
        comment: "Paste menu item title.",
    ) }

    static var menuPasteAndMatchStyle: String { BrowserAppLanguage.localized(
        "browser.menu.paste_and_match_style",
        comment: "Paste and Match Style menu item title.",
    ) }

    static var menuSelectAll: String { BrowserAppLanguage.localized(
        "browser.menu.select_all",
        comment: "Select All menu item title.",
    ) }

    static var menuFind: String { BrowserAppLanguage.localized(
        "browser.menu.find",
        comment: "Find menu item title.",
    ) }

    static var menuFindAndReplace: String { BrowserAppLanguage.localized(
        "browser.menu.find_and_replace",
        comment: "Find and Replace menu item title.",
    ) }

    static var menuFindNext: String { BrowserAppLanguage.localized(
        "browser.menu.find_next",
        comment: "Find Next menu item title.",
    ) }

    static var menuFindPrevious: String { BrowserAppLanguage.localized(
        "browser.menu.find_previous",
        comment: "Find Previous menu item title.",
    ) }

    static var menuJumpToSelection: String { BrowserAppLanguage.localized(
        "browser.menu.jump_to_selection",
        comment: "Jump to Selection menu item title.",
    ) }

    static var menuNewTab: String { BrowserAppLanguage.localized(
        "browser.menu.new_tab",
        comment: "New Tab menu item title.",
    ) }

    static var menuNewWindow: String { BrowserAppLanguage.localized(
        "browser.menu.new_window",
        comment: "Menu command that opens another window with the same Spaces.",
    ) }

    static var menuNewIncognitoWindow: String { BrowserAppLanguage.localized(
        "browser.menu.new_incognito_window",
        comment: "New Incognito Window menu item title.",
    ) }

    static var menuNewLittleWindow: String { BrowserAppLanguage.localized(
        "browser.menu.new_little_window",
        comment: "File menu item and command that opens a small window of its own.",
    ) }

    static var menuHistory: String { BrowserAppLanguage.localized(
        "browser.menu.history",
        comment: "History menu item title.",
    ) }

    static var menuSavePageAs: String { BrowserAppLanguage.localized(
        "browser.menu.save_page_as",
        comment: "Save Page As menu item title.",
    ) }

    static var menuPrint: String { BrowserAppLanguage.localized(
        "browser.menu.print",
        comment: "Print menu item title.",
    ) }

    static var menuForceRefresh: String { BrowserAppLanguage.localized(
        "browser.menu.force_refresh",
        comment: "Force Refresh menu item title.",
    ) }

    static var menuClearCacheAndRefresh: String { BrowserAppLanguage.localized(
        "browser.menu.clear_cache_and_refresh",
        comment: "Clear Cache and Refresh menu item title.",
    ) }

    static var menuClearCookiesAndRefresh: String { BrowserAppLanguage.localized(
        "browser.menu.clear_cookies_and_refresh",
        comment: "Clear Cookies and Refresh menu item title.",
    ) }

    static var menuAddSplitView: String { BrowserAppLanguage.localized(
        "browser.menu.add_split_view",
        comment: "Add Split View menu item title.",
    ) }

    static var menuCloseSplitPane: String { BrowserAppLanguage.localized(
        "browser.menu.close_split_pane",
        comment: "Close this Split Pane menu item title.",
    ) }

    static var menuSeparatePageFromSplitView: String { BrowserAppLanguage.localized(
        "browser.menu.separate_page_from_split_view",
        comment: "Separate Page from Split View menu item title.",
    ) }

    static var menuToggleSplitOrientation: String { BrowserAppLanguage.localized(
        "browser.menu.toggle_split_orientation",
        comment: "Settings and command title for switching a split between side by side and stacked panes.",
    ) }

    static var menuFocusNextSplitPane: String { BrowserAppLanguage.localized(
        "browser.menu.focus_next_split_pane",
        comment: "Command title that focuses the next Split View pane.",
    ) }

    static var menuFocusPreviousSplitPane: String { BrowserAppLanguage.localized(
        "browser.menu.focus_previous_split_pane",
        comment: "Command title that focuses the previous Split View pane.",
    ) }

    static var splitAddLeft: String { BrowserAppLanguage.localized(
        "browser.split.add_left",
        comment: "Split View Menu action that adds a pane left of the focused pane.",
    ) }

    static var splitAddRight: String { BrowserAppLanguage.localized(
        "browser.split.add_right",
        comment: "Split View Menu action that adds a pane right of the focused pane.",
    ) }

    static var splitAddTop: String { BrowserAppLanguage.localized(
        "browser.split.add_top",
        comment: "Split View Menu action that adds a pane above the focused pane of a stacked split.",
    ) }

    static var splitAddBottom: String { BrowserAppLanguage.localized(
        "browser.split.add_bottom",
        comment: "Split View Menu action that adds a pane below the focused pane of a stacked split.",
    ) }

    static var menuExpandCurrentSplit: String { BrowserAppLanguage.localized(
        "browser.menu.expand_current_split",
        comment: "View menu and command title that shows only the focused Split View pane.",
    ) }

    static var settingsSidebarPositionLeft: String { BrowserAppLanguage.localized(
        "browser.settings.sidebar_position.left",
        comment: "Sidebar position option: the left window edge.",
    ) }

    static var settingsSidebarPositionRight: String { BrowserAppLanguage.localized(
        "browser.settings.sidebar_position.right",
        comment: "Sidebar position option: the right window edge.",
    ) }

    static var menuShowOnlySidebarIcons: String { BrowserAppLanguage.localized(
        "browser.menu.show_only_sidebar_icons",
        comment: "View menu and command title that narrows the sidebar to icons without titles.",
    ) }

    static var menuMoveSidebarRight: String { BrowserAppLanguage.localized(
        "browser.menu.move_sidebar_right",
        comment: "View menu and command title that moves the sidebar to the right window edge.",
    ) }

    static var agentConsentDetail: String { BrowserAppLanguage.localized(
        "browser.agent.consent_detail",
        comment: "Explains what an agent can do once allowed to control the browser.",
    ) }

    static var agentConsentAllow: String { BrowserAppLanguage.localized(
        "browser.agent.consent_allow",
        comment: "Button letting an agent control the browser from now on.",
    ) }

    static var agentConsentAllowOnce: String { BrowserAppLanguage.localized(
        "browser.agent.consent_allow_once",
        comment: "Button letting an agent control the browser while this run of it lasts.",
    ) }

    static var agentConsentDeny: String { BrowserAppLanguage.localized(
        "browser.agent.consent_deny",
        comment: "Button refusing an agent control of the browser.",
    ) }

    static var agentCallerUnknown: String { BrowserAppLanguage.localized(
        "browser.agent.caller_unknown",
        comment: "Names a program driving the browser when neither the agent nor its app is known.",
    ) }

    static var onboardingWelcomeTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.welcome_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingGetStarted: String { BrowserAppLanguage.localized(
        "browser.onboarding.get_started",
        comment: "First-run welcome window.",
    ) }

    static var onboardingContinue: String { BrowserAppLanguage.localized(
        "browser.onboarding.continue",
        comment: "First-run welcome window.",
    ) }

    static var onboardingSkip: String { BrowserAppLanguage.localized(
        "browser.onboarding.skip",
        comment: "First-run welcome window.",
    ) }

    static var onboardingNotNow: String { BrowserAppLanguage.localized(
        "browser.onboarding.not_now",
        comment: "First-run welcome window.",
    ) }

    static var onboardingDefaultTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.default_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingDefaultSubtitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.default_subtitle",
        comment: "First-run welcome window.",
    ) }

    static var onboardingSetDefault: String { BrowserAppLanguage.localized(
        "browser.onboarding.set_default",
        comment: "First-run welcome window.",
    ) }

    static var onboardingDoneTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.done_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingStart: String { BrowserAppLanguage.localized(
        "browser.onboarding.start",
        comment: "First-run welcome window.",
    ) }

    static var screenShareTitle: String { BrowserAppLanguage.localized(
        "browser.screen_share.title",
        comment: "Window that chooses what a website can capture.",
    ) }

    static var screenShareScreens: String { BrowserAppLanguage.localized(
        "browser.screen_share.screens",
        comment: "Window that chooses what a website can capture.",
    ) }

    static var screenShareAction: String { BrowserAppLanguage.localized(
        "browser.screen_share.share",
        comment: "Window that chooses what a website can capture.",
    ) }

    static var screenShareCancel: String { BrowserAppLanguage.localized(
        "browser.screen_share.cancel",
        comment: "Window that chooses what a website can capture.",
    ) }

    static var screenShareNeedsPermission: String { BrowserAppLanguage.localized(
        "browser.screen_share.needs_permission",
        comment: "Window that chooses what a website can capture.",
    ) }

    static var screenShareOpenSettings: String { BrowserAppLanguage.localized(
        "browser.screen_share.open_settings",
        comment: "Window that chooses what a website can capture.",
    ) }

    static var menuCustomizeToolbar: String { BrowserAppLanguage.localized(
        "browser.menu.customize_toolbar",
        comment: "View menu command that starts customizing the top toolbar.",
    ) }

    static var menuShowToolbar: String { BrowserAppLanguage.localized(
        "browser.menu.show_toolbar",
        comment: "View menu and command title that shows the page URL as a toolbar above the page.",
    ) }

    static var menuDeveloperTools: String { BrowserAppLanguage.localized(
        "browser.menu.developer_tools",
        comment: "View menu and command title that opens the page's developer tools.",
    ) }

    static var menuViewSource: String { BrowserAppLanguage.localized(
        "browser.menu.view_source",
        comment: "View menu and command title that opens the page's HTML source in a new tab.",
    ) }

    static var menuRestoreLastClosedTab: String { BrowserAppLanguage.localized(
        "browser.menu.restore_last_closed_tab",
        comment: "File menu and command title that reopens the most recently closed tab.",
    ) }

    static var menuOpenLocation: String { BrowserAppLanguage.localized(
        "browser.menu.open_location",
        comment: "File menu and command title that edits the current page's URL in the command bar.",
    ) }

    static var menuPinTab: String { BrowserAppLanguage.localized(
        "browser.menu.pin_tab",
        comment: "Tabs menu and command title that moves the selected tab into the pinned tabs.",
    ) }

    static var menuPasteURLAsNewTab: String { BrowserAppLanguage.localized(
        "browser.menu.paste_url_as_new_tab",
        comment: "Edit menu and command title that opens the clipboard's address, or a search for its text, in a new tab.",
    ) }
    static var menuDuplicateTab: String { BrowserAppLanguage.localized(
        "browser.menu.duplicate_tab",
        comment: "Tabs menu and command title that opens a copy of the selected tab.",
    ) }

    static var menuRenameTab: String { BrowserAppLanguage.localized(
        "browser.menu.rename_tab",
        comment: "Tabs menu and command title that starts renaming the selected tab in the sidebar.",
    ) }

    static var menuResetTabToPinnedURL: String { BrowserAppLanguage.localized(
        "browser.menu.reset_tab_to_pinned_url",
        comment: "Tabs menu and command title that returns a pinned tab to its pinned URL.",
    ) }

    static var spaceEditThemeAction: String { BrowserAppLanguage.localized(
        "browser.space.edit_theme_action",
        comment: "Space menu action that opens the theme editor.",
    ) }

    /// Spoken color names for the theme editor's swatches.
    static var colorRed: String { BrowserAppLanguage.localized(
        "browser.color.red",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorOrange: String { BrowserAppLanguage.localized(
        "browser.color.orange",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorYellow: String { BrowserAppLanguage.localized(
        "browser.color.yellow",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorGreen: String { BrowserAppLanguage.localized(
        "browser.color.green",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorTeal: String { BrowserAppLanguage.localized(
        "browser.color.teal",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorBlue: String { BrowserAppLanguage.localized(
        "browser.color.blue",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorPurple: String { BrowserAppLanguage.localized(
        "browser.color.purple",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorPink: String { BrowserAppLanguage.localized(
        "browser.color.pink",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorGray: String { BrowserAppLanguage.localized(
        "browser.color.gray",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorWhite: String { BrowserAppLanguage.localized(
        "browser.color.white",
        comment: "Spoken name of a theme color.",
    ) }
    static var colorBlack: String { BrowserAppLanguage.localized(
        "browser.color.black",
        comment: "Spoken name of a theme color.",
    ) }

    static var menuResetSpaceTabs: String { BrowserAppLanguage.localized(
        "browser.menu.reset_space_tabs",
        comment: "Spaces menu, Space menu and command title that returns every pinned tab of the Space to its pinned page.",
    ) }

    static var menuCollapseAllFolders: String { BrowserAppLanguage.localized(
        "browser.menu.collapse_all_folders",
        comment: "Tabs menu and command title that collapses every folder of the Space.",
    ) }

    static var menuExpandAllFolders: String { BrowserAppLanguage.localized(
        "browser.menu.expand_all_folders",
        comment: "Tabs menu and command title that expands every folder of the Space.",
    ) }

    static var menuInspectElements: String { BrowserAppLanguage.localized(
        "browser.menu.inspect_elements",
        comment: "Menu item.",
    ) }

    static var menuJavaScriptConsole: String { BrowserAppLanguage.localized(
        "browser.menu.javascript_console",
        comment: "Menu item.",
    ) }

    static var menuMuteAllTabs: String { BrowserAppLanguage.localized(
        "browser.menu.mute_all_tabs",
        comment: "Command that mutes every open tab.",
    ) }

    static var menuUnmuteAllTabs: String { BrowserAppLanguage.localized(
        "browser.menu.unmute_all_tabs",
        comment: "Command that brings back the sound of every open tab.",
    ) }

    static var menuOpenPictureInPicture: String { BrowserAppLanguage.localized(
        "browser.menu.open_picture_in_picture",
        comment: "Command that moves the page's video to a floating window, or back.",
    ) }

    static var menuManageSpaces: String { BrowserAppLanguage.localized(
        "browser.menu.manage_spaces",
        comment: "Menu item.",
    ) }

    static var menuShareTab: String { BrowserAppLanguage.localized(
        "browser.menu.share_tab",
        comment: "Menu item.",
    ) }

    static var menuViewLibrary: String { BrowserAppLanguage.localized(
        "browser.menu.view_library",
        comment: "Menu item that opens the Library.",
    ) }

    /// The Window menu says Open Library…; Settings say View Library.
    static var menuOpenLibrary: String { BrowserAppLanguage.localized(
        "browser.menu.open_library",
        comment: "Window menu item that opens the Library.",
    ) }

    static var scriptJavaScriptTurnedOff: String { BrowserAppLanguage.localized(
        "browser.script.javascript_turned_off",
        comment: "Error for a script that runs JavaScript while the setting is off.",
    ) }
    static var menuTurnOnDeveloperMode: String { BrowserAppLanguage.localized(
        "browser.menu.developer_mode_on",
        comment: "Developer menu item.",
    ) }

    static var captureInPortraitMode: String { BrowserAppLanguage.localized(
        "browser.capture.portrait",
        comment: "Menu item and button.",
    ) }

    static var calendarJoinMeeting: String { BrowserAppLanguage.localized(
        "browser.calendar.join_meeting",
        comment: "Command.",
    ) }

    static var settingsMeetingReminderOff: String { BrowserAppLanguage.localized(
        "browser.settings.meeting_reminder.off",
        comment: "Option.",
    ) }
    static var settingsMeetingReminderOne: String { BrowserAppLanguage.localized(
        "browser.settings.meeting_reminder.1",
        comment: "Option.",
    ) }
    static var settingsMeetingReminderFive: String { BrowserAppLanguage.localized(
        "browser.settings.meeting_reminder.5",
        comment: "Option.",
    ) }
    static var settingsMeetingReminderTen: String { BrowserAppLanguage.localized(
        "browser.settings.meeting_reminder.10",
        comment: "Option.",
    ) }

    static var javaScriptDialogCancel: String { BrowserAppLanguage.localized(
        "browser.js_dialog.cancel",
        comment: "A page's alert.",
    ) }

    static var menuTranslatePage: String { BrowserAppLanguage.localized(
        "browser.menu.translate_page",
        comment: "Command.",
    ) }
    static var menuGoBack: String { BrowserAppLanguage.localized("browser.menu.go_back", comment: "Archive menu item.")
    }

    static var menuGoForward: String { BrowserAppLanguage.localized(
        "browser.menu.go_forward",
        comment: "Archive menu item.",
    ) }
    static var menuRefreshPage: String { BrowserAppLanguage.localized(
        "browser.menu.refresh_page",
        comment: "View menu item.",
    ) }
    static var menuBlankWindow: String { BrowserAppLanguage.localized(
        "browser.menu.blank_window",
        comment: "File menu item.",
    ) }
    static var menuShowSpelling: String { BrowserAppLanguage.localized(
        "browser.menu.show_spelling",
        comment: "Spelling menu item.",
    ) }
    static var menuCheckDocument: String { BrowserAppLanguage.localized(
        "browser.menu.check_document",
        comment: "Spelling menu item.",
    ) }
    static var menuBold: String { BrowserAppLanguage.localized("browser.menu.bold", comment: "Font menu item.") }
    static var menuItalic: String { BrowserAppLanguage.localized("browser.menu.italic", comment: "Font menu item.") }
    static var menuUnderline: String {
        BrowserAppLanguage.localized("browser.menu.underline", comment: "Font menu item.")
    }

    static var menuNetworkInspector: String { BrowserAppLanguage.localized(
        "browser.menu.network_inspector",
        comment: "Developer menu item.",
    ) }
    static var menuViewMedia: String { BrowserAppLanguage.localized(
        "browser.menu.view_media",
        comment: "Window menu item.",
    ) }

    static var libraryMediaDocuments: String { BrowserAppLanguage.localized(
        "browser.library.media_source.documents", comment: "Media folder: the user's Documents folder.",
    ) }
    static var libraryMediaDesktop: String { BrowserAppLanguage.localized(
        "browser.library.media_source.desktop", comment: "Media folder: the user's Desktop.",
    ) }
    static var libraryMediaScreenshots: String { BrowserAppLanguage.localized(
        "browser.library.media_source.screenshots", comment: "Media folder: where screenshots are saved.",
    ) }
    static var libraryMediaCaptures: String { BrowserAppLanguage.localized(
        "browser.library.media_source.captures", comment: "Media source: pictures saved to the Library from captures.",
    ) }
    static var libraryMediaDownloads: String { BrowserAppLanguage.localized(
        "browser.library.media_source.downloads", comment: "Media folder: the download folder.",
    ) }

    static var menuNewSpaceEllipsis: String { BrowserAppLanguage.localized(
        "browser.menu.new_space_ellipsis",
        comment: "Spaces menu item; it opens the new Space's page.",
    ) }
    static var menuNewFolderEllipsis: String { BrowserAppLanguage.localized(
        "browser.menu.new_folder_ellipsis",
        comment: "Tabs menu item; it creates a folder and starts naming it.",
    ) }
    static var menuViewDownloadsEllipsis: String { BrowserAppLanguage.localized(
        "browser.menu.view_downloads_ellipsis",
        comment: "Window menu item; it opens the downloads list.",
    ) }
    static var menuViewDownloads: String { BrowserAppLanguage.localized(
        "browser.menu.view_downloads",
        comment: "View menu and command title that opens the downloads list.",
    ) }

    static var menuSelectNextTabAlternate: String { BrowserAppLanguage.localized(
        "browser.menu.select_next_tab_alternate",
        comment: "Settings shortcut title for the second shortcut of Next Tab.",
    ) }

    static var menuSelectPreviousTabAlternate: String { BrowserAppLanguage.localized(
        "browser.menu.select_previous_tab_alternate",
        comment: "Settings shortcut title for the second shortcut of Previous Tab.",
    ) }

    static var menuSelectNextSpace: String { BrowserAppLanguage.localized(
        "browser.menu.select_next_space",
        comment: "View menu and command title that switches to the next Space.",
    ) }

    static var menuSelectPreviousSpace: String { BrowserAppLanguage.localized(
        "browser.menu.select_previous_space",
        comment: "View menu and command title that switches to the previous Space.",
    ) }

    static var menuOpenExtensions: String { BrowserAppLanguage.localized(
        "browser.menu.open_extensions",
        comment: "View menu and command title that opens the site control center with the extensions.",
    ) }

    static var menuRevealCurrentTab: String { BrowserAppLanguage.localized(
        "browser.menu.reveal_current_tab",
        comment: "View menu and command title that scrolls the sidebar to the selected tab and shows it.",
    ) }

    static var menuCopyLinkAsMarkdown: String { BrowserAppLanguage.localized(
        "browser.menu.copy_link_as_markdown",
        comment: "Edit menu and command title that copies the page as a Markdown link.",
    ) }

    static var menuCopyLinkAsQuote: String { BrowserAppLanguage.localized(
        "browser.menu.copy_link_as_quote",
        comment: "Edit menu and command title that copies a link to the text selected in the page.",
    ) }

    static var menuSelectNextTab: String { BrowserAppLanguage.localized(
        "browser.menu.select_next_tab",
        comment: "View menu and command title that selects the next item in the sidebar.",
    ) }

    static var menuSelectPreviousTab: String { BrowserAppLanguage.localized(
        "browser.menu.select_previous_tab",
        comment: "View menu and command title that selects the previous item in the sidebar.",
    ) }

    static var menuGoToLastSidebarItem: String { BrowserAppLanguage.localized(
        "browser.menu.go_to_last_sidebar_item",
        comment: "Command title that selects the last tab in the sidebar.",
    ) }

    static var splitSeparateAllTabsAction: String { BrowserAppLanguage.localized(
        "browser.split.separate_all_tabs",
        comment: "Ends a Split View and keeps its tabs as separate tabs.",
    ) }

    static var menuToggleSidebar: String { BrowserAppLanguage.localized(
        "browser.menu.toggle_sidebar",
        comment: "Toggle Sidebar menu item title.",
    ) }

    static var menuClearTemporaryTabs: String { BrowserAppLanguage.localized(
        "browser.menu.clear_temporary_tabs",
        comment: "Clear Temporary Tabs menu item title.",
    ) }

    static var webAppCloseWindowAction: String { BrowserAppLanguage.localized(
        "browser.web_app.close_window_action",
        comment: "File menu item for closing a web app window.",
    ) }

    static var webAppZoomOutAction: String { BrowserAppLanguage.localized(
        "browser.web_app.zoom_out_action",
        comment: "Menu item for decreasing web app page zoom.",
    ) }

    static var webAppZoomResetAction: String { BrowserAppLanguage.localized(
        "browser.web_app.zoom_reset_action",
        comment: "Menu item for resetting web app page zoom.",
    ) }

    static var webAppZoomInAction: String { BrowserAppLanguage.localized(
        "browser.web_app.zoom_in_action",
        comment: "Menu item for increasing web app page zoom.",
    ) }

    static var cancelAction: String { BrowserAppLanguage.localized(
        "browser.action.cancel",
        comment: "Generic cancel button title.",
    ) }

    static var webAppErrorApplicationsDirectoryUnavailable: String { BrowserAppLanguage.localized(
        "browser.web_app.error.applications_directory_unavailable",
        comment: "Error shown when the user's Applications directory is unavailable.",
    ) }

    static var webAppErrorInvalidHostBundle: String { BrowserAppLanguage.localized(
        "browser.web_app.error.invalid_host_bundle",
        comment: "Error shown when OpenArc's host app bundle is invalid.",
    ) }

    static var webAppErrorInvalidName: String { BrowserAppLanguage.localized(
        "browser.web_app.error.invalid_name",
        comment: "Error shown when a web app name is invalid.",
    ) }

    static var webAppErrorMissingHostExecutable: String { BrowserAppLanguage.localized(
        "browser.web_app.error.missing_host_executable",
        comment: "Error shown when OpenArc's executable is unavailable for a web app shim.",
    ) }

    static var webAppErrorMissingLauncherExecutable: String { BrowserAppLanguage.localized(
        "browser.web_app.error.missing_launcher_executable",
        comment: "Error shown when OpenArc's dedicated web app launcher is unavailable.",
    ) }

    static var webAppErrorUnsupportedURL: String { BrowserAppLanguage.localized(
        "browser.web_app.error.unsupported_url",
        comment: "Error shown when a page cannot be installed as a web app.",
    ) }

    static var quitShortcutTitle: String { BrowserAppLanguage.localized(
        "browser.menu.quit_shortcut_title",
        comment: "Conflict title for the system quit shortcut.",
    ) }

    static var sidebarClearTemporaryTabsTooltip: String { BrowserAppLanguage.localized(
        "browser.sidebar.clear_temporary_tabs_tooltip",
        comment: "Tooltip shown for clearing temporary tabs.",
    ) }

    static var menuEnterFullScreen: String { BrowserAppLanguage.localized(
        "browser.menu.enter_full_screen",
        comment: "View menu item that puts the window in full screen.",
    ) }
    static var tabArchiveAction: String { BrowserAppLanguage.localized(
        "browser.tab.archive_action",
        comment: "Context menu title for archiving a tab.",
    ) }

    static var tabArchiveTooltip: String { BrowserAppLanguage.localized(
        "browser.tab.archive_tooltip",
        comment: "Tooltip shown for archiving a tab.",
    ) }

    static var tabCopyURLAction: String { BrowserAppLanguage.localized(
        "browser.tab.copy_url_action",
        comment: "Tooltip title for copying the current page URL.",
    ) }

    static var menuCaptureArea: String { BrowserAppLanguage.localized(
        "browser.menu.capture_area",
        comment: "File menu and command title that lets the user outline part of the page to copy as an image.",
    ) }

    static var siteCaptureFullPageAction: String { BrowserAppLanguage.localized(
        "browser.site.capture_full_page",
        comment: "Context menu item for capturing the full current page to the pasteboard.",
    ) }

    static var syncAccountServerNotConfigured: String { BrowserAppLanguage.localized(
        "browser.sync.account.server_not_configured",
        comment: "Message shown when sync is disabled because no server URL is configured.",
    ) }

    static var syncAccountDifferentOwner: String { BrowserAppLanguage.localized(
        "browser.sync.account.different_owner",
        comment: "Sync profile belongs to another account.",
    ) }
    static var syncAccountSignInAgain: String { BrowserAppLanguage.localized(
        "browser.sync.account.sign_in_again",
        comment: "Credentials need fresh sign-in.",
    ) }
    static var syncAccountUnavailable: String { BrowserAppLanguage.localized(
        "browser.sync.account.unavailable",
        comment: "Durable sync store unavailable.",
    ) }

    static var syncAccountMethodUnavailable: String { BrowserAppLanguage.localized(
        "browser.sync.account.method_unavailable",
        comment: "Error when the server is not configured for a sign-in method.",
    ) }

    static var syncAccountTooManyRequests: String { BrowserAppLanguage.localized(
        "browser.sync.account.too_many_requests",
        comment: "Error when the server rate-limits sign-in.",
    ) }

    static var syncAccountInvalidEmail: String { BrowserAppLanguage.localized(
        "browser.sync.account.invalid_email",
        comment: "Error for an email the server cannot send a code to.",
    ) }

    static var syncAccountInvalidCode: String { BrowserAppLanguage.localized(
        "browser.sync.account.invalid_code",
        comment: "Error for a wrong or expired emailed sign-in code.",
    ) }

    static var syncAccountSignInExpired: String { BrowserAppLanguage.localized(
        "browser.sync.account.sign_in_expired",
        comment: "Error when a web sign-in took too long.",
    ) }

    static var syncAccountProviderFailed: String { BrowserAppLanguage.localized(
        "browser.sync.account.provider_failed",
        comment: "Error when a sign-in provider failed.",
    ) }

    static var syncAccountMethods: String { BrowserAppLanguage.localized(
        "browser.sync.account.method.methods",
        comment: "Title of the list of ways to sign in to the account.",
    ) }

    static var syncAccountMethodConnect: String { BrowserAppLanguage.localized(
        "browser.sync.account.method.connect",
        comment: "Button that adds Apple, Google or GitHub as a way to sign in.",
    ) }

    static var syncAccountMethodDisconnect: String { BrowserAppLanguage.localized(
        "browser.sync.account.method.disconnect",
        comment: "Button that removes a way to sign in.",
    ) }

    static var syncAccountMethodNotConnected: String { BrowserAppLanguage.localized(
        "browser.sync.account.method.not_connected",
        comment: "Under a provider that does not sign in to the account yet.",
    ) }

    static var syncAccountMethodTaken: String { BrowserAppLanguage.localized(
        "browser.sync.account.method.taken",
        comment: "Error when the provider signs in to another account.",
    ) }

    static var syncAccountMethodLastWay: String { BrowserAppLanguage.localized(
        "browser.sync.account.method.last_way",
        comment: "Why the only way to sign in cannot be removed.",
    ) }

    static var syncAccountEmail: String { BrowserAppLanguage.localized(
        "browser.sync.account.email_placeholder",
        comment: "The email way to sign in.",
    ) }

    static var syncAccountDeleteCancel: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_cancel",
        comment: "Button that keeps the account.",
    ) }

    static var syncServerUnreachable: String { BrowserAppLanguage.localized(
        "browser.sync.server_unreachable",
        comment: "Error when a sign-in, sync or account request cannot reach the server.",
    ) }

    static var syncAccountDeleteSignInAgain: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_sign_in_again",
        comment: "Error when the access token is no longer valid for account deletion.",
    ) }

    static var syncAccountDeleteFailed: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_failed",
        comment: "Error when the server fails to delete the account.",
    ) }

    static var updateEditionChrome: String { BrowserAppLanguage.localized(
        "browser.updates.edition.chrome",
        comment: "Edition option: the Chrome edition of the app, the default one.",
    ) }

    static var updateEditionFull: String { BrowserAppLanguage.localized(
        "browser.updates.edition.full",
        comment: "Edition option: the Full edition of the app, with every engine.",
    ) }

    static var updateEditionLadybird: String { BrowserAppLanguage.localized(
        "browser.updates.edition.ladybird",
        comment: "Edition option: the Ladybird edition of the app.",
    ) }

    static var updateEditionWebKit: String { BrowserAppLanguage.localized(
        "browser.updates.edition.webkit",
        comment: "Edition option: the WebKit edition of the app.",
    ) }

    static var updateChannelStable: String { BrowserAppLanguage.localized(
        "browser.updates.channel.stable",
        comment: "Stable update channel title.",
    ) }

    static var updateChannelBeta: String { BrowserAppLanguage.localized(
        "browser.updates.channel.beta",
        comment: "Beta update channel title.",
    ) }

    static var updateDisabled: String { BrowserAppLanguage.localized(
        "browser.updates.disabled",
        comment: "Update status window.",
    ) }
    static var updateWaitingForWiFi: String { BrowserAppLanguage.localized(
        "browser.updates.waiting_wifi",
        comment: "Update status window.",
    ) }
    static var updateChecking: String { BrowserAppLanguage.localized(
        "browser.updates.checking",
        comment: "Update status window.",
    ) }
    static var updateDownloading: String { BrowserAppLanguage.localized(
        "browser.updates.downloading",
        comment: "Update status window.",
    ) }
    static var updatePreparing: String { BrowserAppLanguage.localized(
        "browser.updates.preparing",
        comment: "Update status window.",
    ) }
    static var updateInstalling: String { BrowserAppLanguage.localized(
        "browser.updates.installing",
        comment: "Update status window.",
    ) }
    static var updateNone: String { BrowserAppLanguage.localized(
        "browser.updates.none",
        comment: "Update status window.",
    ) }
    static var updateFinished: String { BrowserAppLanguage.localized(
        "browser.updates.finished",
        comment: "Update status window.",
    ) }
    static var updateUnavailable: String { BrowserAppLanguage.localized(
        "browser.updates.unavailable",
        comment: "Update status window.",
    ) }
    static var updateUnavailableDetail: String { BrowserAppLanguage.localized(
        "browser.updates.unavailable_detail",
        comment: "Update status window.",
    ) }
    static var updateContinueDetail: String { BrowserAppLanguage.localized(
        "browser.updates.continue_detail",
        comment: "Update status window.",
    ) }
    static var updateReadyDetail: String { BrowserAppLanguage.localized(
        "browser.updates.ready_detail",
        comment: "Update status window.",
    ) }

    static var updateReadyTitle: String { BrowserAppLanguage.localized(
        "browser.updates.ready.title",
        comment: "Title shown when an update has been downloaded.",
    ) }

    static var updateRestartAction: String { BrowserAppLanguage.localized(
        "browser.updates.restart_action",
        comment: "Button title for installing a downloaded update immediately.",
    ) }

    static var updateFailedTitle: String { BrowserAppLanguage.localized(
        "browser.updates.failed.title",
        comment: "Title shown when a downloaded update could not be installed.",
    ) }

    static var updateDownloadAction: String { BrowserAppLanguage.localized(
        "browser.updates.download_action",
        comment: "Button title for downloading an update that could not be installed, to install it by hand.",
    ) }

    static var settingsAppearanceSystem: String { BrowserAppLanguage.localized(
        "browser.settings.general.appearance.system",
        comment: "Appearance setting option that follows the system appearance.",
    ) }

    static var settingsAppearanceLight: String { BrowserAppLanguage.localized(
        "browser.settings.general.appearance.light",
        comment: "Appearance setting option that forces the light appearance.",
    ) }

    static var settingsAppearanceDark: String { BrowserAppLanguage.localized(
        "browser.settings.general.appearance.dark",
        comment: "Appearance setting option that forces the dark appearance.",
    ) }

    static var settingsDefaultBrowserAction: String { BrowserAppLanguage.localized(
        "browser.settings.default_browser.action",
        comment: "Settings row button title for setting OpenArc as default.",
    ) }

    static var defaultBrowserTryTitle: String { BrowserAppLanguage.localized(
        "browser.default_browser.try.title",
        comment: "Question asked a day after the welcome's default browser step was skipped.",
    ) }

    static var defaultBrowserTryMessage: String { BrowserAppLanguage.localized(
        "browser.default_browser.try.message",
        comment: "Text under the question to try OpenArc as the default browser for a week.",
    ) }

    static var defaultBrowserTryAction: String { BrowserAppLanguage.localized(
        "browser.default_browser.try.action",
        comment: "Button: make OpenArc the default browser for a week's trial.",
    ) }

    static var defaultBrowserNotNow: String { BrowserAppLanguage.localized(
        "browser.default_browser.not_now",
        comment: "Button: do not make OpenArc the default browser, and do not ask again.",
    ) }

    static var defaultBrowserKeepTitle: String { BrowserAppLanguage.localized(
        "browser.default_browser.keep.title",
        comment: "Question asked after a week's trial as the default browser.",
    ) }

    static var defaultBrowserKeepMessage: String { BrowserAppLanguage.localized(
        "browser.default_browser.keep.message",
        comment: "Text under the question whether to keep OpenArc as the default browser.",
    ) }

    static var defaultBrowserKeepAction: String { BrowserAppLanguage.localized(
        "browser.default_browser.keep.action",
        comment: "Button: keep OpenArc as the default browser.",
    ) }

    static var defaultBrowserSwitchBack: String { BrowserAppLanguage.localized(
        "browser.default_browser.switch_back",
        comment: "Button: make the browser used before the trial the default again.",
    ) }

    static var passkeyKeepHereMessage: String { BrowserAppLanguage.localized(
        "browser.passkeys.keep_here.message",
        comment: "Text under the question whether OpenArc should save the new passkey itself.",
    ) }

    static var passkeyKeepHereAction: String { BrowserAppLanguage.localized(
        "browser.passkeys.keep_here.action",
        comment: "Button: save the new passkey in OpenArc.",
    ) }

    static var defaultBrowserLostTitle: String { BrowserAppLanguage.localized(
        "browser.default_browser.lost.title",
        comment: "Notice shown when another browser became the default in OpenArc's place.",
    ) }

    static var defaultBrowserLostMessage: String { BrowserAppLanguage.localized(
        "browser.default_browser.lost.message",
        comment: "Text under the notice that OpenArc is no longer the default browser; its buttons make it the default again or decline.",
    ) }

    static var defaultBrowserLostDecline: String { BrowserAppLanguage.localized(
        "browser.default_browser.lost.decline",
        comment: "Button: leave the other browser as the default, and do not ask again.",
    ) }

    static var settingsSearch: String { BrowserAppLanguage.localized(
        "browser.settings.search",
        comment: "Search settings section title.",
    ) }

    static var settingsSearchEngineGoogle: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.google",
        comment: "Google search engine picker title.",
    ) }

    static var settingsSearchEngineMicrosoftBing: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.microsoft_bing",
        comment: "Microsoft Bing search engine picker title.",
    ) }

    static var settingsSearchEngineYahoo: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.yahoo",
        comment: "Yahoo search engine picker title.",
    ) }

    static var settingsSearchEngineDuckDuckGo: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.duckduckgo",
        comment: "DuckDuckGo search engine picker title.",
    ) }

    static var settingsSearchEngineEcosia: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.ecosia",
        comment: "Ecosia search engine picker title.",
    ) }

    static var settingsSearchEngineBrave: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.brave",
        comment: "Brave Search engine picker title.",
    ) }

    static var settingsSearchEngineQwant: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.qwant",
        comment: "Qwant search engine picker title.",
    ) }

    static var settingsSearchEngineYandex: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.yandex",
        comment: "Yandex search engine picker title.",
    ) }

    static var settingsSearchEngineBaidu: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine.baidu",
        comment: "Baidu search engine picker title.",
    ) }

    static var settingsAISearchProviderChatGPT: String { BrowserAppLanguage.localized(
        "browser.settings.ai_search_provider.chatgpt",
        comment: "ChatGPT AI provider picker title.",
    ) }

    static var settingsAISearchProviderClaude: String { BrowserAppLanguage.localized(
        "browser.settings.ai_search_provider.claude",
        comment: "Claude AI provider picker title.",
    ) }

    static var settingsAISearchProviderGemini: String { BrowserAppLanguage.localized(
        "browser.settings.ai_search_provider.gemini",
        comment: "Gemini AI provider picker title.",
    ) }

    static var settingsAISearchProviderPerplexity: String { BrowserAppLanguage.localized(
        "browser.settings.ai_search_provider.perplexity",
        comment: "Perplexity AI provider picker title.",
    ) }

    static var settingsAISearchProviderDeepSeek: String { BrowserAppLanguage.localized(
        "browser.settings.ai_search_provider.deepseek",
        comment: "DeepSeek AI provider picker title.",
    ) }

    static var settingsShowBookmarksBar: String { BrowserAppLanguage.localized(
        "browser.settings.content.show_bookmarks_bar",
        comment: "Show bookmarks bar setting title.",
    ) }

    static var settingsQuitWarningCancel: String { BrowserAppLanguage.localized(
        "browser.settings.quit_warning.cancel",
        comment: "Cancel button title in quit warning alert.",
    ) }

    static var settingsLifetimeTwelveHours: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.lifetime.12h",
        comment: "Option title for archiving temporary tabs after 12 hours.",
    ) }

    static var settingsLifetimeTwentyFourHours: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.lifetime.24h",
        comment: "Option title for archiving temporary tabs after 24 hours.",
    ) }

    static var settingsLifetimeSevenDays: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.lifetime.7d",
        comment: "Option title for archiving temporary tabs after 7 days.",
    ) }

    static var settingsLifetimeThreeDays: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.lifetime.3d",
        comment: "Option title for archiving temporary tabs after 3 days.",
    ) }

    static var settingsLifetimeThirtyDays: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.lifetime.30d",
        comment: "Option title for archiving temporary tabs after 30 days.",
    ) }

    static var menuHideOthers: String { BrowserAppLanguage.localized(
        "browser.menu.hide_others",
        comment: "App menu item that hides the other apps.",
    ) }

    static var menuMinimize: String { BrowserAppLanguage.localized(
        "browser.menu.minimize",
        comment: "Window menu item that minimizes the front window.",
    ) }

    static var menuBoostThisSite: String { BrowserAppLanguage.localized(
        "browser.menu.boost_this_site",
        comment: "View menu and command: open the Boost editor for the current site, which has no Boost yet.",
    ) }
    static var menuViewBoosts: String { BrowserAppLanguage.localized(
        "browser.menu.view_boosts",
        comment: "Command bar and shortcuts: open the Library's Boosts.",
    ) }
    static var boostCancel: String { BrowserAppLanguage.localized(
        "browser.boost.cancel",
        comment: "Rename and delete dialog button.",
    ) }

    static func syncAccountMethodDisconnectTitle(_ provider: String) -> String {
        String(format: BrowserAppLanguage.localized(
            "browser.sync.account.method.disconnect_title",
            comment: "Question before a way to sign in is removed; the provider's name.",
        ), provider)
    }

    static func syncAccountMethodDisconnectDetail(_ provider: String) -> String {
        String(format: BrowserAppLanguage.localized(
            "browser.sync.account.method.disconnect_detail",
            comment: "What removing a way to sign in does; the provider's name.",
        ), provider)
    }

    static func passkeyKeepHereTitle(_ site: String) -> String {
        String(format: BrowserAppLanguage.localized(
            "browser.passkeys.keep_here.title",
            comment: "Question after Google Chrome's window was closed without saving a new passkey. %@ is the site.",
        ), site)
    }

    static func agentConsentTitle(_ caller: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.agent.consent_title",
                comment: "Asks whether an agent may control the browser. Value: who, such as Codex in Terminal.",
            ),
            caller,
        )
    }

    static func agentCallerInApp(agent: String, app: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.agent.caller_in_app",
                comment: "Names an agent and the app it runs in. First value: agent, such as Codex. Second: app.",
            ),
            agent,
            app,
        )
    }

    static func colorLight(_ name: String) -> String {
        String(
            format: BrowserAppLanguage
                .localized("browser.color.light", comment: "A light shade of a spoken color name."),
            name,
        )
    }

    static func colorDark(_ name: String) -> String {
        String(
            format: BrowserAppLanguage.localized("browser.color.dark", comment: "A dark shade of a spoken color name."),
            name,
        )
    }

    static func menuGoToSidebarItem(_ number: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.menu.go_to_sidebar_item",
                comment: "Command title that selects a sidebar tab by its position. %d is 1 to 8.",
            ),
            number,
        )
    }

    static func menuGoToSpace(_ title: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.menu.go_to_space",
                comment: "Shortcut list title that selects a Space. %@ is the Space's name.",
            ),
            title,
        )
    }

    static func splitFocusPaneTitle(_ number: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.menu.focus_split_pane",
                comment: "Command title that focuses a Split View pane by its position. %d is 1 to 4.",
            ),
            number,
        )
    }

    static func webAppErrorBundleSigningFailed(_ details: String) -> String {
        let format = BrowserAppLanguage.localized(
            "browser.web_app.error.bundle_signing_failed",
            comment: "Error shown when the generated web app bundle cannot be signed.",
        )
        return String(format: format, details)
    }

    static func defaultSpaceTitle(index: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.space.default_title",
                comment: "Default title for a newly created browser space. The argument is the 1-based space number.",
            ),
            index,
        )
    }

    static func hideMenuItem(appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.menu.hide",
                comment: "Hide menu item title with the app name placeholder.",
            ),
            appName,
        )
    }

    #if os(macOS)
    static func title(for lifetime: BrowserTemporaryTabLifetime) -> String {
        switch lifetime {
        case .twelveHours:
            settingsLifetimeTwelveHours
        case .twentyFourHours:
            settingsLifetimeTwentyFourHours
        case .threeDays:
            settingsLifetimeThreeDays
        case .sevenDays:
            settingsLifetimeSevenDays
        case .thirtyDays:
            settingsLifetimeThirtyDays
        }
    }
    #endif
}

// MARK: - Content blocking

extension BrowserStrings {}

// MARK: - BrowserStrings + Sharing

extension BrowserStrings {
    static var shareCancel: String { BrowserAppLanguage.localized("browser.share.cancel", comment: "Cancel button.") }
}
