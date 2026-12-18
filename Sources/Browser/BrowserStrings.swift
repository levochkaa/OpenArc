// BrowserStrings.swift

import Foundation

// MARK: - BrowserStrings

enum BrowserStrings {
    static var menuAddAddonToWebKit: String { BrowserAppLanguage.localized(
        "browser.menu.add_addon_to_webkit",
        comment: "View menu: install the Firefox add-on the page shows, for pages WebKit draws.",
    ) }
    static var menuWebKitAddons: String { BrowserAppLanguage.localized(
        "browser.menu.webkit_addons",
        comment: "View menu: the Firefox add-ons WebKit pages run.",
    ) }
    static var menuWebKitAddonsEmpty: String { BrowserAppLanguage.localized(
        "browser.menu.webkit_addons.empty",
        comment: "View menu: no Firefox add-ons are installed for WebKit pages.",
    ) }
    static var webKitAddonPromptTitle: String { BrowserAppLanguage.localized(
        "browser.webkit_addon.prompt.title",
        comment: "Alert title before a Firefox add-on installs; %@ is its name.",
    ) }
    static var webKitAddonPartiallyCompatible: String { BrowserAppLanguage.localized(
        "browser.webkit_addon.partially_compatible",
        comment: "Alert text before a Firefox add-on installs, followed by its permissions.",
    ) }
    static var webKitAddonUnsupported: String { BrowserAppLanguage.localized(
        "browser.webkit_addon.unsupported",
        comment: "Alert text before the add-on features WebKit does not run.",
    ) }
    static var webKitAddonAdd: String { BrowserAppLanguage.localized(
        "browser.webkit_addon.add",
        comment: "Alert button that installs a Firefox add-on for WebKit pages.",
    ) }
    static var webKitAddonFailed: String { BrowserAppLanguage.localized(
        "browser.webkit_addon.failed",
        comment: "Alert title when a Firefox add-on fails to install.",
    ) }
    static var webKitAddonRemoveTitle: String { BrowserAppLanguage.localized(
        "browser.webkit_addon.remove.title",
        comment: "Alert title before a Firefox add-on is removed; %@ is its name.",
    ) }
    static var webKitAddonRemove: String { BrowserAppLanguage.localized(
        "browser.webkit_addon.remove",
        comment: "Alert button that removes a Firefox add-on from WebKit pages.",
    ) }
    static var menuOpenPageInWebKit: String { BrowserAppLanguage.localized(
        "browser.menu.open_page_in_webkit",
        comment: "View menu: show the page in WebKit, which plays protected video.",
    ) }
    static var menuOpenPageInChromium: String { BrowserAppLanguage.localized(
        "browser.menu.open_page_in_chromium",
        comment: "View menu: show a WebKit page in Chromium again.",
    ) }
    static var settingsEngine: String { BrowserAppLanguage.localized(
        "browser.settings.engine",
        comment: "Settings pop-up: the engine that draws pages.",
    ) }
    static var settingsEngineChrome: String { BrowserAppLanguage.localized(
        "browser.settings.engine.chrome_option",
        comment: "Engine pop-up item: Chrome's own engine, the standard one.",
    ) }
    static var settingsEngineWebKit: String { BrowserAppLanguage.localized(
        "browser.settings.engine.webkit_option",
        comment: "Engine pop-up item: WebKit, Safari's engine.",
    ) }
    static var settingsEngineLadybird: String { BrowserAppLanguage.localized(
        "browser.settings.engine.ladybird_option",
        comment: "Engine pop-up item: the Ladybird engine.",
    ) }
    static var settingsEngineDetail: String { BrowserAppLanguage.localized(
        "browser.settings.engine.detail",
        comment: "Explains the engine pop-up.",
    ) }
    static var settingsInterface: String { BrowserAppLanguage.localized(
        "browser.settings.interface",
        comment: "Settings pop-up: AppKit or GPUI draws the app's windows.",
    ) }
    static var settingsInterfaceAppKit: String { BrowserAppLanguage.localized(
        "browser.settings.interface.appkit",
        comment: "Interface pop-up item: the Mac's AppKit interface.",
    ) }
    static var settingsInterfaceGPUI: String { BrowserAppLanguage.localized(
        "browser.settings.interface.gpui",
        comment: "Interface pop-up item: the GPUI interface, the same on every system.",
    ) }
    static var settingsInterfaceDetail: String { BrowserAppLanguage.localized(
        "browser.settings.interface.detail",
        comment: "Explains the interface pop-up.",
    ) }
    static var settingsInterfaceMissing: String { BrowserAppLanguage.localized(
        "browser.settings.interface.missing",
        comment: "Shown under the interface pop-up, dimmed, in a build without the GPUI interface.",
    ) }
    static var settingsInterfaceRelaunchTitle: String { BrowserAppLanguage.localized(
        "browser.settings.interface.relaunch.title",
        comment: "Alert title after the interface setting changed.",
    ) }
    static var settingsInterfaceRelaunchMessage: String { BrowserAppLanguage.localized(
        "browser.settings.interface.relaunch.message",
        comment: "Alert text after the interface setting changed.",
    ) }
    static var settingsWebKitEngineOnly: String { BrowserAppLanguage.localized(
        "browser.settings.engine.webkit.only",
        comment: "Shown under the WebKit engine toggle in a build with no other engine, such as the Mac App Store one.",
    ) }
    static var webKitEngineInternalPageTitle: String { BrowserAppLanguage.localized(
        "browser.webkit_engine.internal_page.title",
        comment: "Tab title of a Chromium page such as chrome://settings while the app runs on WebKit.",
    ) }
    static var webKitEngineInternalPageMessage: String { BrowserAppLanguage.localized(
        "browser.webkit_engine.internal_page",
        comment: "Shown on a Chromium page such as chrome://settings while the app runs on WebKit.",
    ) }
    static var passwordsInSettingsMessage: String { BrowserAppLanguage.localized(
        "browser.internal_page.passwords_in_settings",
        comment: "Shown on openarc://passwords while the app runs on WebKit or Ladybird, above a link that opens Settings.",
    ) }
    static var ladybirdEngineInternalPageTitle: String { BrowserAppLanguage.localized(
        "browser.ladybird_engine.internal_page.title",
        comment: "Tab title of a Chromium page such as chrome://extensions while the app runs on Ladybird.",
    ) }
    static var ladybirdEngineInternalPageMessage: String { BrowserAppLanguage.localized(
        "browser.ladybird_engine.internal_page",
        comment: "Shown on a Chromium page such as chrome://extensions while the app runs on Ladybird.",
    ) }
    static var settingsChromeEngineRelaunchTitle: String { BrowserAppLanguage.localized(
        "browser.settings.engine.relaunch.title",
        comment: "Alert title after the engine setting changed.",
    ) }
    static var settingsChromeEngineRelaunchMessage: String { BrowserAppLanguage.localized(
        "browser.settings.engine.relaunch.message",
        comment: "Alert text after the engine setting changed.",
    ) }
    static var settingsChromeEngineRelaunch: String { BrowserAppLanguage.localized(
        "browser.settings.engine.relaunch",
        comment: "Alert button: relaunch now with the new engine.",
    ) }
    static var settingsChromeEngineLater: String { BrowserAppLanguage.localized(
        "browser.settings.engine.later",
        comment: "Alert button: keep the current engine until the next launch.",
    ) }
    static var settingsProtectedVideoSection: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.section",
        comment: "Settings section about DRM video.",
    ) }
    static var settingsStreamingInWebKit: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.webkit",
        comment: "Settings toggle: pages whose protected video fails in Chromium move to WebKit.",
    ) }
    static var settingsStreamingInWebKitDetail: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.webkit.detail",
        comment: "Explains the protected video toggle.",
    ) }
    static var settingsProtectedVideoEngine: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.engine",
        comment: "Settings pop-up: the engine that plays protected media, Chromium with FairPlay or WebKit.",
    ) }
    static var settingsFairPlayEngine: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.engine.chromium",
        comment: "Protected media engine pop-up item: Chromium, through Apple's FairPlay.",
    ) }
    static var settingsFairPlayInChromiumDetail: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.fairplay.detail",
        comment: "Explains the protected media engine pop-up: what Chromium with FairPlay does.",
    ) }
    static var settingsSiteEnginesReset: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.reset",
        comment: "Settings button: forget the engine chosen for each website.",
    ) }
    static var settingsSiteEnginesResetDetail: String { BrowserAppLanguage.localized(
        "browser.settings.protected_video.reset.detail",
        comment: "Explains the reset of website engine choices.",
    ) }
    static var protectedVideoPromptTitle: String { BrowserAppLanguage.localized(
        "browser.protected_video.prompt.title",
        comment: "Prompt title when Chromium cannot play a page's protected video.",
    ) }
    static var protectedVideoPromptDetail: String { BrowserAppLanguage.localized(
        "browser.protected_video.prompt.detail",
        comment: "Prompt detail; the argument is the site's host.",
    ) }
    static var protectedVideoPromptOpen: String { BrowserAppLanguage.localized(
        "browser.protected_video.prompt.open",
        comment: "Prompt button: open the page in WebKit and keep that for the site.",
    ) }
    static var protectedVideoPromptStay: String { BrowserAppLanguage.localized(
        "browser.protected_video.prompt.stay",
        comment: "Prompt button: keep the page in Chromium.",
    ) }
    static var protectedVideoPromptNever: String { BrowserAppLanguage.localized(
        "browser.protected_video.prompt.never",
        comment: "Prompt button: keep the site in Chromium and stop asking.",
    ) }
    static var webKitDialogOK: String { BrowserAppLanguage.localized(
        "browser.webkit.dialog.ok",
        comment: "Accept a page's alert.",
    ) }
    static var webKitDialogCancel: String { BrowserAppLanguage.localized(
        "browser.webkit.dialog.cancel",
        comment: "Dismiss a page's confirmation or prompt.",
    ) }
    static var webKitDialogTitle: String { BrowserAppLanguage.localized(
        "browser.webkit.dialog.title",
        comment: "Title of a page's alert without a host.",
    ) }

    static var archiveTitle: String { BrowserAppLanguage.localized(
        "browser.archive.title",
        comment: "Window title.",
    ) }
    static var archiveMenuTitle: String { BrowserAppLanguage.localized(
        "browser.archive.menu",
        comment: "Open the profile Archive.",
    ) }
    static var archiveViewAction: String { BrowserAppLanguage.localized(
        "browser.archive.view",
        comment: "Command Bar action to open the profile Archive.",
    ) }
    static var archiveSearch: String { BrowserAppLanguage.localized(
        "browser.archive.search",
        comment: "Archive search placeholder.",
    ) }
    static var archiveRestore: String { BrowserAppLanguage.localized(
        "browser.archive.restore",
        comment: "Restore an archived tab with a new identity.",
    ) }
    static var archiveRemove: String { BrowserAppLanguage.localized(
        "browser.archive.remove",
        comment: "Remove an archive entry.",
    ) }
    static var archiveClear: String { BrowserAppLanguage.localized(
        "browser.archive.clear",
        comment: "Clear local archive entries.",
    ) }
    static var archiveClearConfirm: String { BrowserAppLanguage.localized(
        "browser.archive.clear_confirm",
        comment: "Confirm clearing the captured archive entries.",
    ) }
    static var archiveClearMessage: String { BrowserAppLanguage.localized(
        "browser.archive.clear_message",
        comment: "Archive clear confirmation scope.",
    ) }
    static var archiveDestinationTitle: String { BrowserAppLanguage.localized(
        "browser.archive.destination_title",
        comment: "Missing original Space recovery title.",
    ) }
    static var archiveDestinationMessage: String { BrowserAppLanguage.localized(
        "browser.archive.destination_message",
        comment: "Explicit archive destination.",
    ) }
    static var archiveEmpty: String { BrowserAppLanguage.localized(
        "browser.archive.empty",
        comment: "Empty archive.",
    ) }
    static var archiveNoResults: String { BrowserAppLanguage.localized(
        "browser.archive.no_results",
        comment: "Empty archive search.",
    ) }
    static var archiveLoading: String { BrowserAppLanguage.localized(
        "browser.archive.loading",
        comment: "Archive loading state.",
    ) }
    static var archiveNewer: String { BrowserAppLanguage.localized(
        "browser.archive.newer",
        comment: "Previous archive page.",
    ) }
    static var archiveOlder: String { BrowserAppLanguage.localized(
        "browser.archive.older",
        comment: "Next archive page.",
    ) }
    static var archiveColumnTitle: String { BrowserAppLanguage.localized(
        "browser.archive.column_title",
        comment: "Archive title column.",
    ) }
    static var archiveColumnURL: String { BrowserAppLanguage.localized(
        "browser.archive.column_url",
        comment: "Archive URL column.",
    ) }
    static var archiveColumnDate: String { BrowserAppLanguage.localized(
        "browser.archive.column_date",
        comment: "Archive date column.",
    ) }
    static var archiveRestoreFailed: String { BrowserAppLanguage.localized(
        "browser.archive.restore_failed",
        comment: "Durable restore failure.",
    ) }
    static var archiveDestinationMissing: String { BrowserAppLanguage.localized(
        "browser.archive.destination_missing",
        comment: "Missing destination.",
    ) }
    static var archiveEntryMissing: String { BrowserAppLanguage.localized(
        "browser.archive.entry_missing",
        comment: "Missing or consumed archive entry.",
    ) }
    static var archiveActionFailed: String { BrowserAppLanguage.localized(
        "browser.archive.action_failed",
        comment: "Archive operation failure.",
    ) }
    static var archiveUnavailable: String { BrowserAppLanguage.localized(
        "browser.archive.unavailable",
        comment: "Archive unavailable state.",
    ) }
    static var archiveSearchInvalid: String { BrowserAppLanguage.localized(
        "browser.archive.search_invalid",
        comment: "Invalid archive query.",
    ) }

    static var sessionRecoveryTitle: String { BrowserAppLanguage.localized(
        "browser.session.recovery.title",
        comment: "Unsaved session banner title.",
    ) }
    static var sessionRecoveryRetryMessage: String { BrowserAppLanguage.localized(
        "browser.session.recovery.retry_message",
        comment: "Temporary persistence failure.",
    ) }
    static var sessionRecoveryTerminalMessage: String { BrowserAppLanguage.localized(
        "browser.session.recovery.terminal_message",
        comment: "Session cannot be retried safely.",
    ) }
    static var sessionRecoveryRetry: String { BrowserAppLanguage.localized(
        "browser.session.recovery.retry",
        comment: "Retry saving the session.",
    ) }
    static var sessionRecoverySaveCopy: String { BrowserAppLanguage.localized(
        "browser.session.recovery.save_copy",
        comment: "Export the unsaved session.",
    ) }
    static var sessionRecoveryExportFailed: String { BrowserAppLanguage.localized(
        "browser.session.recovery.export_failed",
        comment: "Session export error title.",
    ) }
    static var sessionRecoveryCloseTitle: String { BrowserAppLanguage.localized(
        "browser.session.recovery.close_title",
        comment: "Confirm loss of unsaved session changes.",
    ) }
    static var sessionRecoveryCloseMessage: String { BrowserAppLanguage.localized(
        "browser.session.recovery.close_message",
        comment: "Cancel to export a session copy.",
    ) }
    static var sessionRecoveryCloseWithoutSaving: String { BrowserAppLanguage.localized(
        "browser.session.recovery.close_without_saving",
        comment: "Explicitly discard unsaved changes.",
    ) }
    static var sessionRecoveryCloseProfileBeforeDeleting: String { BrowserAppLanguage.localized(
        "browser.session.recovery.close_profile_before_deleting",
        comment: "Open profiles cannot be deleted.",
    ) }
    static var applicationName: String { BrowserAppLanguage.localized(
        "browser.app.name",
        comment: "The localized application name.",
    ) }

    static var newTabTitle: String { BrowserAppLanguage.localized(
        "browser.tab.new",
        comment: "Fallback title for a new tab without page metadata.",
    ) }

    static var sidebarNewTab: String { BrowserAppLanguage.localized(
        "browser.sidebar.new_tab",
        comment: "Sidebar button title for creating a new tab.",
    ) }

    static var spaceRenameAction: String { BrowserAppLanguage.localized(
        "browser.space.rename_action",
        comment: "Context menu title for renaming a space.",
    ) }

    static var spaceShowHeaderAction: String { BrowserAppLanguage.localized(
        "browser.space.show_header_action",
        comment: "Space menu title that shows the Space's title row above its pinned tabs.",
    ) }

    static var spaceHideHeaderAction: String { BrowserAppLanguage.localized(
        "browser.space.hide_header_action",
        comment: "Space menu title that hides the Space's title row above its pinned tabs.",
    ) }

    static var spaceChangeIconAction: String { BrowserAppLanguage.localized(
        "browser.space.change_icon_action",
        comment: "Context menu title for changing a space icon.",
    ) }

    static var spaceNewAction: String { BrowserAppLanguage.localized(
        "browser.space.new_action",
        comment: "Tooltip title for creating a new space.",
    ) }

    static var spaceDeleteAction: String { BrowserAppLanguage.localized(
        "browser.space.delete_action",
        comment: "Context menu title for deleting a space.",
    ) }

    static var pinnedTabFolderDefaultTitle: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.default_title",
        comment: "Default title for a pinned tab folder.",
    ) }

    static var pinnedTabFolderNewAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.new_action",
        comment: "Context menu title for creating a pinned tab folder from a pinned tab or selected pinned tabs.",
    ) }

    static var pinnedTabFolderRenameAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.rename_action",
        comment: "Context menu title for renaming a pinned tab folder.",
    ) }

    static var pinnedTabFolderChangeIconAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.change_icon_action",
        comment: "Context menu title for changing a pinned tab folder icon.",
    ) }

    static var pinnedTabFolderNoIconAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.no_icon_action",
        comment: "Menu title for removing a pinned tab folder icon.",
    ) }

    static var pinnedTabFolderDeleteAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.delete_action",
        comment: "Context menu action deleting a pinned folder and its current contents.",
    ) }

    static var pinnedTabSeparate: String { BrowserAppLanguage.localized(
        "browser.pinned_tab.separate",
        comment: "Secondary sidebar label on a pinned tab's favicon while Command is held: a click moves the page to its own tab.",
    ) }

    static var pinnedTabBackToPinnedURL: String { BrowserAppLanguage.localized(
        "browser.pinned_tab.back_to_pinned_url",
        comment: "Secondary sidebar label shown while hovering the pinned-tab favicon reset button.",
    ) }

    static var pinnedTabReplaceURLWithCurrentAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab.replace_url_with_current_action",
        comment: "Context menu title for replacing a pinned tab URL with the current page URL.",
    ) }

    static var pinnedTabEditURLAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab.edit_url_action",
        comment: "Context menu title for editing a pinned tab URL.",
    ) }

    static var pinnedTabEditURLPromptTitle: String { BrowserAppLanguage.localized(
        "browser.pinned_tab.edit_url_prompt.title",
        comment: "Prompt title for editing a pinned tab URL.",
    ) }

    static var sidebarHide: String { BrowserAppLanguage.localized(
        "browser.sidebar.hide",
        comment: "Tooltip for hiding the sidebar.",
    ) }

    static var sidebarShow: String { BrowserAppLanguage.localized(
        "browser.sidebar.show",
        comment: "Tooltip for showing the sidebar.",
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

    static var loadingLaunchingBrowser: String { BrowserAppLanguage.localized(
        "browser.loading.launching",
        comment: "Loading message shown while the browser initializes.",
    ) }

    static var loadingOpeningTab: String { BrowserAppLanguage.localized(
        "browser.loading.opening_tab",
        comment: "Loading message shown while a tab opens.",
    ) }

    static var tabCreationFailedTitle: String { BrowserAppLanguage.localized(
        "browser.tab.creation_failed.title",
        comment: "Title shown when a tab could not open.",
    ) }

    static var tabCreationFailedMessage: String { BrowserAppLanguage.localized(
        "browser.tab.creation_failed.message",
        comment: "Recovery instruction shown when a tab could not open.",
    ) }

    static var tabCreationRetry: String { BrowserAppLanguage.localized(
        "browser.tab.creation_failed.retry",
        comment: "Button that retries opening the selected tab.",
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

    static var sitePermissionAllow: String { BrowserAppLanguage.localized(
        "browser.site_permission.allow",
        value: "Allow",
        comment: "Button that grants a site permission request.",
    ) }

    static var sitePermissionBlock: String { BrowserAppLanguage.localized(
        "browser.site_permission.block",
        value: "Block",
        comment: "Button that refuses a site permission request.",
    ) }

    static var sitePermissionDismiss: String { BrowserAppLanguage.localized(
        "browser.site_permission.dismiss",
        comment: "Accessibility label of the button that closes a site permission prompt without an answer.",
    ) }

    static var settingsSitePermissionsTitle: String { BrowserAppLanguage.localized(
        "browser.settings.site_permissions",
        comment: "Settings section of sites with a remembered camera or microphone answer.",
    ) }

    static var settingsSitePermissionsDetail: String { BrowserAppLanguage.localized(
        "browser.settings.site_permissions.detail",
        comment: "Settings detail of the remembered camera and microphone answers.",
    ) }

    static var settingsSitePermissionsEmpty: String { BrowserAppLanguage.localized(
        "browser.settings.site_permissions.empty",
        comment: "Settings text when no site has a remembered camera or microphone answer.",
    ) }

    static var settingsSitePermissionsForget: String { BrowserAppLanguage.localized(
        "browser.settings.site_permissions.forget",
        comment: "Button that forgets a site's camera and microphone answers.",
    ) }

    static var sitePermissionAllowedState: String { BrowserAppLanguage.localized(
        "browser.settings.site_permissions.allowed",
        comment: "A remembered site permission answer: allowed.",
    ) }

    static var sitePermissionBlockedState: String { BrowserAppLanguage.localized(
        "browser.settings.site_permissions.blocked",
        comment: "A remembered site permission answer: blocked.",
    ) }

    static var siteSettingCamera: String { BrowserAppLanguage.localized(
        "browser.site_setting.camera",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingMicrophone: String { BrowserAppLanguage.localized(
        "browser.site_setting.microphone",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingLocation: String { BrowserAppLanguage.localized(
        "browser.site_setting.location",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingNotifications: String { BrowserAppLanguage.localized(
        "browser.site_setting.notifications",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingClipboard: String { BrowserAppLanguage.localized(
        "browser.site_setting.clipboard",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingPopups: String { BrowserAppLanguage.localized(
        "browser.site_setting.popups",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingSound: String { BrowserAppLanguage.localized(
        "browser.site_setting.sound",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingAutomaticDownloads: String { BrowserAppLanguage.localized(
        "browser.site_setting.automatic_downloads",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingMIDI: String { BrowserAppLanguage.localized(
        "browser.site_setting.midi",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingWindowManagement: String { BrowserAppLanguage.localized(
        "browser.site_setting.window_management",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingLocalFonts: String { BrowserAppLanguage.localized(
        "browser.site_setting.local_fonts",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingIdleDetection: String { BrowserAppLanguage.localized(
        "browser.site_setting.idle_detection",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingAutoPictureInPicture: String { BrowserAppLanguage.localized(
        "browser.site_setting.auto_picture_in_picture",
        comment: "Site setting row title in the site control center.",
    ) }

    static var siteSettingAskState: String { BrowserAppLanguage.localized(
        "browser.site_setting.ask",
        comment: "A site setting that asks the user each time.",
    ) }

    static var siteSettingAskAction: String { BrowserAppLanguage.localized(
        "browser.site_setting.ask_action",
        comment: "Site setting menu item that makes the site ask again.",
    ) }

    static var siteControlSettingsSection: String { BrowserAppLanguage.localized(
        "browser.site_control.settings",
        comment: "Section of the site control center listing the site's settings.",
    ) }

    static var siteControlSecure: String { BrowserAppLanguage.localized(
        "browser.site_control.secure",
        comment: "Site control center label for a page loaded over HTTPS.",
    ) }

    static var siteControlNotSecure: String { BrowserAppLanguage.localized(
        "browser.site_control.not_secure",
        comment: "Site control center label for a page loaded without HTTPS.",
    ) }

    static var siteControlShare: String { BrowserAppLanguage.localized(
        "browser.site_control.share",
        comment: "Site control center button that shares the page.",
    ) }

    static var siteControlCapture: String { BrowserAppLanguage.localized(
        "browser.site_control.capture",
        comment: "Site control center button that captures part of the page.",
    ) }

    static var siteControlMore: String { BrowserAppLanguage.localized(
        "browser.site_control.more",
        comment: "Accessibility label of the site control center's menu button.",
    ) }

    static var siteControlClearCache: String { BrowserAppLanguage.localized(
        "browser.site_control.clear_cache",
        comment: "Site control center menu item that clears the cache and reloads.",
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

    static var settingsNewDocumentsTitle: String { BrowserAppLanguage.localized(
        "browser.settings.new_documents.title",
        comment: "Settings section about new documents.",
    ) }

    static var settingsNewDocumentsApp: String { BrowserAppLanguage.localized(
        "browser.settings.new_documents.app",
        comment: "Settings picker for the app new documents open in.",
    ) }

    static var settingsSmallWindowLifetime: String { BrowserAppLanguage.localized(
        "browser.settings.small_window.lifetime",
        comment: "Settings picker for how long an unused small window stays open.",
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

    static var siteControlClearCookies: String { BrowserAppLanguage.localized(
        "browser.site_control.clear_cookies",
        comment: "Site control center menu item that clears cookies and reloads.",
    ) }

    static var siteControlAllSiteSettings: String { BrowserAppLanguage.localized(
        "browser.site_control.all_site_settings",
        comment: "Site control center menu item that opens every setting of the site.",
    ) }

    static var commandBarSiteSearchPlaceholder: String { BrowserAppLanguage.localized(
        "browser.command_bar.site_search.placeholder",
        comment: "Placeholder of the command bar field while it searches one site.",
    ) }

    static var settingsSiteSearchTitle: String { BrowserAppLanguage.localized(
        "browser.settings.site_search",
        comment: "Settings section of sites the command bar can search with Tab.",
    ) }

    static var settingsSiteSearchDetail: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.detail",
        comment: "Settings detail explaining site search shortcuts in the command bar.",
    ) }

    static var settingsSiteSearchName: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.name",
        comment: "Placeholder of a site search's name field.",
    ) }

    static var settingsSiteSearchKeyword: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.keyword",
        comment: "Placeholder of a site search's shortcut field.",
    ) }

    static var settingsSiteSearchURL: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.url",
        comment: "Placeholder of a site search's address field; %s stands for the query.",
    ) }

    static var settingsSiteSearchAdd: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.add",
        comment: "Button that adds a site search.",
    ) }

    static var settingsSiteSearchRemove: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.remove",
        comment: "Accessibility label of the button that removes a site search.",
    ) }

    static var settingsSiteSearchRestoreDefaults: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.restore_defaults",
        comment: "Button that adds back the built-in site searches that were removed.",
    ) }

    static var settingsSiteSearchImport: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.import",
        comment: "Menu button that imports site searches from another browser.",
    ) }

    static var settingsSiteSearchImportNothing: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.import.nothing",
        comment: "Alert after a site search import that found no site searches.",
    ) }

    static var settingsSiteSearchImportMissing: String { BrowserAppLanguage.localized(
        "browser.settings.site_search.import.missing",
        comment: "Alert when the browser to import site searches from has no profile on this Mac.",
    ) }

    static var bookmarksAddCurrentPage: String { BrowserAppLanguage.localized(
        "browser.bookmarks.add_current_page",
        comment: "Tooltip for adding the selected page to bookmarks.",
    ) }

    static var bookmarksRemoveCurrentPage: String { BrowserAppLanguage.localized(
        "browser.bookmarks.remove_current_page",
        comment: "Tooltip for removing the selected page from bookmarks.",
    ) }

    static var bookmarksEditAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.edit_action",
        comment: "Context menu title that edits a bookmark's name, address and folder.",
    ) }

    static var bookmarksEditTitle: String { BrowserAppLanguage.localized(
        "browser.bookmarks.edit_title",
        comment: "Title of the window that edits a bookmark.",
    ) }

    static var bookmarksRenameFolderTitle: String { BrowserAppLanguage.localized(
        "browser.bookmarks.rename_folder_title",
        comment: "Title of the window that edits a bookmark folder.",
    ) }

    static var bookmarksAddPageAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.add_page_action",
        comment: "Context menu title that adds a bookmark at this place.",
    ) }

    static var bookmarksAddPageTitle: String { BrowserAppLanguage.localized(
        "browser.bookmarks.add_page_title",
        comment: "Title of the window that adds a bookmark.",
    ) }

    static var bookmarksAddFolderAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.add_folder_action",
        comment: "Context menu title that adds a bookmark folder at this place.",
    ) }

    static var bookmarksNameField: String { BrowserAppLanguage.localized(
        "browser.bookmarks.name_field",
        comment: "Label of the bookmark name field.",
    ) }

    static var bookmarksURLField: String { BrowserAppLanguage.localized(
        "browser.bookmarks.url_field",
        comment: "Label of the bookmark address field.",
    ) }

    static var bookmarksFolderField: String { BrowserAppLanguage.localized(
        "browser.bookmarks.folder_field",
        comment: "Label of the folder chooser when editing a bookmark.",
    ) }

    static var bookmarksOpenInNewTab: String { BrowserAppLanguage.localized(
        "browser.bookmarks.open_new_tab",
        comment: "Context menu title that opens a bookmark in a new tab.",
    ) }

    static var bookmarksOpenInLittleWindow: String { BrowserAppLanguage.localized(
        "browser.bookmarks.open_little_window",
        comment: "Context menu title that opens a bookmark in a small window.",
    ) }

    static var bookmarksOpenInSplitView: String { BrowserAppLanguage.localized(
        "browser.bookmarks.open_split_view",
        comment: "Context menu title that opens a bookmark in Split View.",
    ) }

    static var bookmarksOpenInIncognito: String { BrowserAppLanguage.localized(
        "browser.bookmarks.open_incognito",
        comment: "Context menu title that opens a bookmark in an incognito window.",
    ) }

    static var bookmarksCut: String { BrowserAppLanguage.localized(
        "browser.bookmarks.cut",
        comment: "Context menu title that cuts a bookmark.",
    ) }

    static var bookmarksCopy: String { BrowserAppLanguage.localized(
        "browser.bookmarks.copy",
        comment: "Context menu title that copies a bookmark.",
    ) }

    static var bookmarksPaste: String { BrowserAppLanguage.localized(
        "browser.bookmarks.paste",
        comment: "Context menu title that pastes a bookmark.",
    ) }

    static var bookmarksSave: String { BrowserAppLanguage.localized(
        "browser.bookmarks.save",
        comment: "Button that saves a bookmark.",
    ) }

    static var bookmarksCancel: String { BrowserAppLanguage.localized(
        "browser.bookmarks.cancel",
        comment: "Button that closes the bookmark editor without saving.",
    ) }

    static var bookmarksEmptyFolder: String { BrowserAppLanguage.localized(
        "browser.bookmarks.empty_folder",
        comment: "Shown in a bookmark folder with nothing in it.",
    ) }

    static var bookmarksMoreItems: String { BrowserAppLanguage.localized(
        "browser.bookmarks.more_items",
        comment: "Tooltip of the button listing bookmarks that do not fit in the bar.",
    ) }

    static var bookmarksRenameAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.rename_action",
        comment: "Context menu title for renaming a bookmark.",
    ) }

    static var bookmarksEditAddressAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.edit_address_action",
        comment: "Context menu title for editing a bookmark address.",
    ) }

    static var bookmarksMoveToAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.move_to_action",
        comment: "Context menu title for moving a bookmark.",
    ) }

    static var bookmarksBarDestination: String { BrowserAppLanguage.localized(
        "browser.bookmarks.bar_destination",
        comment: "Bookmark move destination title for the bookmarks bar root.",
    ) }

    static var bookmarksNewFolderAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.new_folder_action",
        comment: "Context menu title for creating a bookmark folder.",
    ) }

    static var bookmarksDeleteAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.delete_action",
        comment: "Context menu title for deleting a bookmark.",
    ) }

    static var bookmarksManageAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.manage_action",
        comment: "Context menu title for opening bookmark management.",
    ) }

    static var bookmarksRenamePromptTitle: String { BrowserAppLanguage.localized(
        "browser.bookmarks.rename_prompt.title",
        comment: "Prompt title for renaming a bookmark.",
    ) }

    static var bookmarksEditAddressPromptTitle: String { BrowserAppLanguage.localized(
        "browser.bookmarks.edit_address_prompt.title",
        comment: "Prompt title for editing a bookmark URL.",
    ) }

    static var bookmarksNewFolderPromptTitle: String { BrowserAppLanguage.localized(
        "browser.bookmarks.new_folder_prompt.title",
        comment: "Prompt title for creating a bookmark folder.",
    ) }

    static var bookmarksImport: String { BrowserAppLanguage.localized(
        "browser.bookmarks.import",
        comment: "Menu title for importing bookmarks.",
    ) }

    static var bookmarksUntitledFolder: String { BrowserAppLanguage.localized(
        "browser.bookmarks.untitled_folder",
        comment: "Fallback title for an untitled bookmarks folder.",
    ) }

    static var bookmarksHideBarAction: String { BrowserAppLanguage.localized(
        "browser.bookmarks.hide_bar_action",
        comment: "Context menu title for hiding the bookmarks bar.",
    ) }

    static var downloadsTitle: String { BrowserAppLanguage.localized(
        "browser.downloads.title",
        comment: "Title and tooltip for the downloads manager.",
    ) }

    static var downloadsEmpty: String { BrowserAppLanguage.localized(
        "browser.downloads.empty",
        comment: "Message shown when there are no downloads.",
    ) }

    static var downloadsClearFinished: String { BrowserAppLanguage.localized(
        "browser.downloads.clear_finished",
        comment: "Button title for clearing finished downloads.",
    ) }

    static var downloadsOpen: String { BrowserAppLanguage.localized(
        "browser.downloads.open",
        comment: "Button title for opening a downloaded file.",
    ) }

    static var downloadsReveal: String { BrowserAppLanguage.localized(
        "browser.downloads.reveal",
        comment: "Button title for revealing a downloaded file in Finder.",
    ) }

    static var downloadsDefaultFileName: String { BrowserAppLanguage.localized(
        "browser.downloads.default_file_name",
        comment: "Fallback file name for downloads without a suggested name.",
    ) }

    static var downloadsStatusInProgress: String { BrowserAppLanguage.localized(
        "browser.downloads.status.in_progress",
        comment: "Status text for a download that is still running.",
    ) }

    static var downloadsStatusCompleted: String { BrowserAppLanguage.localized(
        "browser.downloads.status.completed",
        comment: "Status text for a completed download.",
    ) }

    static var downloadsStatusCanceled: String { BrowserAppLanguage.localized(
        "browser.downloads.status.canceled",
        comment: "Status text for a canceled download.",
    ) }

    static var downloadsStatusInterrupted: String { BrowserAppLanguage.localized(
        "browser.downloads.status.interrupted",
        comment: "Status text for an interrupted download.",
    ) }

    static var downloadsCompletedDetail: String { BrowserAppLanguage.localized(
        "browser.downloads.detail.completed",
        comment: "Detail text for a completed download.",
    ) }

    static var downloadsCancelAction: String { BrowserAppLanguage.localized(
        "browser.downloads.cancel",
        comment: "Button or menu item that stops a running download.",
    ) }
    static var downloadsCanceledDetail: String { BrowserAppLanguage.localized(
        "browser.downloads.detail.canceled",
        comment: "Detail text for a canceled download.",
    ) }

    static var downloadsInterruptedDetail: String { BrowserAppLanguage.localized(
        "browser.downloads.detail.interrupted",
        comment: "Detail text for an interrupted download.",
    ) }

    static var downloadsTrayFailed: String { BrowserAppLanguage.localized(
        "browser.downloads.tray_failed",
        comment: "Tray row detail for a download that stopped with an error.",
    ) }

    static var downloadsCopyImage: String { BrowserAppLanguage.localized(
        "browser.downloads.copy_image",
        comment: "Menu item that copies a downloaded picture.",
    ) }

    static var downloadsCopyFile: String { BrowserAppLanguage.localized(
        "browser.downloads.copy_file",
        comment: "Menu item that copies a downloaded file.",
    ) }

    static var downloadsOpenImage: String { BrowserAppLanguage.localized(
        "browser.downloads.open_image",
        comment: "Menu item that opens a downloaded picture.",
    ) }

    static var downloadsRemoveFromList: String { BrowserAppLanguage.localized(
        "browser.downloads.remove_from_list",
        comment: "Menu item that drops a download from the list and keeps the file.",
    ) }

    static var downloadsMoveToTrash: String { BrowserAppLanguage.localized(
        "browser.downloads.move_to_trash",
        comment: "Menu item that moves a downloaded file to the Trash.",
    ) }

    static var fileViewerPrevious: String { BrowserAppLanguage.localized(
        "browser.file_viewer.previous",
        comment: "Button of the file viewer that shows the download before this one.",
    ) }

    static var fileViewerNext: String { BrowserAppLanguage.localized(
        "browser.file_viewer.next",
        comment: "Button of the file viewer that shows the download after this one.",
    ) }

    static var downloadsMoreActions: String { BrowserAppLanguage.localized(
        "browser.downloads.more_actions",
        comment: "Tooltip and accessibility label of the button that opens a download's menu.",
    ) }

    static var findBarPlaceholder: String { BrowserAppLanguage.localized(
        "browser.find_bar.placeholder",
        comment: "Placeholder shown in the page find field.",
    ) }

    static var findBarNotFound: String { BrowserAppLanguage.localized(
        "browser.find_bar.not_found",
        comment: "Shown in capitals in the find bar when the page has no match.",
    ) }

    static var findBarPreviousMatch: String { BrowserAppLanguage.localized(
        "browser.find_bar.previous_match",
        comment: "Tooltip for moving to the previous in-page search match.",
    ) }

    static var findBarNextMatch: String { BrowserAppLanguage.localized(
        "browser.find_bar.next_match",
        comment: "Tooltip for moving to the next in-page search match.",
    ) }

    static var findBarClose: String { BrowserAppLanguage.localized(
        "browser.find_bar.close",
        comment: "Tooltip for closing the page find bar.",
    ) }

    static var menuFile: String { BrowserAppLanguage.localized(
        "browser.menu.file",
        comment: "File menu title.",
    ) }

    static var menuEdit: String { BrowserAppLanguage.localized(
        "browser.menu.edit",
        comment: "Edit menu title.",
    ) }

    static var menuView: String { BrowserAppLanguage.localized(
        "browser.menu.view",
        comment: "View menu title.",
    ) }

    static var menuFindTitle: String { BrowserAppLanguage.localized(
        "browser.menu.find.title",
        comment: "Find submenu title.",
    ) }

    static var menuSettings: String { BrowserAppLanguage.localized(
        "browser.menu.settings",
        comment: "Settings menu item title.",
    ) }

    static var menuCheckForUpdates: String { BrowserAppLanguage.localized(
        "browser.menu.check_for_updates",
        comment: "Check for Updates menu item title.",
    ) }

    static var menuSetAsDefaultBrowser: String { BrowserAppLanguage.localized(
        "browser.menu.set_as_default_browser",
        comment: "Set as Default Browser menu item title.",
    ) }

    static var aboutUnknownVersion: String { BrowserAppLanguage.localized(
        "browser.about.unknown_version",
        comment: "Fallback version text when a bundle version is unavailable.",
    ) }

    static var aboutCopyright: String { BrowserAppLanguage.localized(
        "browser.about.copyright",
        comment: "Copyright text shown in the About window.",
    ) }

    static var aboutMadePossiblePrefix: String { BrowserAppLanguage.localized(
        "browser.about.made_possible.prefix",
        comment: "Opening text before the Chromium project link in the About window credits paragraph.",
    ) }

    static var aboutChromiumProjectLinkTitle: String { BrowserAppLanguage.localized(
        "browser.about.chromium_project_link",
        comment: "Linked Chromium project name in the About window credits paragraph.",
    ) }

    static var aboutMadePossibleChromiumProjectSuffix: String { BrowserAppLanguage.localized(
        "browser.about.made_possible.chromium_project_suffix",
        comment: "Text after the Chromium project link and before Chromium credits link in the About window.",
    ) }

    static var aboutOpenSourceSoftwareLinkTitle: String { BrowserAppLanguage.localized(
        "browser.about.open_source_software_link",
        comment: "Linked open source software phrase in the About window credits paragraph.",
    ) }

    static var aboutMadePossibleOtherPrefix: String { BrowserAppLanguage.localized(
        "browser.about.made_possible.other_prefix",
        comment: "Text between the Chromium credits link and OpenArc credits link in the About window.",
    ) }

    static var aboutMadePossibleSuffix: String { BrowserAppLanguage.localized(
        "browser.about.made_possible.suffix",
        comment: "Closing punctuation for the About window credits paragraph.",
    ) }

    static var undoMoveAction: String { BrowserAppLanguage.localized(
        "browser.undo.move_action",
        comment: "Undo menu action name for moving sidebar rows or Spaces.",
    ) }
    static var undoCopyAction: String { BrowserAppLanguage.localized(
        "browser.undo.copy_action",
        comment: "Undo menu action name for copying sidebar rows with an Option-drag.",
    ) }
    static var undoRenameAction: String { BrowserAppLanguage.localized(
        "browser.undo.rename_action",
        comment: "Undo menu action name for renaming a tab, folder, Space or Split View.",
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

    static var menuUseSelectionToFind: String { BrowserAppLanguage.localized(
        "browser.menu.use_selection_to_find",
        comment: "Use Selection to Find menu item title.",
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

    static var peekOpenInPrefix: String { BrowserAppLanguage.localized(
        "browser.peek.open_in_prefix",
        comment: "Start of the small window's button, followed by the Space's name: \"Open in Work\". Keep the trailing space.",
    ) }

    static var peekOpenInMenuTitle: String { BrowserAppLanguage.localized(
        "browser.peek.open_in",
        comment: "Header of the menu that moves a Peek card or small window into a Space as a tab.",
    ) }

    static var peekAddressPlaceholder: String { BrowserAppLanguage.localized(
        "browser.peek.address_placeholder",
        comment: "Placeholder of the small window's address field.",
    ) }

    static var incognitoBannerTitle: String { BrowserAppLanguage.localized(
        "browser.incognito.banner.title",
        comment: "Banner title shown above web content in incognito windows.",
    ) }

    static var incognitoCloseTitle: String { BrowserAppLanguage.localized(
        "browser.incognito.close.title",
        comment: "Title asking before closing the last incognito window during a download.",
    ) }

    static var incognitoCloseMessage: String { BrowserAppLanguage.localized(
        "browser.incognito.close.message",
        comment: "Closing the last incognito window cancels downloads still in progress.",
    ) }

    static var incognitoTabsTitle: String { BrowserAppLanguage.localized(
        "browser.incognito.tabs.title",
        comment: "Sidebar label shown above the new tab button in incognito windows.",
    ) }

    static var menuHistory: String { BrowserAppLanguage.localized(
        "browser.menu.history",
        comment: "History menu item title.",
    ) }

    static var menuFromIPhone: String { BrowserAppLanguage.localized(
        "browser.menu.from_iphone",
        comment: "History menu submenu listing the tabs open on the account's phones and tablets.",
    ) }

    static var menuFromIPhoneEmpty: String { BrowserAppLanguage.localized(
        "browser.menu.from_iphone.empty",
        comment: "Disabled item in the From iPhone submenu when no phone or tablet has tabs.",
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

    static var splitMovePaneLeft: String { BrowserAppLanguage.localized(
        "browser.split.move_left",
        comment: "Split View Menu action that moves the focused pane one place to the left.",
    ) }

    static var splitMovePaneRight: String { BrowserAppLanguage.localized(
        "browser.split.move_right",
        comment: "Split View Menu action that moves the focused pane one place to the right.",
    ) }

    static var splitMovePaneUp: String { BrowserAppLanguage.localized(
        "browser.split.move_up",
        comment: "Split View Menu action that moves the focused pane of a stacked split up.",
    ) }

    static var splitMovePaneDown: String { BrowserAppLanguage.localized(
        "browser.split.move_down",
        comment: "Split View Menu action that moves the focused pane of a stacked split down.",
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

    static var menuShowAllSplitPanes: String { BrowserAppLanguage.localized(
        "browser.menu.show_all_split_panes",
        comment: "View menu and command title that restores every pane after Expand Current Split.",
    ) }

    static var settingsSidebarPosition: String { BrowserAppLanguage.localized(
        "browser.settings.sidebar_position",
        comment: "Settings title for the window edge that shows the sidebar.",
    ) }

    static var settingsSidebarPositionLeft: String { BrowserAppLanguage.localized(
        "browser.settings.sidebar_position.left",
        comment: "Sidebar position option: the left window edge.",
    ) }

    static var settingsSidebarPositionRight: String { BrowserAppLanguage.localized(
        "browser.settings.sidebar_position.right",
        comment: "Sidebar position option: the right window edge.",
    ) }

    static var menuMoveSidebarRight: String { BrowserAppLanguage.localized(
        "browser.menu.move_sidebar_right",
        comment: "View menu and command title that moves the sidebar to the right window edge.",
    ) }

    static var settingsAgentAccess: String { BrowserAppLanguage.localized(
        "browser.settings.agent_access",
        comment: "Settings toggle that lets local programs and AI agents control the browser.",
    ) }

    static var settingsAgentAccessDetail: String { BrowserAppLanguage.localized(
        "browser.settings.agent_access_detail",
        comment: "Explains agent access in Settings.",
    ) }

    static var agentSignInDetail: String { BrowserAppLanguage.localized(
        "browser.agent.signin_detail",
        comment: "Explains that the agent never sees the password.",
    ) }

    static var agentSignInAllow: String { BrowserAppLanguage.localized(
        "browser.agent.signin_allow",
        comment: "Button allowing an agent's sign-in.",
    ) }

    static var agentPresenceStop: String { BrowserAppLanguage.localized(
        "browser.agent.presence_stop",
        comment: "Button on the pill shown while an agent acts in a page; turns agent access off.",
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

    static var settingsAgentsSection: String { BrowserAppLanguage.localized(
        "browser.settings.agents_section",
        comment: "Settings section listing the agents allowed to control the browser.",
    ) }

    static var settingsAgentAutoApprove: String { BrowserAppLanguage.localized(
        "browser.settings.agent_auto_approve",
        comment: "Settings switch letting every local program control the browser without asking.",
    ) }

    static var settingsAgentApprovalsDetail: String { BrowserAppLanguage.localized(
        "browser.settings.agent_approvals_detail",
        comment: "Explains the list of agents allowed to control the browser.",
    ) }

    static var settingsAgentApprovalsEmpty: String { BrowserAppLanguage.localized(
        "browser.settings.agent_approvals_empty",
        comment: "Shown when no agent has been allowed yet.",
    ) }

    static var settingsAgentApprovalsForget: String { BrowserAppLanguage.localized(
        "browser.settings.agent_approvals_forget",
        comment: "Button taking back an agent's permission to control the browser.",
    ) }

    static var agentCallerUnknown: String { BrowserAppLanguage.localized(
        "browser.agent.caller_unknown",
        comment: "Names a program driving the browser when neither the agent nor its app is known.",
    ) }

    static var agentSignInDeny: String { BrowserAppLanguage.localized(
        "browser.agent.signin_deny",
        comment: "Button refusing an agent's sign-in.",
    ) }

    static var commandBarSwitchToTab: String { BrowserAppLanguage.localized(
        "browser.command_bar.switch_to_tab",
        comment: "Trailing label on a command bar row for an open tab.",
    ) }
    static var commandBarRemoveSuggestion: String { BrowserAppLanguage.localized(
        "browser.command_bar.remove_suggestion",
        comment: "The × on a visited page's row in the command bar, which removes it from the suggestions.",
    ) }

    static var onboardingWelcomeTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.welcome_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingWelcomeSubtitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.welcome_subtitle",
        comment: "First-run welcome window.",
    ) }

    static var onboardingGetStarted: String { BrowserAppLanguage.localized(
        "browser.onboarding.get_started",
        comment: "First-run welcome window.",
    ) }

    static var onboardingImportTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.import_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingImportSubtitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.import_subtitle",
        comment: "First-run welcome window.",
    ) }

    static var onboardingImportNothingFound: String { BrowserAppLanguage.localized(
        "browser.onboarding.import_nothing",
        comment: "First-run welcome window.",
    ) }

    static var onboardingImportKeychainNote: String { BrowserAppLanguage.localized(
        "browser.onboarding.import_note",
        comment: "First-run welcome window.",
    ) }

    static var onboardingImport: String { BrowserAppLanguage.localized(
        "browser.onboarding.import",
        comment: "First-run welcome window.",
    ) }

    static var settingsImportSection: String { BrowserAppLanguage.localized(
        "browser.settings.import_section",
        comment: "Settings: section heading for importing data from other browsers or files.",
    ) }

    static var settingsImport: String { BrowserAppLanguage.localized(
        "browser.settings.import",
        comment: "Settings: the button at the end of a browser's row under Import Data.",
    ) }

    static var settingsImportBookmarksHTML: String { BrowserAppLanguage.localized(
        "browser.settings.import_bookmarks_html",
        comment: "Settings: row title for importing bookmarks from a standard HTML bookmarks file.",
    ) }

    static var settingsImportBookmarksHTMLDetail: String { BrowserAppLanguage.localized(
        "browser.settings.import_bookmarks_html_detail",
        comment: "Settings: detail text explaining HTML bookmarks import.",
    ) }

    static var settingsImportBookmarksHTMLEmpty: String { BrowserAppLanguage.localized(
        "browser.settings.import_bookmarks_html_empty",
        comment: "Settings: alert message when an imported HTML bookmarks file contains no bookmarks.",
    ) }

    static var bookmarksImportedHTMLFolder: String { BrowserAppLanguage.localized(
        "browser.bookmarks.imported_html_folder",
        comment: "Folder title for bookmarks imported from an HTML file.",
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

    static var onboardingItemSpaces: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_spaces",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemBookmarks: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_bookmarks",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemPasswords: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_passwords",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemHistory: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_history",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemSignIns: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_signins",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemExtensions: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_extensions",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemSiteSearches: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_site_searches",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemBoosts: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_boosts",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemLinkRules: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_link_rules",
        comment: "First-run welcome window: rules that send links from other apps to a Space.",
    ) }

    static var onboardingItemShortcuts: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_shortcuts",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemArchive: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_archive",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemDeveloperSites: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_developer_sites",
        comment: "First-run welcome window.",
    ) }

    static var onboardingItemCaptures: String { BrowserAppLanguage.localized(
        "browser.onboarding.item_captures",
        comment: "First-run welcome window.",
    ) }

    static var settingsImportEasels: String { BrowserAppLanguage.localized(
        "browser.settings.import_easels",
        comment: "Settings: import row for Easels exported as web pages.",
    ) }

    static var settingsImportEaselsDetail: String { BrowserAppLanguage.localized(
        "browser.settings.import_easels_detail",
        comment: "Settings: detail under the exported Easels import row.",
    ) }

    static var menuImportEasel: String { BrowserAppLanguage.localized(
        "browser.menu.import_easel",
        comment: "File menu: imports Easels exported as web pages.",
    ) }

    static var easelImportChoose: String { BrowserAppLanguage.localized(
        "browser.easel_import.choose",
        comment: "Open panel message for importing exported Easels.",
    ) }

    static var easelImportMissing: String { BrowserAppLanguage.localized(
        "browser.easel_import.missing",
        comment: "Easel import result: the chosen folder or ZIP holds no exported Easel.",
    ) }

    static var easelImportUnreadable: String { BrowserAppLanguage.localized(
        "browser.easel_import.unreadable",
        comment: "Easel import result: the export could not be read.",
    ) }

    static var onboardingTopSitesTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.top_sites_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingTopSitesSubtitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.top_sites_subtitle",
        comment: "First-run welcome window.",
    ) }

    static var onboardingTopSitesFavorites: String { BrowserAppLanguage.localized(
        "browser.onboarding.top_sites_favorites",
        comment: "First-run welcome window.",
    ) }

    static var onboardingTopSitesPinned: String { BrowserAppLanguage.localized(
        "browser.onboarding.top_sites_pinned",
        comment: "First-run welcome window.",
    ) }

    static var onboardingTopSitesAdd: String { BrowserAppLanguage.localized(
        "browser.onboarding.top_sites_add",
        comment: "First-run welcome window.",
    ) }

    static var onboardingBlockerTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.blocker_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingBlockerSubtitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.blocker_subtitle",
        comment: "First-run welcome window.",
    ) }

    static var onboardingThemeTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.theme_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingThemeSubtitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.theme_subtitle",
        comment: "First-run welcome window.",
    ) }

    static var onboardingLookTitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.look_title",
        comment: "First-run welcome window.",
    ) }

    static var onboardingLookSubtitle: String { BrowserAppLanguage.localized(
        "browser.onboarding.look_subtitle",
        comment: "First-run welcome window.",
    ) }

    static var onboardingSidebarLeft: String { BrowserAppLanguage.localized(
        "browser.onboarding.sidebar_left",
        comment: "First-run welcome window.",
    ) }

    static var onboardingSidebarRight: String { BrowserAppLanguage.localized(
        "browser.onboarding.sidebar_right",
        comment: "First-run welcome window.",
    ) }

    static var onboardingShowToolbar: String { BrowserAppLanguage.localized(
        "browser.onboarding.show_toolbar",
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

    static var onboardingDefaultDone: String { BrowserAppLanguage.localized(
        "browser.onboarding.default_done",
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

    static var onboardingTipCommandBar: String { BrowserAppLanguage.localized(
        "browser.onboarding.tip_command_bar",
        comment: "First-run welcome window.",
    ) }

    static var onboardingTipSidebar: String { BrowserAppLanguage.localized(
        "browser.onboarding.tip_sidebar",
        comment: "First-run welcome window.",
    ) }

    static var onboardingTipSplit: String { BrowserAppLanguage.localized(
        "browser.onboarding.tip_split",
        comment: "First-run welcome window.",
    ) }

    static var onboardingTipToolbar: String { BrowserAppLanguage.localized(
        "browser.onboarding.tip_toolbar",
        comment: "First-run welcome window.",
    ) }

    static var menuShowWelcome: String { BrowserAppLanguage.localized(
        "browser.menu.show_welcome",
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

    static var screenShareWindows: String { BrowserAppLanguage.localized(
        "browser.screen_share.windows",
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

    static var shareThisTabInstead: String { BrowserAppLanguage.localized(
        "browser.screen_share.share_tab_instead",
        comment: "Sidebar row button, while another tab is shared in a call, that shares this tab in its place.",
    ) }

    static var screenShareOpenSettings: String { BrowserAppLanguage.localized(
        "browser.screen_share.open_settings",
        comment: "Window that chooses what a website can capture.",
    ) }

    static var menuCustomizeToolbar: String { BrowserAppLanguage.localized(
        "browser.menu.customize_toolbar",
        comment: "View menu command that starts customizing the top toolbar.",
    ) }

    static var toolbarCustomizeHint: String { BrowserAppLanguage.localized(
        "browser.toolbar.customize_hint",
        comment: "Instruction at the top of the toolbar customization palette.",
    ) }

    static var toolbarRestoreDefaults: String { BrowserAppLanguage.localized(
        "browser.toolbar.restore_defaults",
        comment: "Button restoring the default toolbar.",
    ) }

    static var toolbarCustomizeDone: String { BrowserAppLanguage.localized(
        "browser.toolbar.customize_done",
        comment: "Button finishing toolbar customization.",
    ) }

    static var toolbarAddressItem: String { BrowserAppLanguage.localized(
        "browser.toolbar.address_item",
        comment: "Palette name of the page address in the toolbar.",
    ) }

    static var toolbarFlexibleSpaceItem: String { BrowserAppLanguage.localized(
        "browser.toolbar.flexible_space_item",
        comment: "Palette name of the empty space that stretches in the toolbar.",
    ) }

    static var toolbarPinnedExtensionsItem: String { BrowserAppLanguage.localized(
        "browser.toolbar.pinned_extensions_item",
        comment: "Palette name of the pinned extension buttons in the toolbar.",
    ) }

    static var menuShowToolbar: String { BrowserAppLanguage.localized(
        "browser.menu.show_toolbar",
        comment: "View menu and command title that shows the page URL as a toolbar above the page.",
    ) }

    static var menuHideToolbar: String { BrowserAppLanguage.localized(
        "browser.menu.hide_toolbar",
        comment: "View menu and command title that moves the page URL from the toolbar back into the sidebar.",
    ) }

    static var splitPaneGripAccessibilityLabel: String { BrowserAppLanguage.localized(
        "browser.split.pane_grip",
        comment: "Accessibility label of the handle that reorders a Split View pane by dragging.",
    ) }

    static var menuDeveloperTools: String { BrowserAppLanguage.localized(
        "browser.menu.developer_tools",
        comment: "View menu and command title that opens the page's developer tools.",
    ) }

    static var menuViewSource: String { BrowserAppLanguage.localized(
        "browser.menu.view_source",
        comment: "View menu and command title that opens the page's HTML source in a new tab.",
    ) }

    static var sidebarImportUnavailable: String { BrowserAppLanguage.localized(
        "browser.sidebar_import.unavailable",
        comment: "Alert shown when the window cannot take an import right now.",
    ) }

    static var peekSearchSpacesPlaceholder: String { BrowserAppLanguage.localized(
        "browser.peek.search_spaces",
        comment: "Placeholder of the small window's Space picker field.",
    ) }
    static var peekCloseAction: String { BrowserAppLanguage.localized(
        "browser.peek.close",
        comment: "Button that closes a Peek card.",
    ) }

    static var peekOpenInSplitViewAction: String { BrowserAppLanguage.localized(
        "browser.peek.open_in_split_view",
        comment: "Button that moves a Peek card's page into a Split View beside the page behind it.",
    ) }

    static var peekOpenInTabAction: String { BrowserAppLanguage.localized(
        "browser.peek.open_in_tab",
        comment: "Button that moves a Peek card's page into a tab.",
    ) }

    static var settingsPeek: String { BrowserAppLanguage.localized(
        "browser.settings.peek",
        comment: "Settings toggle: Shift-clicked links open in a floating Peek card.",
    ) }

    static var settingsLittleArc: String { BrowserAppLanguage.localized(
        "browser.settings.little_arc",
        comment: "Settings toggle: links from other apps open in a small window of their own.",
    ) }

    static var settingsLittleArcDetail: String { BrowserAppLanguage.localized(
        "browser.settings.little_arc.detail",
        comment: "Settings detail for the small window for links from other apps.",
    ) }

    static var settingsPeekDetail: String { BrowserAppLanguage.localized(
        "browser.settings.peek.detail",
        comment: "Settings detail for the Peek toggle.",
    ) }

    static var settingsLittleWindowOptionCommandClick: String { BrowserAppLanguage.localized(
        "browser.settings.little_window_option_command_click",
        comment: "Settings toggle: Option-Command-clicked links open in a small window of their own.",
    ) }

    static var settingsLittleWindowFromAnyApp: String { BrowserAppLanguage.localized(
        "browser.settings.little_window_any_app",
        comment: "Settings toggle: Option-Command-N opens a small window even while another app is active.",
    ) }

    static var settingsFolderPreviews: String { BrowserAppLanguage.localized(
        "browser.settings.folder_previews",
        comment: "Settings toggle: resting the pointer on a collapsed sidebar folder lists its tabs.",
    ) }

    static var folderPreviewSearchNamedPlaceholder: String { BrowserAppLanguage.localized(
        "browser.folder_preview.search_named_placeholder",
        comment: "Placeholder of the search field in a sidebar folder's preview; the folder's name.",
    ) }
    static var folderPreviewNoMatches: String { BrowserAppLanguage.localized(
        "browser.folder_preview.no_matches",
        comment: "Shown in a folder's preview when no tab matches the search.",
    ) }
    static var folderPreviewSearchPlaceholder: String { BrowserAppLanguage.localized(
        "browser.folder_preview.search_placeholder",
        comment: "Placeholder of the search field in a sidebar folder's preview.",
    ) }

    static var settingsPeekOtherSites: String { BrowserAppLanguage.localized(
        "browser.settings.peek_other_sites",
        comment: "Settings toggle: links to other sites from pinned tabs and Favorites open in Peek.",
    ) }

    static var settingsPeekOtherSitesDetail: String { BrowserAppLanguage.localized(
        "browser.settings.peek_other_sites.detail",
        comment: "Settings detail for opening links to other sites from pinned tabs in Peek.",
    ) }

    static var settingsLinkRoutesTitle: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes",
        comment: "Settings section of rules that choose where links from other apps open.",
    ) }

    static var settingsLinkRoutesDetail: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.detail",
        comment: "Settings detail explaining the rules for links from other apps.",
    ) }

    static var settingsLinkRouteSite: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.site",
        comment: "Link rule condition: the link is on this site.",
    ) }

    static var settingsLinkRouteContains: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.contains",
        comment: "Link rule condition: the link's address contains this text.",
    ) }

    static var settingsLinkRoutePatternPlaceholder: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.pattern_placeholder",
        comment: "Placeholder of a link rule's site or text field.",
    ) }

    static var settingsLinkRouteOpensIn: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.opens_in",
        comment: "Label between a link rule's condition and its destination.",
    ) }

    static var settingsLinkRouteLittleWindow: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.little_window",
        comment: "Link rule destination: a small window of its own.",
    ) }

    static var settingsLinkRouteAdd: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.add",
        comment: "Button that adds a rule for links from other apps.",
    ) }

    static var settingsLinkRouteRemove: String { BrowserAppLanguage.localized(
        "browser.settings.link_routes.remove",
        comment: "Accessibility label of the button that removes a link rule.",
    ) }

    static var menuRestoreLastClosedTab: String { BrowserAppLanguage.localized(
        "browser.menu.restore_last_closed_tab",
        comment: "File menu and command title that reopens the most recently closed tab.",
    ) }

    static var menuOpenLocation: String { BrowserAppLanguage.localized(
        "browser.menu.open_location",
        comment: "File menu and command title that edits the current page's URL in the command bar.",
    ) }

    static var menuTabs: String { BrowserAppLanguage.localized("browser.menu.tabs", comment: "Title of the Tabs menu.")
    }

    static var menuSpaces: String { BrowserAppLanguage.localized(
        "browser.menu.spaces",
        comment: "Title of the Spaces menu.",
    ) }

    static var menuPinTab: String { BrowserAppLanguage.localized(
        "browser.menu.pin_tab",
        comment: "Tabs menu and command title that moves the selected tab into the pinned tabs.",
    ) }

    static var menuUnpinTab: String { BrowserAppLanguage.localized(
        "browser.menu.unpin_tab",
        comment: "Tabs menu and command title that moves the selected pinned tab back to the temporary tabs.",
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

    static var iconPickerSearch: String { BrowserAppLanguage.localized(
        "browser.icon_picker.search",
        comment: "Placeholder of the icon picker's search field.",
    ) }

    static var iconPickerEmoji: String { BrowserAppLanguage.localized(
        "browser.icon_picker.emoji",
        comment: "Icon picker tab with emoji.",
    ) }

    static var iconPickerIcon: String { BrowserAppLanguage.localized(
        "browser.icon_picker.icon",
        comment: "Icon picker tab with symbols.",
    ) }

    static var spaceCreationTitle: String { BrowserAppLanguage.localized(
        "browser.space.creation.title",
        comment: "Title of the sidebar page that creates a Space.",
    ) }

    static var spaceCreationDetail: String { BrowserAppLanguage.localized(
        "browser.space.creation.detail",
        comment: "Description on the sidebar page that creates a Space.",
    ) }

    static var spaceCreationNamePlaceholder: String { BrowserAppLanguage.localized(
        "browser.space.creation.name_placeholder",
        comment: "Placeholder of the new Space's name field.",
    ) }

    static var spaceCreationTheme: String { BrowserAppLanguage.localized(
        "browser.space.creation.theme",
        comment: "Button that opens the theme editor for a new Space.",
    ) }

    static var spaceCreationCreate: String { BrowserAppLanguage.localized(
        "browser.space.creation.create",
        comment: "Button that creates the new Space.",
    ) }

    static var spaceCreationCancel: String { BrowserAppLanguage.localized(
        "browser.space.creation.cancel",
        comment: "Button that leaves the page without creating a Space.",
    ) }

    static var dockMenuNewSpace: String { BrowserAppLanguage.localized(
        "browser.dock_menu.new_space",
        comment: "Item of the menu on the sidebar's plus button.",
    ) }

    static var dockMenuNewFolder: String { BrowserAppLanguage.localized(
        "browser.dock_menu.new_folder",
        comment: "Item of the menu on the sidebar's plus button.",
    ) }

    static var dockMenuNewSplit: String { BrowserAppLanguage.localized(
        "browser.dock_menu.new_split",
        comment: "Item of the menu on the sidebar's plus button.",
    ) }

    static var dockMenuNewTab: String { BrowserAppLanguage.localized(
        "browser.dock_menu.new_tab",
        comment: "Item of the menu on the sidebar's plus button.",
    ) }
    static var dockMenuShowSmallWindows: String { BrowserAppLanguage.localized(
        "browser.dock_menu.show_small_windows",
        comment: "Dock menu item that brings every small window to the front.",
    ) }
    static var dockMenuCloseSmallWindows: String { BrowserAppLanguage.localized(
        "browser.dock_menu.close_small_windows",
        comment: "Dock menu item that closes every small window.",
    ) }

    static var spaceSetProfileAction: String { BrowserAppLanguage.localized(
        "browser.space.set_profile_action",
        comment: "Space menu submenu that chooses the browser profile for the Space.",
    ) }

    static var spaceCreationNewProfile: String { BrowserAppLanguage.localized(
        "browser.space.creation.new_profile",
        comment: "Profile choice for a new Space that makes a new profile named after the Space.",
    ) }

    static var spaceCreationProfile: String { BrowserAppLanguage.localized(
        "browser.space.creation.profile",
        comment: "Label of the profile choice for a new Space.",
    ) }

    static var spaceEditThemeAction: String { BrowserAppLanguage.localized(
        "browser.space.edit_theme_action",
        comment: "Space menu action that opens the theme editor.",
    ) }

    static var spaceThemeEmpty: String { BrowserAppLanguage.localized(
        "browser.space.theme.empty",
        comment: "Theme editor's pad when the Space has no color.",
    ) }

    static var spaceThemeModeAutomatic: String { BrowserAppLanguage.localized(
        "browser.space.theme.mode_automatic",
        comment: "Theme editor button: follow the system's light or dark mode.",
    ) }

    static var spaceThemeModeLight: String { BrowserAppLanguage.localized(
        "browser.space.theme.mode_light",
        comment: "Theme editor button: always use the light look.",
    ) }

    static var spaceThemeModeDark: String { BrowserAppLanguage.localized(
        "browser.space.theme.mode_dark",
        comment: "Theme editor button: always use the dark look.",
    ) }

    static var spaceThemeAddColor: String { BrowserAppLanguage.localized(
        "browser.space.theme.add_color",
        comment: "Theme editor button that adds a color.",
    ) }

    static var spaceThemeRemoveColor: String { BrowserAppLanguage.localized(
        "browser.space.theme.remove_color",
        comment: "Theme editor button that removes a color.",
    ) }

    static var spaceThemeNextPage: String { BrowserAppLanguage.localized(
        "browser.space.theme.next_page",
        comment: "Theme editor button that shows the next page of colors.",
    ) }

    static var spaceThemePreviousPage: String { BrowserAppLanguage.localized(
        "browser.space.theme.previous_page",
        comment: "Theme editor button that shows the previous page of colors.",
    ) }

    static var spaceThemeIntensity: String { BrowserAppLanguage.localized(
        "browser.space.theme.intensity",
        comment: "Theme editor slider label: how strongly the colors cover the window.",
    ) }

    static var spaceThemeCycleTexture: String { BrowserAppLanguage.localized(
        "browser.space.theme.cycle_texture",
        comment: "Theme editor dial tooltip.",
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
    static var spaceThemeSetColor: String { BrowserAppLanguage.localized(
        "browser.space.theme.set_color",
        comment: "Theme editor swatch button label.",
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

    static var menuClosePictureInPicture: String { BrowserAppLanguage.localized(
        "browser.menu.close_picture_in_picture",
        comment: "Command that brings the page's video back from its floating window.",
    ) }

    static var menuOpenPictureInPicture: String { BrowserAppLanguage.localized(
        "browser.menu.open_picture_in_picture",
        comment: "Command that moves the page's video to a floating window, or back.",
    ) }

    static var sidebarDragToAddFavorites: String { BrowserAppLanguage.localized(
        "browser.sidebar.drag_to_add_favorites",
        comment: "Shown where a dragged tab can become the first Favorite.",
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

    /// The Spaces menu says Edit Theme…; a Space's own menu says Edit Theme Color….
    static var menuEditTheme: String { BrowserAppLanguage.localized(
        "browser.menu.edit_theme",
        comment: "Spaces menu item that edits the shown Space's theme.",
    ) }

    static var libraryMoreActions: String { BrowserAppLanguage.localized(
        "browser.library.more_actions",
        comment: "Accessibility label of the … button on a Space's card in the Library.",
    ) }
    static var libraryMedia: String { BrowserAppLanguage.localized(
        "browser.library.media",
        comment: "Library section with pictures.",
    ) }

    static var libraryDownloads: String { BrowserAppLanguage.localized(
        "browser.library.downloads",
        comment: "Library section with downloads.",
    ) }

    static var librarySpaces: String { BrowserAppLanguage.localized(
        "browser.library.spaces",
        comment: "Library section with all Spaces.",
    ) }

    static var libraryArchive: String { BrowserAppLanguage.localized(
        "browser.library.archive",
        comment: "Library section with archived tabs.",
    ) }

    static var libraryMobile: String { BrowserAppLanguage.localized(
        "browser.library.mobile",
        comment: "Library section with the tabs open on the account's phones and tablets.",
    ) }

    static var libraryEmptyMobile: String { BrowserAppLanguage.localized(
        "browser.library.empty_mobile",
        comment: "Detail of the empty Mobile section of the Library.",
    ) }

    static var smallWindowProfileTitle: String { BrowserAppLanguage.localized(
        "browser.small_window.profile",
        comment: "Small window's profile button: its menu moves the page to another profile.",
    ) }

    static var smallWindowProfileMenuTitle: String { BrowserAppLanguage.localized(
        "browser.small_window.profile_menu",
        comment: "Header of the small window's profile menu, over the profiles the page can move to.",
    ) }

    static var smallWindowProfileChangeMessage: String { BrowserAppLanguage.localized(
        "browser.small_window.profile_change_message",
        comment: "Why the small window's page may look different after it moves to another profile.",
    ) }

    static var tabShowHoverPreviewAction: String { BrowserAppLanguage.localized(
        "browser.tab.show_hover_preview",
        comment: "Tab menu item, checked while the tab's site shows its preview on hover: unread mail or recent pages.",
    ) }

    static var siteSettingSidebarPreview: String { BrowserAppLanguage.localized(
        "browser.site_setting.sidebar_preview",
        comment: "Site setting: whether the site's pinned tabs show their preview on hover.",
    ) }

    static var pinnedTabEditPageAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab.edit_page",
        comment: "Pinned tab submenu.",
    ) }
    static var tabRemovePinAction: String { BrowserAppLanguage.localized(
        "browser.tab.remove_pin",
        comment: "Pinned tab menu item.",
    ) }
    static var menuAllowJavaScriptFromAppleEvents: String { BrowserAppLanguage.localized(
        "browser.menu.allow_javascript_from_apple_events",
        comment: "Developer menu item.",
    ) }
    static var scriptJavaScriptTurnedOff: String { BrowserAppLanguage.localized(
        "browser.script.javascript_turned_off",
        comment: "Error for a script that runs JavaScript while the setting is off.",
    ) }
    static var menuTurnOnDeveloperMode: String { BrowserAppLanguage.localized(
        "browser.menu.developer_mode_on",
        comment: "Developer menu item.",
    ) }
    static var menuTurnOffDeveloperMode: String { BrowserAppLanguage.localized(
        "browser.menu.developer_mode_off",
        comment: "Developer menu item.",
    ) }
    static var settingsProfileAdBlocker: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.ad_blocker",
        comment: "Settings, Profiles: the pop-up that keeps one ad blocker in a profile.",
    ) }
    static var settingsProfileAdBlockerBuiltIn: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.ad_blocker.built_in",
        comment: "Settings, Profiles, Ad Blocker: the browser's own blocker.",
    ) }
    static var settingsProfileAdBlockerNone: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.ad_blocker.none",
        comment: "Settings, Profiles, Ad Blocker: no blocker in this profile.",
    ) }
    static var settingsProfileAdBlockerSeveral: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.ad_blocker.several",
        comment: "Settings, Profiles: shown when more than one ad blocker runs in a profile.",
    ) }
    static var developerFormatJSON: String { BrowserAppLanguage.localized(
        "browser.developer.format_json",
        comment: "Site control center menu item that shows JSON documents of a site in Developer Mode as a tree.",
    ) }
    static var developerReloadOptions: String { BrowserAppLanguage.localized(
        "browser.developer.reload_options",
        comment: "Tooltip of the reload options button.",
    ) }
    static var developerReload: String { BrowserAppLanguage.localized(
        "browser.developer.reload",
        comment: "Reload option.",
    ) }
    static var developerReloadIgnoreCache: String { BrowserAppLanguage.localized(
        "browser.developer.reload_ignore_cache",
        comment: "Reload option.",
    ) }
    static var blankWindowTabsTitle: String { BrowserAppLanguage.localized(
        "browser.sidebar.blank_window_tabs",
        comment: "Title above a blank window's tabs.",
    ) }
    static var captureToastCopied: String { BrowserAppLanguage.localized(
        "browser.capture.toast_copied",
        comment: "Note after a capture.",
    ) }
    static var copiedCurrentURLToast: String { BrowserAppLanguage.localized(
        "browser.toast.copied_current_url",
        comment: "Note at the page's top right after Copy URL from the menu or its shortcut.",
    ) }
    static var toastUndo: String { BrowserAppLanguage.localized(
        "browser.toast.undo",
        comment: "Button in a note that undoes the action.",
    ) }
    static var toastGoToSpace: String { BrowserAppLanguage.localized(
        "browser.toast.go_to_space",
        comment: "Button in the Move to note that shows the Space.",
    ) }
    static var openedInBackgroundToast: String { BrowserAppLanguage.localized(
        "browser.toast.opened_in_background",
        comment: "Note after a link opened a tab without showing it.",
    ) }
    static var toastShowTab: String { BrowserAppLanguage.localized(
        "browser.toast.show_tab",
        comment: "Button in the background tab note that shows the tab.",
    ) }
    static var toastEditShortcut: String { BrowserAppLanguage.localized(
        "browser.toast.edit_shortcut",
        comment: "Button in the note about a shortcut the page took that opens Settings ▸ Shortcuts.",
    ) }
    static var captureToastSave: String { BrowserAppLanguage.localized(
        "browser.capture.toast_save",
        comment: "Button that saves a capture.",
    ) }
    static var fullScreenExitNote: String { BrowserAppLanguage.localized(
        "browser.fullscreen.exit_note",
        comment: "Note shown on entering a full screen window.",
    ) }
    static var captureToastHintLeading: String { BrowserAppLanguage.localized(
        "browser.capture.toast_hint_leading",
        comment: "Text before the keys.",
    ) }
    static var captureToastHintTrailing: String { BrowserAppLanguage.localized(
        "browser.capture.toast_hint_trailing",
        comment: "Text after the keys.",
    ) }
    static var captureAreaHint: String { BrowserAppLanguage.localized(
        "browser.capture.area_hint",
        comment: "Note at the bottom of the page while the user picks what to capture.",
    ) }
    static var captureCardSendTo: String { BrowserAppLanguage.localized(
        "browser.capture.card.send_to",
        comment: "Placeholder of the field that filters the capture card's menu.",
    ) }
    static var captureCardAccessibilityLabel: String { BrowserAppLanguage.localized(
        "browser.capture.card.accessibility",
        comment: "VoiceOver name of the card shown after a capture.",
    ) }
    static var captureCardSaveToLibrary: String { BrowserAppLanguage.localized(
        "browser.capture.card.save_to_library",
        comment: "Capture card item that saves the capture to the Library.",
    ) }
    static var captureCardSavedToLibrary: String { BrowserAppLanguage.localized(
        "browser.capture.card.saved_to_library",
        comment: "Capture card item once the capture is in the Library; choosing it removes it again.",
    ) }
    static var captureCardCopy: String { BrowserAppLanguage.localized(
        "browser.capture.card.copy",
        comment: "Capture card item.",
    ) }
    static var captureCardSave: String { BrowserAppLanguage.localized(
        "browser.capture.card.save",
        comment: "Capture card item that saves the picture to a file.",
    ) }
    static var captureCardSendMessage: String { BrowserAppLanguage.localized(
        "browser.capture.card.send_message",
        comment: "Capture card item that sends the picture in Messages.",
    ) }
    static var captureCardEdit: String { BrowserAppLanguage.localized(
        "browser.capture.card.edit",
        comment: "Capture card item that opens the picture in Preview to mark it up.",
    ) }
    static var captureCardRetake: String { BrowserAppLanguage.localized(
        "browser.capture.card.retake",
        comment: "Capture card item that outlines a new part of the page.",
    ) }
    static var captureCardNewEasel: String { BrowserAppLanguage.localized(
        "browser.capture.card.new_easel",
        comment: "Capture card item that starts an Easel with the picture.",
    ) }
    static var captureFileName: String { BrowserAppLanguage.localized(
        "browser.capture.file_name",
        comment: "Default name of a saved capture.",
    ) }
    static var settingsIconTab: String { BrowserAppLanguage.localized(
        "browser.settings.icon_tab",
        comment: "Settings pane for the Dock icon.",
    ) }
    static var appIconStandard: String { BrowserAppLanguage.localized(
        "browser.app_icon.standard",
        comment: "App icon name.",
    ) }
    static var appIconNeon: String { BrowserAppLanguage.localized("browser.app_icon.neon", comment: "App icon name.") }
    static var appIconCandy: String { BrowserAppLanguage.localized("browser.app_icon.candy", comment: "App icon name.")
    }

    static var appIconHologram: String { BrowserAppLanguage.localized(
        "browser.app_icon.hologram",
        comment: "App icon name.",
    ) }
    static var appIconSunset: String {
        BrowserAppLanguage.localized("browser.app_icon.sunset", comment: "App icon name.")
    }

    static var appIconSticker: String { BrowserAppLanguage.localized(
        "browser.app_icon.sticker",
        comment: "App icon name.",
    ) }
    static var appIconMonochrome: String { BrowserAppLanguage.localized(
        "browser.app_icon.monochrome",
        comment: "App icon name.",
    ) }
    static var appIconHologramMonochrome: String { BrowserAppLanguage.localized(
        "browser.app_icon.hologram_monochrome",
        comment: "App icon name.",
    ) }
    static var settingsRecentPagesPreviews: String { BrowserAppLanguage.localized(
        "browser.settings.recent_pages_previews",
        comment: "Settings toggle for hover previews on some sites.",
    ) }
    static var captureInPortraitMode: String { BrowserAppLanguage.localized(
        "browser.capture.portrait",
        comment: "Menu item and button.",
    ) }
    static var portraitWallpaper: String { BrowserAppLanguage.localized(
        "browser.capture.portrait.wallpaper",
        comment: "Portrait Mode button: the desktop picture behind the page.",
    ) }
    static var portraitWallpaperHelp: String { BrowserAppLanguage.localized(
        "browser.capture.portrait.wallpaper_help",
        comment: "Tooltip of Portrait Mode's Wallpaper button.",
    ) }
    static var portraitSiteColor: String { BrowserAppLanguage.localized(
        "browser.capture.portrait.site_color",
        comment: "Portrait Mode button: the site's color behind the page.",
    ) }
    static var portraitSiteColorHelp: String { BrowserAppLanguage.localized(
        "browser.capture.portrait.site_color_help",
        comment: "Tooltip of Portrait Mode's Site Color button.",
    ) }
    static var portraitWatermark: String { BrowserAppLanguage.localized(
        "browser.capture.portrait.watermark",
        comment: "Portrait Mode toggle: a small OpenArc mark in the picture's corner.",
    ) }
    static var portraitWatermarkHelp: String { BrowserAppLanguage.localized(
        "browser.capture.portrait.watermark_help",
        comment: "Tooltip of Portrait Mode's Watermark toggle.",
    ) }
    static var liveFoldersMenu: String { BrowserAppLanguage.localized(
        "browser.live_folders.menu",
        comment: "Space submenu.",
    ) }
    static var liveFolderGitHubTitle: String { BrowserAppLanguage.localized(
        "browser.live_folders.github",
        comment: "GitHub live folder's name.",
    ) }
    static var siteSettingDeveloperMode: String { BrowserAppLanguage.localized(
        "browser.site_setting.developer_mode",
        comment: "Site setting.",
    ) }
    static var siteSettingOn: String { BrowserAppLanguage.localized(
        "browser.site_setting.on",
        comment: "Site setting's state.",
    ) }
    static var siteSettingOff: String { BrowserAppLanguage.localized(
        "browser.site_setting.off",
        comment: "Site setting's state.",
    ) }
    static var siteSettingTurnOn: String { BrowserAppLanguage.localized(
        "browser.site_setting.turn_on",
        comment: "Site setting's menu item.",
    ) }
    static var siteSettingTurnOff: String { BrowserAppLanguage.localized(
        "browser.site_setting.turn_off",
        comment: "Site setting's menu item.",
    ) }
    static var settingsSoundEffects: String { BrowserAppLanguage.localized(
        "browser.settings.sound_effects",
        comment: "Settings toggle.",
    ) }
    static var cardSaveTitle: String { BrowserAppLanguage.localized("browser.card.save_title", comment: "Prompt.") }
    static var cardFillTitle: String { BrowserAppLanguage.localized("browser.card.fill_title", comment: "Prompt.") }
    static var cardFillDetail: String { BrowserAppLanguage.localized(
        "browser.card.fill_detail",
        comment: "Prompt's detail.",
    ) }
    static var cardFillReason: String { BrowserAppLanguage.localized(
        "browser.card.fill_reason",
        comment: "System authentication dialog.",
    ) }
    static var settingsCards: String { BrowserAppLanguage.localized(
        "browser.settings.cards",
        comment: "Settings section.",
    ) }
    static var cardNoneSaved: String { BrowserAppLanguage.localized(
        "browser.card.none_saved",
        comment: "Settings, empty list.",
    ) }
    static var pinnedTabFolderCopyAllLinksAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.copy_all_links",
        comment: "Folder context menu item; copies the address of every tab in the folder, one per line.",
    ) }

    static var pinnedTabFolderCopyAllLinksAsMarkdownAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.copy_all_links_markdown",
        comment: "Folder menu title, shown with Option held, that copies the folder's links as a Markdown list.",
    ) }
    static var pinnedTabFolderNewNestedAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.new_nested",
        comment: "Folder menu.",
    ) }
    static var pinnedTabFolderTurnIntoSpaceAction: String { BrowserAppLanguage.localized(
        "browser.pinned_tab_folder.turn_into_space",
        comment: "Folder menu. The folder's name.",
    ) }
    static var menuGettingStarted: String { BrowserAppLanguage.localized(
        "browser.menu.getting_started",
        comment: "Help menu.",
    ) }
    static var menuTroubleshooting: String { BrowserAppLanguage.localized(
        "browser.menu.troubleshooting",
        comment: "Help menu.",
    ) }
    static var menuRecordTrace: String {
        BrowserAppLanguage.localized("browser.menu.record_trace", comment: "Help menu.")
    }

    static var menuTaskManager: String {
        BrowserAppLanguage.localized("browser.menu.task_manager", comment: "Help menu.")
    }

    static var menuRestoreData: String {
        BrowserAppLanguage.localized("browser.menu.restore_data", comment: "Help menu.")
    }

    static var restoreDataRestore: String { BrowserAppLanguage.localized(
        "browser.restore_data.restore",
        comment: "Button.",
    ) }
    static var restoreDataRestart: String { BrowserAppLanguage.localized(
        "browser.restore_data.restart",
        comment: "Button.",
    ) }
    static var restoreDataNone: String { BrowserAppLanguage.localized(
        "browser.restore_data.none",
        comment: "No copies yet.",
    ) }
    static var restoreDataNote: String { BrowserAppLanguage.localized(
        "browser.restore_data.note",
        comment: "Window's note.",
    ) }
    static var restoreDataConfirm: String { BrowserAppLanguage.localized(
        "browser.restore_data.confirm",
        comment: "Alert. The copy's date.",
    ) }
    static var restoreDataConfirmDetail: String { BrowserAppLanguage.localized(
        "browser.restore_data.confirm_detail",
        comment: "Alert.",
    ) }
    static var settingsMailPreviews: String { BrowserAppLanguage.localized(
        "browser.settings.mail_previews",
        comment: "Settings toggle.",
    ) }
    static var mailPreviewLoading: String { BrowserAppLanguage.localized(
        "browser.mail_preview.loading",
        comment: "Preview row.",
    ) }
    static var mailPreviewSignIn: String { BrowserAppLanguage.localized(
        "browser.mail_preview.sign_in",
        comment: "Preview row.",
    ) }
    static var mailPreviewEmpty: String { BrowserAppLanguage.localized(
        "browser.mail_preview.empty",
        comment: "Preview row.",
    ) }
    /// "Translate to Deutsch": the person's language, named in that language.
    static var translateTo: String { BrowserAppLanguage.localized(
        "browser.context.translate_to",
        comment: "Button and menu item.",
    ) }
    static var mailPreviewSignInOutlook: String { BrowserAppLanguage.localized(
        "browser.mail_preview.sign_in_outlook",
        comment: "Preview row.",
    ) }
    static var calendarNow: String { BrowserAppLanguage.localized(
        "browser.calendar.now",
        comment: "Sidebar row caption.",
    ) }
    /// "in 12 min".
    static var calendarInMinutes: String { BrowserAppLanguage.localized(
        "browser.calendar.in_minutes",
        comment: "Sidebar row caption.",
    ) }
    static var calendarJoin: String { BrowserAppLanguage.localized(
        "browser.calendar.join",
        comment: "Sidebar row button.",
    ) }
    static var calendarJoinMeeting: String { BrowserAppLanguage.localized(
        "browser.calendar.join_meeting",
        comment: "Command.",
    ) }
    static var calendarSetFeed: String { BrowserAppLanguage.localized(
        "browser.calendar.set_feed",
        comment: "Tab menu item.",
    ) }
    static var calendarRemoveFeed: String { BrowserAppLanguage.localized(
        "browser.calendar.remove_feed",
        comment: "Tab menu item.",
    ) }
    static var calendarFeedPrompt: String { BrowserAppLanguage.localized(
        "browser.calendar.feed_prompt",
        comment: "Prompt title.",
    ) }
    static var calendarFeedPromptDetail: String { BrowserAppLanguage.localized(
        "browser.calendar.feed_prompt_detail",
        comment: "Prompt text.",
    ) }
    static var calendarNoFeed: String {
        BrowserAppLanguage.localized("browser.calendar.no_feed", comment: "Preview row.")
    }

    static var calendarLoading: String { BrowserAppLanguage.localized(
        "browser.calendar.loading",
        comment: "Preview row.",
    ) }
    static var calendarEmpty: String { BrowserAppLanguage.localized("browser.calendar.empty", comment: "Preview row.") }
    static var calendarFailed: String {
        BrowserAppLanguage.localized("browser.calendar.failed", comment: "Preview row.")
    }

    static var calendarUntitled: String { BrowserAppLanguage.localized(
        "browser.calendar.untitled",
        comment: "A meeting without a title.",
    ) }
    /// "Starts in 5 min".
    static var calendarReminderSoon: String { BrowserAppLanguage.localized(
        "browser.calendar.reminder_soon",
        comment: "Notification.",
    ) }
    static var calendarReminderNow: String { BrowserAppLanguage.localized(
        "browser.calendar.reminder_now",
        comment: "Notification.",
    ) }
    static var settingsCalendarPreviews: String { BrowserAppLanguage.localized(
        "browser.settings.calendar_previews",
        comment: "Settings toggle.",
    ) }
    static var settingsMeetingReminder: String { BrowserAppLanguage.localized(
        "browser.settings.meeting_reminder",
        comment: "Settings.",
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
    static var translationAvailable: String { BrowserAppLanguage.localized(
        "browser.translate.available",
        comment: "Sidebar translation offer.",
    ) }
    static var translateShowOriginal: String { BrowserAppLanguage.localized(
        "browser.translate.show_original",
        comment: "Button and menu item.",
    ) }
    static var translateTranslating: String { BrowserAppLanguage.localized(
        "browser.translate.translating",
        comment: "Button tooltip.",
    ) }
    static var translateNeverSite: String { BrowserAppLanguage.localized(
        "browser.translate.never_site",
        comment: "Menu item.",
    ) }
    /// "Never Translate German".
    static var translateNeverLanguage: String { BrowserAppLanguage.localized(
        "browser.translate.never_language",
        comment: "Menu item.",
    ) }
    /// "Always Translate German".
    static var translateAlwaysLanguage: String { BrowserAppLanguage.localized(
        "browser.translate.always_language",
        comment: "Menu item.",
    ) }
    static var settingsTranslationChoicesDetail: String { BrowserAppLanguage.localized(
        "browser.settings.translation_choices.detail",
        comment: "Settings row.",
    ) }
    static var settingsTranslationChoicesReset: String { BrowserAppLanguage.localized(
        "browser.settings.translation_choices.reset",
        comment: "Settings button.",
    ) }
    static var taskManagerTask: String { BrowserAppLanguage.localized("browser.task_manager.task", comment: "Column.") }
    static var taskManagerMemory: String { BrowserAppLanguage.localized(
        "browser.task_manager.memory",
        comment: "Column.",
    ) }
    static var taskManagerCPU: String { BrowserAppLanguage.localized("browser.task_manager.cpu", comment: "Column.") }
    static var taskManagerProcessID: String { BrowserAppLanguage.localized(
        "browser.task_manager.process_id",
        comment: "Column.",
    ) }
    static var taskManagerEndProcess: String { BrowserAppLanguage.localized(
        "browser.task_manager.end_process",
        comment: "Button.",
    ) }
    static var taskManagerBrowser: String { BrowserAppLanguage.localized(
        "browser.task_manager.browser",
        comment: "The app's own row.",
    ) }
    static var traceDuration: String { BrowserAppLanguage.localized(
        "browser.trace.duration",
        comment: "Record Trace window.",
    ) }
    static var traceIssue: String {
        BrowserAppLanguage.localized("browser.trace.issue", comment: "Record Trace window.")
    }

    static var traceStart: String {
        BrowserAppLanguage.localized("browser.trace.start", comment: "Record Trace window.")
    }

    static var traceRecording: String { BrowserAppLanguage.localized(
        "browser.trace.recording",
        comment: "Record Trace window.",
    ) }
    static var traceNote: String { BrowserAppLanguage.localized("browser.trace.note", comment: "Record Trace window.") }
    static var traceSeconds: String { BrowserAppLanguage.localized(
        "browser.trace.seconds",
        comment: "Record Trace window: 15 seconds.",
    ) }
    static var javaScriptDialogCancel: String { BrowserAppLanguage.localized(
        "browser.js_dialog.cancel",
        comment: "A page's alert.",
    ) }
    static var addressSaveTitle: String {
        BrowserAppLanguage.localized("browser.address.save_title", comment: "Prompt.")
    }

    static var addressFillTitle: String {
        BrowserAppLanguage.localized("browser.address.fill_title", comment: "Prompt.")
    }

    static var addressFillDetail: String { BrowserAppLanguage.localized(
        "browser.address.fill_detail",
        comment: "Prompt's detail.",
    ) }
    static var settingsAddresses: String { BrowserAppLanguage.localized(
        "browser.settings.addresses",
        comment: "Settings section.",
    ) }
    static var addressNoneSaved: String { BrowserAppLanguage.localized(
        "browser.address.none_saved",
        comment: "Settings, empty list.",
    ) }
    static var passwordSaveTitle: String { BrowserAppLanguage.localized(
        "browser.password.save_title",
        comment: "Prompt; the site.",
    ) }
    static var passwordUpdateTitle: String { BrowserAppLanguage.localized(
        "browser.password.update_title",
        comment: "Prompt; the site.",
    ) }
    static var passwordFillTitle: String { BrowserAppLanguage.localized(
        "browser.password.fill_title",
        comment: "Prompt; the site.",
    ) }
    static var passwordFillDetail: String { BrowserAppLanguage.localized(
        "browser.password.fill_detail",
        comment: "Prompt's detail.",
    ) }
    static var passwordNoUsername: String { BrowserAppLanguage.localized(
        "browser.password.no_username",
        comment: "A sign-in with no username.",
    ) }
    static var passwordSave: String { BrowserAppLanguage.localized("browser.password.save", comment: "Button.") }
    static var passwordUpdate: String { BrowserAppLanguage.localized("browser.password.update", comment: "Button.") }
    static var passwordNotNow: String { BrowserAppLanguage.localized("browser.password.not_now", comment: "Button.") }
    static var passwordNever: String { BrowserAppLanguage.localized("browser.password.never", comment: "Button.") }
    static var passwordDelete: String { BrowserAppLanguage.localized(
        "browser.password.delete",
        comment: "Button in Settings.",
    ) }
    static var passwordCopy: String { BrowserAppLanguage.localized(
        "browser.password.copy",
        comment: "Button in Settings.",
    ) }
    static var passwordNoneSaved: String { BrowserAppLanguage.localized(
        "browser.password.none_saved",
        comment: "Settings, empty list.",
    ) }
    static var passwordEdit: String { BrowserAppLanguage.localized(
        "browser.password.edit",
        comment: "Button in Settings.",
    ) }
    static var passwordEditTitle: String { BrowserAppLanguage.localized(
        "browser.password.edit_title",
        comment: "Settings: title of the sheet that edits a saved password. %@ is the site.",
    ) }
    static var passwordCopyReason: String { BrowserAppLanguage.localized(
        "browser.password.copy_reason",
        comment: "Touch ID prompt before copying a saved password. %@ is the site.",
    ) }
    static var passwordEditReason: String { BrowserAppLanguage.localized(
        "browser.password.edit_reason",
        comment: "Touch ID prompt before showing a saved password to edit. %@ is the site.",
    ) }
    static var passwordUsername: String { BrowserAppLanguage.localized(
        "browser.password.username",
        comment: "Field label in Settings.",
    ) }
    static var passwordPassword: String { BrowserAppLanguage.localized(
        "browser.password.password",
        comment: "Field label in Settings.",
    ) }
    static var passwordShow: String { BrowserAppLanguage.localized(
        "browser.password.show",
        comment: "Settings: shows a password field's text.",
    ) }
    static var passwordUsernameTaken: String { BrowserAppLanguage.localized(
        "browser.password.username_taken",
        comment: "Settings: an edited password's username is already saved for the site.",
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
    static var menuHideSidebar: String { BrowserAppLanguage.localized(
        "browser.menu.hide_sidebar",
        comment: "View menu item.",
    ) }
    static var menuShowSidebar: String { BrowserAppLanguage.localized(
        "browser.menu.show_sidebar",
        comment: "View menu item.",
    ) }
    static var menuCloseLibrary: String { BrowserAppLanguage.localized(
        "browser.menu.close_library",
        comment: "Window menu item.",
    ) }
    static var menuManageExtensions: String { BrowserAppLanguage.localized(
        "browser.menu.manage_extensions",
        comment: "Extensions menu item.",
    ) }
    static var menuImportFromBrowser: String { BrowserAppLanguage.localized(
        "browser.menu.import_from_browser",
        comment: "App menu item.",
    ) }
    static var menuBlankWindow: String { BrowserAppLanguage.localized(
        "browser.menu.blank_window",
        comment: "File menu item.",
    ) }
    static var menuNewProfile: String { BrowserAppLanguage.localized(
        "browser.menu.new_profile",
        comment: "File menu item.",
    ) }
    static var spaceMenuNewProfile: String { BrowserAppLanguage.localized(
        "browser.space.menu_new_profile",
        comment: "Space menu › Set Profile item that makes a profile for the Space.",
    ) }
    static var menuDelete: String { BrowserAppLanguage.localized("browser.menu.delete", comment: "Edit menu item.") }
    static var menuSpellingAndGrammar: String { BrowserAppLanguage.localized(
        "browser.menu.spelling",
        comment: "Edit submenu.",
    ) }
    static var menuShowSpelling: String { BrowserAppLanguage.localized(
        "browser.menu.show_spelling",
        comment: "Spelling menu item.",
    ) }
    static var menuCheckDocument: String { BrowserAppLanguage.localized(
        "browser.menu.check_document",
        comment: "Spelling menu item.",
    ) }
    static var menuCheckSpellingWhileTyping: String { BrowserAppLanguage.localized(
        "browser.menu.check_while_typing",
        comment: "Spelling menu item.",
    ) }
    static var menuCheckGrammar: String { BrowserAppLanguage.localized(
        "browser.menu.check_grammar",
        comment: "Spelling menu item.",
    ) }
    static var menuCorrectSpelling: String { BrowserAppLanguage.localized(
        "browser.menu.correct_spelling",
        comment: "Spelling menu item.",
    ) }
    static var menuSubstitutions: String { BrowserAppLanguage.localized(
        "browser.menu.substitutions",
        comment: "Edit submenu.",
    ) }
    static var menuShowSubstitutions: String { BrowserAppLanguage.localized(
        "browser.menu.show_substitutions",
        comment: "Substitutions menu item.",
    ) }
    static var menuSmartCopyPaste: String { BrowserAppLanguage.localized(
        "browser.menu.smart_copy_paste",
        comment: "Substitutions menu item.",
    ) }
    static var menuSmartQuotes: String { BrowserAppLanguage.localized(
        "browser.menu.smart_quotes",
        comment: "Substitutions menu item.",
    ) }
    static var menuSmartDashes: String { BrowserAppLanguage.localized(
        "browser.menu.smart_dashes",
        comment: "Substitutions menu item.",
    ) }
    static var menuSmartLinks: String { BrowserAppLanguage.localized(
        "browser.menu.smart_links",
        comment: "Substitutions menu item.",
    ) }
    static var menuDataDetectors: String { BrowserAppLanguage.localized(
        "browser.menu.data_detectors",
        comment: "Substitutions menu item.",
    ) }
    static var menuTextReplacement: String { BrowserAppLanguage.localized(
        "browser.menu.text_replacement",
        comment: "Substitutions menu item.",
    ) }
    static var menuTransformations: String { BrowserAppLanguage.localized(
        "browser.menu.transformations",
        comment: "Edit submenu.",
    ) }
    static var menuMakeUpperCase: String { BrowserAppLanguage.localized(
        "browser.menu.upper_case",
        comment: "Transformations menu item.",
    ) }
    static var menuMakeLowerCase: String { BrowserAppLanguage.localized(
        "browser.menu.lower_case",
        comment: "Transformations menu item.",
    ) }
    static var menuCapitalize: String { BrowserAppLanguage.localized(
        "browser.menu.capitalize",
        comment: "Transformations menu item.",
    ) }
    static var menuSpeech: String { BrowserAppLanguage.localized("browser.menu.speech", comment: "Edit submenu.") }
    static var menuStartSpeaking: String { BrowserAppLanguage.localized(
        "browser.menu.start_speaking",
        comment: "Speech menu item.",
    ) }
    static var menuStopSpeaking: String { BrowserAppLanguage.localized(
        "browser.menu.stop_speaking",
        comment: "Speech menu item.",
    ) }
    static var menuFormat: String { BrowserAppLanguage.localized("browser.menu.format", comment: "Edit submenu.") }
    static var menuFont: String { BrowserAppLanguage.localized("browser.menu.font", comment: "Format submenu.") }
    static var menuBold: String { BrowserAppLanguage.localized("browser.menu.bold", comment: "Font menu item.") }
    static var menuItalic: String { BrowserAppLanguage.localized("browser.menu.italic", comment: "Font menu item.") }
    static var menuUnderline: String {
        BrowserAppLanguage.localized("browser.menu.underline", comment: "Font menu item.")
    }

    static var menuAppearance: String {
        BrowserAppLanguage.localized("browser.menu.appearance", comment: "View submenu.")
    }

    static var menuCollapsePinnedTabs: String { BrowserAppLanguage.localized(
        "browser.menu.collapse_pinned",
        comment: "View menu item.",
    ) }
    static var menuExpandPinnedTabs: String { BrowserAppLanguage.localized(
        "browser.menu.expand_pinned",
        comment: "View menu item.",
    ) }
    static var menuCast: String { BrowserAppLanguage.localized("browser.menu.cast", comment: "View menu item.") }
    static var menuDeveloper: String { BrowserAppLanguage.localized("browser.menu.developer", comment: "View submenu.")
    }

    static var devToolsDockRight: String { BrowserAppLanguage.localized(
        "browser.devtools.dock_right", comment: "Docked Developer Tools edge menu: put them at the page's right.",
    ) }
    static var devToolsDockBottom: String { BrowserAppLanguage.localized(
        "browser.devtools.dock_bottom", comment: "Docked Developer Tools edge menu: put them below the page.",
    ) }
    static var devToolsDockBack: String { BrowserAppLanguage.localized(
        "browser.devtools.dock_back",
        comment: "View › Developer item, shown while Developer Tools open in a window of their own.",
    ) }
    static var devToolsUndock: String { BrowserAppLanguage.localized(
        "browser.devtools.undock", comment: "Docked Developer Tools edge menu: move them into a window of their own.",
    ) }
    static var devToolsDockLeft: String { BrowserAppLanguage.localized(
        "browser.devtools.dock_left", comment: "Docked Developer Tools edge menu: put them at the page's left.",
    ) }
    static var menuNetworkInspector: String { BrowserAppLanguage.localized(
        "browser.menu.network_inspector",
        comment: "Developer menu item.",
    ) }
    static var menuRenameSpace: String { BrowserAppLanguage.localized(
        "browser.menu.rename_space",
        comment: "Spaces menu item.",
    ) }
    static var menuChangeProfile: String { BrowserAppLanguage.localized(
        "browser.menu.change_profile",
        comment: "Spaces submenu.",
    ) }
    static var menuArchive: String { BrowserAppLanguage.localized("browser.menu.archive", comment: "Menu bar title.") }
    static var menuExtensions: String { BrowserAppLanguage.localized(
        "browser.menu.extensions",
        comment: "Menu bar title.",
    ) }
    static var menuStayOnTop: String { BrowserAppLanguage.localized(
        "browser.menu.stay_on_top",
        comment: "Window menu item.",
    ) }
    static var menuViewMedia: String { BrowserAppLanguage.localized(
        "browser.menu.view_media",
        comment: "Window menu item.",
    ) }
    static var menuHelp: String { BrowserAppLanguage.localized("browser.menu.help", comment: "Menu bar title.") }
    static var menuKeyboardShortcuts: String { BrowserAppLanguage.localized(
        "browser.menu.keyboard_shortcuts",
        comment: "Help menu item.",
    ) }
    static var menuContactTeam: String { BrowserAppLanguage.localized(
        "browser.menu.contact_team",
        comment: "Help menu item.",
    ) }
    static var menuPrivacyPolicy: String { BrowserAppLanguage.localized(
        "browser.menu.privacy_policy",
        comment: "Help menu item.",
    ) }
    static var menuTermsOfUse: String { BrowserAppLanguage.localized(
        "browser.menu.terms_of_use",
        comment: "Help menu item.",
    ) }
    static var menuReportIssue: String { BrowserAppLanguage.localized(
        "browser.menu.report_issue",
        comment: "Help menu item.",
    ) }
    static var menuRevealData: String { BrowserAppLanguage.localized(
        "browser.menu.reveal_data",
        comment: "Help menu item.",
    ) }
    static var menuCopyInfo: String {
        BrowserAppLanguage.localized("browser.menu.copy_info", comment: "Help menu item.")
    }

    static var libraryBack: String { BrowserAppLanguage.localized(
        "browser.library.back",
        comment: "Button that leaves the Library.",
    ) }

    static var libraryDevice: String { BrowserAppLanguage.localized(
        "browser.library.device",
        comment: "Filter open tabs by mobile device.",
    ) }

    static var libraryFilter: String { BrowserAppLanguage.localized(
        "browser.library.filter",
        comment: "Pop-up button that filters a Library section.",
    ) }

    static var libraryFilterAll: String { BrowserAppLanguage.localized(
        "browser.library.filter_all",
        comment: "Library filter choice that shows everything.",
    ) }

    static var libraryFilterImages: String { BrowserAppLanguage.localized(
        "browser.library.filter_images",
        comment: "Library filter choice for downloaded images.",
    ) }

    static var libraryFilterDocuments: String { BrowserAppLanguage.localized(
        "browser.library.filter_documents",
        comment: "Library filter choice for downloaded documents.",
    ) }

    static var libraryFilterArchives: String { BrowserAppLanguage.localized(
        "browser.library.filter_archives",
        comment: "Library filter choice for downloaded archives.",
    ) }

    static var libraryToday: String { BrowserAppLanguage.localized(
        "browser.library.today",
        comment: "Heading over tabs archived today.",
    ) }

    static var libraryYesterday: String { BrowserAppLanguage.localized(
        "browser.library.yesterday",
        comment: "Heading over tabs archived yesterday.",
    ) }

    static var libraryRevealInFinder: String { BrowserAppLanguage.localized(
        "browser.library.reveal_in_finder",
        comment: "Library row menu item.",
    ) }

    static var libraryEmptyTitle: String { BrowserAppLanguage.localized(
        "browser.library.empty_title",
        comment: "Title of an empty Library section.",
    ) }

    static var libraryEmptyDetail: String { BrowserAppLanguage.localized(
        "browser.library.empty_detail",
        comment: "Detail of an empty Library section.",
    ) }

    static var libraryMediaSourcesTitle: String { BrowserAppLanguage.localized(
        "browser.library.media_sources",
        comment: "Disabled header of the Library button's menu, above the folders Media shows.",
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
    static var libraryCaptureCopyURL: String { BrowserAppLanguage.localized(
        "browser.library.capture.copy_url", comment: "Menu item of a saved capture: copies the address of its page.",
    ) }
    static var libraryCaptureOpenURL: String { BrowserAppLanguage.localized(
        "browser.library.capture.open_url", comment: "Menu item of a saved capture: opens its page in a new tab.",
    ) }
    static var libraryCaptureAirDrop: String { BrowserAppLanguage.localized(
        "browser.library.capture.airdrop", comment: "Menu item of a saved capture: sends the picture with AirDrop.",
    ) }
    static var libraryCaptureSendMessage: String { BrowserAppLanguage.localized(
        "browser.library.capture.send_message", comment: "Menu item of a saved capture: sends the picture in Messages.",
    ) }
    static var libraryCaptureDelete: String { BrowserAppLanguage.localized(
        "browser.library.capture.delete", comment: "Menu item of a saved capture: deletes it after a confirmation.",
    ) }
    static var libraryCaptureDeleteTitle: String { BrowserAppLanguage.localized(
        "browser.library.capture.delete_title", comment: "Title of the alert before a saved capture is deleted.",
    ) }
    static var libraryCaptureDeleteDetail: String { BrowserAppLanguage.localized(
        "browser.library.capture.delete_detail", comment: "Detail of the alert before a saved capture is deleted.",
    ) }
    static var libraryMediaDownloads: String { BrowserAppLanguage.localized(
        "browser.library.media_source.downloads", comment: "Media folder: the download folder.",
    ) }
    static var libraryEmptyMedia: String { BrowserAppLanguage.localized(
        "browser.library.empty_media",
        comment: "Detail of the empty Media section of the Library.",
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

    static var settingsDownloadsTitle: String { BrowserAppLanguage.localized(
        "browser.settings.downloads",
        comment: "Settings section title for downloads.",
    ) }

    static var settingsDownloadLocation: String { BrowserAppLanguage.localized(
        "browser.settings.download_location",
        comment: "Settings row title for the folder that receives downloads.",
    ) }

    static var settingsDownloadLocationChoose: String { BrowserAppLanguage.localized(
        "browser.settings.download_location.choose",
        comment: "Button that picks another folder for downloads.",
    ) }

    static var settingsDownloadLocationReset: String { BrowserAppLanguage.localized(
        "browser.settings.download_location.reset",
        comment: "Button that saves downloads to the Downloads folder again.",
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

    static var menuMoveSidebarLeft: String { BrowserAppLanguage.localized(
        "browser.menu.move_sidebar_left",
        comment: "View menu and command title that moves the sidebar to the left window edge.",
    ) }

    static var splitViewButtonTitle: String { BrowserAppLanguage.localized(
        "browser.split.button",
        comment: "Toolbar button and menu title for Split View.",
    ) }

    static var splitDividerAccessibilityLabel: String { BrowserAppLanguage.localized(
        "browser.split.divider",
        comment: "Accessibility label of the handle that resizes Split View panes.",
    ) }

    static var splitOpenInSplitViewAction: String { BrowserAppLanguage.localized(
        "browser.split.open_in_split_view",
        comment: "Tab context menu action that opens the tab as a new Split View pane.",
    ) }

    static var splitSeparateTabAction: String { BrowserAppLanguage.localized(
        "browser.split.separate_tab",
        comment: "Removes one tab from its Split View.",
    ) }

    static var splitSeparateAllTabsAction: String { BrowserAppLanguage.localized(
        "browser.split.separate_all_tabs",
        comment: "Ends a Split View and keeps its tabs as separate tabs.",
    ) }

    static var splitConvertToVerticalAction: String { BrowserAppLanguage.localized(
        "browser.split.convert_to_vertical",
        comment: "Stacks Split View panes top to bottom.",
    ) }

    static var splitConvertToHorizontalAction: String { BrowserAppLanguage.localized(
        "browser.split.convert_to_horizontal",
        comment: "Places Split View panes side by side.",
    ) }

    static var menuToggleSidebar: String { BrowserAppLanguage.localized(
        "browser.menu.toggle_sidebar",
        comment: "Toggle Sidebar menu item title.",
    ) }

    static var menuClearTemporaryTabs: String { BrowserAppLanguage.localized(
        "browser.menu.clear_temporary_tabs",
        comment: "Clear Temporary Tabs menu item title.",
    ) }

    static var webAppInstallAction: String { BrowserAppLanguage.localized(
        "browser.web_app.install_action",
        comment: "Menu item for installing the current website as a standalone app.",
    ) }

    static var webAppInfoAction: String { BrowserAppLanguage.localized(
        "browser.web_app.info_action",
        comment: "Menu item for showing information about an installed web app.",
    ) }

    static var webAppCopyURLAction: String { BrowserAppLanguage.localized(
        "browser.web_app.copy_url_action",
        comment: "Menu item for copying the current URL from a web app.",
    ) }

    static var webAppOpenInBrowserAction: String { BrowserAppLanguage.localized(
        "browser.web_app.open_in_browser_action",
        comment: "Menu item for opening the current web app page in the main browser.",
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

    static var webAppEditMenu: String { BrowserAppLanguage.localized(
        "browser.web_app.edit_menu",
        comment: "Edit submenu title in a web app's More menu.",
    ) }

    static var webAppCastAction: String { BrowserAppLanguage.localized(
        "browser.web_app.cast_action",
        comment: "Cast menu item in a web app.",
    ) }

    static var webAppMoreAction: String { BrowserAppLanguage.localized(
        "browser.web_app.more_action",
        comment: "Tooltip for the web app More menu.",
    ) }

    static var webAppAlwaysShowToolbarInFullscreen: String { BrowserAppLanguage.localized(
        "browser.web_app.always_show_toolbar_in_fullscreen",
        comment: "View menu item controlling web app toolbar visibility in fullscreen.",
    ) }

    static var webAppAlwaysShowFullURLs: String { BrowserAppLanguage.localized(
        "browser.web_app.always_show_full_urls",
        comment: "View menu item controlling whether a web app displays full URLs.",
    ) }

    static var webAppInstallPromptTitle: String { BrowserAppLanguage.localized(
        "browser.web_app.install_prompt.title",
        comment: "Title of the web app installation prompt.",
    ) }

    static var webAppInstallPromptMessage: String { BrowserAppLanguage.localized(
        "browser.web_app.install_prompt.message",
        comment: "Message of the web app installation prompt.",
    ) }

    static var webAppInstallButton: String { BrowserAppLanguage.localized(
        "browser.web_app.install_prompt.install",
        comment: "Confirmation button in the web app installation prompt.",
    ) }

    static var cancelAction: String { BrowserAppLanguage.localized(
        "browser.action.cancel",
        comment: "Generic cancel button title.",
    ) }

    static var webAppOperationFailedTitle: String { BrowserAppLanguage.localized(
        "browser.web_app.operation_failed.title",
        comment: "Title of an alert shown when a web app operation fails.",
    ) }

    static var webAppUninstallPromptTitle: String { BrowserAppLanguage.localized(
        "browser.web_app.uninstall_prompt.title",
        comment: "Title of the web app uninstall confirmation alert.",
    ) }

    static var webAppUninstallButton: String { BrowserAppLanguage.localized(
        "browser.web_app.uninstall_prompt.uninstall",
        comment: "Confirmation button in the web app uninstall alert.",
    ) }

    static var webAppInfoInstalledWith: String { BrowserAppLanguage.localized(
        "browser.web_app.info.installed_with",
        comment: "Footer in web app information identifying OpenArc.",
    ) }

    static var webAppInfoDoneAction: String { BrowserAppLanguage.localized(
        "browser.web_app.info.done_action",
        comment: "Button closing the web app information alert.",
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

    static var sidebarClearTemporaryTabs: String { BrowserAppLanguage.localized(
        "browser.sidebar.clear_temporary_tabs",
        comment: "Button title for clearing temporary tabs.",
    ) }

    static var sidebarClearTemporaryTabsTooltip: String { BrowserAppLanguage.localized(
        "browser.sidebar.clear_temporary_tabs_tooltip",
        comment: "Tooltip shown for clearing temporary tabs.",
    ) }

    static var tabMoveToNewWindowAction: String { BrowserAppLanguage.localized(
        "browser.tab.move_to_new_window_action",
        comment: "Undo name after tabs were dragged out of the window into a new one.",
    ) }
    static var menuEnterFullScreen: String { BrowserAppLanguage.localized(
        "browser.menu.enter_full_screen",
        comment: "View menu item that puts the window in full screen.",
    ) }
    static var menuExitFullScreen: String { BrowserAppLanguage.localized(
        "browser.menu.exit_full_screen",
        comment: "The View menu's full screen item while the window is in full screen.",
    ) }
    static var menuCloseTab: String { BrowserAppLanguage.localized(
        "browser.menu.close_tab",
        comment: "File menu item for Command-W, which archives the shown tab.",
    ) }
    static var movedPageShowHere: String { BrowserAppLanguage.localized(
        "browser.content.moved_page_show_here",
        comment: "Accessibility label of a faded picture of a page another window shows; a click brings it back.",
    ) }
    static var tabArchiveAction: String { BrowserAppLanguage.localized(
        "browser.tab.archive_action",
        comment: "Context menu title for archiving a tab.",
    ) }

    static var splitTabOptions: String { BrowserAppLanguage.localized(
        "browser.split.tab_options",
        comment: "Heading over the pane menus.",
    ) }
    static var splitAddTab: String { BrowserAppLanguage.localized(
        "browser.split.add_tab",
        comment: "Add another pane to this split.",
    ) }
    static var splitSeparatePane: String { BrowserAppLanguage.localized(
        "browser.split.separate_pane",
        comment: "Take this pane out of the split.",
    ) }
    static var splitCopyMarkdown: String { BrowserAppLanguage.localized(
        "browser.split.copy_markdown",
        comment: "Copy this pane's link as Markdown.",
    ) }
    static var splitRenameAction: String { BrowserAppLanguage.localized(
        "browser.split.rename_action",
        comment: "Split View row menu item and prompt title that names the split.",
    ) }

    static var splitChangeIconAction: String { BrowserAppLanguage.localized(
        "browser.split.change_icon_action",
        comment: "Split View row menu submenu that picks the split's icon.",
    ) }

    static var splitArchiveAction: String { BrowserAppLanguage.localized(
        "browser.split.archive_action",
        comment: "Split View row menu item that archives every pane of the split.",
    ) }

    static var tabMenuMuteAction: String { BrowserAppLanguage.localized(
        "browser.tab.menu_mute_action",
        comment: "Tab row menu item that silences the tab.",
    ) }
    static var tabMenuUnmuteAction: String { BrowserAppLanguage.localized(
        "browser.tab.menu_unmute_action",
        comment: "Tab row menu item that lets a silenced tab play sound again.",
    ) }
    static var tabMuteAction: String { BrowserAppLanguage.localized(
        "browser.tab.mute_action",
        comment: "Context menu title that silences a tab.",
    ) }

    static var sadTabMessage: String { BrowserAppLanguage.localized(
        "browser.sad_tab.message",
        comment: "Shown over a page whose renderer crashed. %@ is the link that reloads it, browser.sad_tab.reload.",
    ) }

    static var sadTabReloadLink: String { BrowserAppLanguage.localized(
        "browser.sad_tab.reload",
        comment: "The link in browser.sad_tab.message that reloads the crashed page.",
    ) }

    static var sadTabErrorCode: String { BrowserAppLanguage.localized(
        "browser.sad_tab.error_code",
        comment: "Below the crash message: Chromium's error code for the crash.",
    ) }

    static var miniPlayerBackToTab: String { BrowserAppLanguage.localized(
        "browser.mini_player.back_to_tab",
        comment: "Tooltip of the mini player's tab icon, which shows the tab playing the media.",
    ) }

    static var miniPlayerPreviousTrack: String { BrowserAppLanguage.localized(
        "browser.mini_player.previous_track",
        comment: "Mini player button that plays the previous track.",
    ) }

    static var miniPlayerNextTrack: String { BrowserAppLanguage.localized(
        "browser.mini_player.next_track",
        comment: "Mini player button that plays the next track.",
    ) }

    static var miniPlayerPlay: String { BrowserAppLanguage.localized(
        "browser.mini_player.play",
        comment: "Mini player button that resumes paused media.",
    ) }

    static var miniPlayerPause: String { BrowserAppLanguage.localized(
        "browser.mini_player.pause",
        comment: "Mini player button that pauses the media.",
    ) }

    static var miniPlayerMuteMicrophone: String { BrowserAppLanguage.localized(
        "browser.mini_player.mute_microphone",
        comment: "Call player button that mutes the call's microphone.",
    ) }

    static var miniPlayerUnmuteMicrophone: String { BrowserAppLanguage.localized(
        "browser.mini_player.unmute_microphone",
        comment: "Call player button that unmutes the call's microphone.",
    ) }

    static var miniPlayerTurnOffCamera: String { BrowserAppLanguage.localized(
        "browser.mini_player.turn_off_camera",
        comment: "Call player button that turns the call's camera off.",
    ) }

    static var miniPlayerTurnOnCamera: String { BrowserAppLanguage.localized(
        "browser.mini_player.turn_on_camera",
        comment: "Call player button that turns the call's camera on.",
    ) }

    static var miniPlayerBackToPictureInPicture: String { BrowserAppLanguage.localized(
        "browser.mini_player.back_to_picture_in_picture",
        comment: "Mini player button that plays the video in the Picture in Picture window again.",
    ) }

    static var miniPlayerClose: String { BrowserAppLanguage.localized(
        "browser.mini_player.close",
        comment: "Mini player button that hides it; the media keeps playing.",
    ) }

    static var pictureInPictureTitle: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.title",
        comment: "Name of the window that holds the controls over a video in Picture in Picture.",
    ) }

    static var pictureInPictureBackToTab: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.back_to_tab",
        comment: "Picture in Picture button, and the site's name above the video, that show the tab playing the video.",
    ) }

    static var pictureInPictureMinimize: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.minimize",
        comment: "Picture in Picture button that closes the window; the video keeps playing behind the tab's mini player.",
    ) }

    static var pictureInPictureClose: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.close",
        comment: "Picture in Picture button that closes the window and pauses the video.",
    ) }

    static var pictureInPictureReplay10: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.replay_10",
        comment: "Picture in Picture button that goes back 10 seconds in the video.",
    ) }

    static var pictureInPictureForward10: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.forward_10",
        comment: "Picture in Picture button that skips 10 seconds ahead in the video.",
    ) }

    static var pictureInPictureSkipAd: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.skip_ad",
        comment: "Picture in Picture button that skips the ad the page plays.",
    ) }

    static var pictureInPictureLeaveCall: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.leave_call",
        comment: "Picture in Picture button that hangs up the call.",
    ) }

    static var pictureInPictureMute: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.mute",
        comment: "Picture in Picture button that silences the video.",
    ) }

    static var pictureInPictureUnmute: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.unmute",
        comment: "Picture in Picture button that lets a silenced video play sound again.",
    ) }

    static var pictureInPictureProgress: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.progress",
        comment: "Accessibility label of the Picture in Picture seek bar.",
    ) }

    static var pictureInPictureLive: String { BrowserAppLanguage.localized(
        "browser.picture_in_picture.live",
        comment: "Shown in place of the time for a live video in Picture in Picture.",
    ) }

    static var miniPlayerVolume: String { BrowserAppLanguage.localized(
        "browser.mini_player.volume",
        comment: "Accessibility label of the mini player's volume slider.",
    ) }

    static var tabUnmuteAction: String { BrowserAppLanguage.localized(
        "browser.tab.unmute_action",
        comment: "Context menu and button title that lets a muted tab play sound again.",
    ) }

    static var tabDuplicateAction: String { BrowserAppLanguage.localized(
        "browser.tab.duplicate_action",
        comment: "Context menu title that opens a copy of the tab below it.",
    ) }

    static var tabMoveToSpaceAction: String { BrowserAppLanguage.localized(
        "browser.tab.move_to_space_action",
        comment: "Context menu submenu title listing the Spaces a tab can move to.",
    ) }

    static var tabArchiveOtherTabsAction: String { BrowserAppLanguage.localized(
        "browser.tab.archive_other_tabs_action",
        comment: "Context menu title for archiving the other temporary tabs of the Space.",
    ) }

    static var tabArchiveTabsAboveAction: String { BrowserAppLanguage.localized(
        "browser.tab.archive_tabs_above_action",
        comment: "Context menu title for archiving the temporary tabs above the current tab.",
    ) }

    static var tabArchiveTabsBelowAction: String { BrowserAppLanguage.localized(
        "browser.tab.archive_tabs_below_action",
        comment: "Context menu title for archiving tabs below the current tab.",
    ) }

    static var tabArchiveTooltip: String { BrowserAppLanguage.localized(
        "browser.tab.archive_tooltip",
        comment: "Tooltip shown for archiving a tab.",
    ) }

    static var tabCloseAction: String { BrowserAppLanguage.localized(
        "browser.tab.close_action",
        comment: "Context menu title for closing a tab.",
    ) }

    static var appTabRemoveFavoriteAction: String { BrowserAppLanguage.localized(
        "browser.app_tab.remove_favorite_action",
        comment: "Context menu title for removing an app tab from favorites.",
    ) }

    static var tabCopyLinkAction: String { BrowserAppLanguage.localized(
        "browser.tab.copy_link_action",
        comment: "Menu item title for copying a tab link.",
    ) }

    static var tabCopyURLAction: String { BrowserAppLanguage.localized(
        "browser.tab.copy_url_action",
        comment: "Tooltip title for copying the current page URL.",
    ) }

    static var siteControlCenterAction: String { BrowserAppLanguage.localized(
        "browser.site_control_center.action",
        comment: "Tooltip title for opening the current site's controls.",
    ) }

    static var menuCaptureArea: String { BrowserAppLanguage.localized(
        "browser.menu.capture_area",
        comment: "File menu and command title that lets the user outline part of the page to copy as an image.",
    ) }

    static var captureAreaAccessibilityLabel: String { BrowserAppLanguage.localized(
        "browser.capture_area.accessibility",
        comment: "Accessibility label of the overlay where the user outlines part of the page to capture.",
    ) }

    static var siteCaptureFullPageAction: String { BrowserAppLanguage.localized(
        "browser.site.capture_full_page",
        comment: "Context menu item for capturing the full current page to the pasteboard.",
    ) }

    static var siteShowAsToolbarAction: String { BrowserAppLanguage.localized(
        "browser.site.show_as_toolbar",
        comment: "Context menu item for showing the URL row as a toolbar.",
    ) }

    static var siteShowInSidebarAction: String { BrowserAppLanguage.localized(
        "browser.site.show_in_sidebar",
        comment: "Context menu item for moving the URL toolbar back into the sidebar.",
    ) }

    static var siteShowFullURLAction: String { BrowserAppLanguage.localized(
        "browser.site.show_full_url",
        comment: "Context menu item for showing the full URL in the URL toolbar.",
    ) }

    static var siteHideFullURLAction: String { BrowserAppLanguage.localized(
        "browser.site.hide_full_url",
        comment: "Context menu item for hiding the full URL in the URL toolbar.",
    ) }

    static var extensionsSectionTitle: String { BrowserAppLanguage.localized(
        "browser.extensions.section.title",
        comment: "Section title for extensions in the site control center popover.",
    ) }

    static var extensionsManageAction: String { BrowserAppLanguage.localized(
        "browser.extensions.manage",
        comment: "Button title for opening the extensions management page.",
    ) }

    static var extensionsAddAction: String { BrowserAppLanguage.localized(
        "browser.extensions.add",
        comment: "Accessibility title for adding an extension.",
    ) }

    static var extensionsCloseSidePanel: String { BrowserAppLanguage.localized(
        "browser.extensions.close_side_panel",
        comment: "Tooltip title for closing an extension side panel.",
    ) }

    static var extensionsSiteAccessMenu: String { BrowserAppLanguage.localized(
        "browser.extensions.site_access.menu",
        comment: "Context menu title for extension site access controls.",
    ) }

    static var extensionsSiteAccessOnClick: String { BrowserAppLanguage.localized(
        "browser.extensions.site_access.on_click",
        comment: "Context menu item for extension access when clicked.",
    ) }

    static var extensionsSiteAccessCurrentSite: String { BrowserAppLanguage.localized(
        "browser.extensions.site_access.current_site",
        comment: "Context menu item for extension access on the current site; receives the host name.",
    ) }

    static var extensionsSiteAccessAllSites: String { BrowserAppLanguage.localized(
        "browser.extensions.site_access.all_sites",
        comment: "Context menu item for extension access on all sites.",
    ) }

    static var extensionsSiteAccessLearnMore: String { BrowserAppLanguage.localized(
        "browser.extensions.site_access.learn_more",
        comment: "Context menu item for learning about extension site access.",
    ) }

    static var extensionsRemoveFromOpenArc: String { BrowserAppLanguage.localized(
        "browser.extensions.remove_from_openarc",
        comment: "Context menu item for removing an extension from OpenArc.",
    ) }

    static var extensionsPinAction: String { BrowserAppLanguage.localized(
        "browser.extensions.pin",
        comment: "Context menu item for pinning an extension.",
    ) }

    static var extensionsUnpinAction: String { BrowserAppLanguage.localized(
        "browser.extensions.unpin",
        comment: "Context menu item for unpinning an extension.",
    ) }

    static var extensionsManageExtension: String { BrowserAppLanguage.localized(
        "browser.extensions.manage_extension",
        comment: "Context menu item for opening an extension's details page.",
    ) }

    static var extensionsViewWebPermissions: String { BrowserAppLanguage.localized(
        "browser.extensions.view_web_permissions",
        comment: "Context menu item for opening extension web permissions.",
    ) }

    static var extensionsInspectPopup: String { BrowserAppLanguage.localized(
        "browser.extensions.inspect_popup",
        comment: "Context menu item for inspecting an extension popup.",
    ) }

    static var tabRenameAction: String { BrowserAppLanguage.localized(
        "browser.tab.rename_action",
        comment: "Context menu title for renaming a tab.",
    ) }

    static var tabCustomizePageAction: String { BrowserAppLanguage.localized(
        "browser.tab.customize_page_action",
        comment: "Tab context menu item; it opens the Boost editor for the tab's site.",
    ) }

    static var tabRenamePromptTitle: String { BrowserAppLanguage.localized(
        "browser.tab.rename_prompt.title",
        comment: "Prompt title for renaming an icon-only tab.",
    ) }

    static var tabChangeIconAction: String { BrowserAppLanguage.localized(
        "browser.tab.change_icon_action",
        comment: "Tab menu submenu that shows a symbol in place of the tab's site icon.",
    ) }

    static var tabSiteIconAction: String { BrowserAppLanguage.localized(
        "browser.tab.site_icon_action",
        comment: "Change Icon submenu item that goes back to the tab's site icon.",
    ) }

    static var tabShareAction: String { BrowserAppLanguage.localized(
        "browser.tab.share_action",
        comment: "Context menu title for sharing a tab.",
    ) }

    static var tabRenameTooltipCaption: String { BrowserAppLanguage.localized(
        "browser.tab.rename_tooltip_caption",
        comment: "Caption shown under the tab title tooltip.",
    ) }

    static var settingsTemporaryTabsTitle: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.title",
        comment: "Title for the temporary tab settings section.",
    ) }

    static var settingsGeneralTab: String { BrowserAppLanguage.localized(
        "browser.settings.general",
        comment: "Title for the general settings tab.",
    ) }

    static var settingsWindowTitle: String { BrowserAppLanguage.localized(
        "browser.settings.window_title",
        comment: "Title for the settings window.",
    ) }

    static var settingsAccountsTab: String { BrowserAppLanguage.localized(
        "browser.settings.accounts",
        comment: "Title for the accounts settings tab.",
    ) }

    static var settingsAccountsSignInTitle: String { BrowserAppLanguage.localized(
        "browser.settings.accounts.sign_in_title",
        comment: "Title of the Accounts settings card when no account is signed in.",
    ) }
    static var settingsAccountsSignInDetail: String { BrowserAppLanguage.localized(
        "browser.settings.accounts.sign_in_detail",
        comment: "What an account does, under the Accounts settings sign-in title.",
    ) }
    static var settingsAccountsOr: String { BrowserAppLanguage.localized(
        "browser.settings.accounts.or",
        comment: "Divider between the sign-in buttons and email sign-in.",
    ) }
    static var settingsDefaultBrowserSection: String { BrowserAppLanguage.localized(
        "browser.settings.default_browser_section",
        comment: "Settings section with the default browser control.",
    ) }
    static var settingsAccountsEmpty: String { BrowserAppLanguage.localized(
        "browser.settings.accounts.empty",
        comment: "Empty state text for accounts.",
    ) }

    static var syncAccountSignOut: String { BrowserAppLanguage.localized(
        "browser.sync.account.sign_out",
        comment: "Button title for signing out of sync.",
    ) }

    static var syncAccountSignedIn: String { BrowserAppLanguage.localized(
        "browser.sync.account.signed_in",
        comment: "Fallback title for a signed-in sync account.",
    ) }

    static var syncAccountServerNotConfigured: String { BrowserAppLanguage.localized(
        "browser.sync.account.server_not_configured",
        comment: "Message shown when sync is disabled because no server URL is configured.",
    ) }

    static var syncAccountEnable: String { BrowserAppLanguage.localized(
        "browser.sync.account.enable",
        comment: "Enable profile sync button.",
    ) }
    static var syncAccountEnableDetail: String { BrowserAppLanguage.localized(
        "browser.sync.account.enable_detail",
        comment: "Consent to sync this profile.",
    ) }
    static var syncAccountSyncSidebar: String { BrowserAppLanguage.localized(
        "browser.sync.account.sync_sidebar",
        comment: "Switch that syncs the profile's Spaces and tabs with the account.",
    ) }
    static var syncAccountSyncing: String { BrowserAppLanguage.localized(
        "browser.sync.account.syncing",
        comment: "Sync status before the first sync of this run.",
    ) }
    static var syncAccountPaused: String { BrowserAppLanguage.localized(
        "browser.sync.account.paused",
        comment: "Sync status while the Sync Sidebar switch is off.",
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

    static var syncAccountContinueWithApple: String { BrowserAppLanguage.localized(
        "browser.sync.account.continue_with_apple",
        comment: "Button title for signing into sync with Apple on the web.",
    ) }

    static var syncAccountContinueWithGoogle: String { BrowserAppLanguage.localized(
        "browser.sync.account.continue_with_google",
        comment: "Button title for signing into sync with Google.",
    ) }

    static var syncAccountContinueWithGitHub: String { BrowserAppLanguage.localized(
        "browser.sync.account.continue_with_github",
        comment: "Button title for signing into sync with GitHub.",
    ) }

    static var syncAccountEmailPlaceholder: String { BrowserAppLanguage.localized(
        "browser.sync.account.email_placeholder",
        comment: "Placeholder of the email field for signing in with a code.",
    ) }

    static var syncAccountContinueEmail: String { BrowserAppLanguage.localized(
        "browser.sync.account.continue_email",
        comment: "Button revealing the email sign-in form.",
    ) }
    static var syncAccountSendCode: String { BrowserAppLanguage.localized(
        "browser.sync.account.send_code",
        comment: "Button title that emails a sign-in code.",
    ) }

    static var syncAccountCodePlaceholder: String { BrowserAppLanguage.localized(
        "browser.sync.account.code_placeholder",
        comment: "Placeholder of the sign-in code field.",
    ) }

    static var syncAccountSignInWithCode: String { BrowserAppLanguage.localized(
        "browser.sync.account.sign_in_with_code",
        comment: "Button title that signs in with the emailed code.",
    ) }

    static var syncAccountSendAgain: String { BrowserAppLanguage.localized(
        "browser.sync.account.send_again",
        comment: "Button title that emails another sign-in code.",
    ) }

    static var syncAccountUseDifferentEmail: String { BrowserAppLanguage.localized(
        "browser.sync.account.use_different_email",
        comment: "Button title that goes back to entering an email.",
    ) }

    static var syncAccountLoadProviders: String { BrowserAppLanguage.localized(
        "browser.sync.account.load_providers",
        comment: "Button title that asks the server for its sign-in methods again.",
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

    static var syncAccountDelete: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete",
        comment: "Button that starts deleting the sync account.",
    ) }

    static var syncAccountDeleteDetail: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_detail",
        comment: "What Delete Account does, next to its button.",
    ) }

    static var syncAccountDeleteTitle: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_title",
        comment: "Title of the account deletion confirmation.",
    ) }

    static var syncAccountDeleteMessage: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_message",
        comment: "What account deletion removes and what stays on the Mac.",
    ) }

    static var syncAccountDeleteClearBrowsingData: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_clear_browsing_data",
        comment: "Checkbox that opens Clear Browsing Data after the account is deleted.",
    ) }

    static var syncAccountDeleteConfirm: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_confirm",
        comment: "Destructive button that confirms account deletion.",
    ) }

    static var syncAccountDeleteCancel: String { BrowserAppLanguage.localized(
        "browser.sync.account.delete_cancel",
        comment: "Button that keeps the account.",
    ) }

    static var syncAccountDeleting: String { BrowserAppLanguage.localized(
        "browser.sync.account.deleting",
        comment: "Status while the server deletes the account.",
    ) }

    static var syncAccountDeletedTitle: String { BrowserAppLanguage.localized(
        "browser.sync.account.deleted_title",
        comment: "Title shown after the account is deleted.",
    ) }

    static var syncAccountDeletedMessage: String { BrowserAppLanguage.localized(
        "browser.sync.account.deleted_message",
        comment: "Message shown after the account is deleted.",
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

    static var settingsAutomaticUpdates: String { BrowserAppLanguage.localized(
        "browser.settings.general.automatic_updates",
        comment: "Automatic updates setting title.",
    ) }

    static var settingsAutomaticUpdatesDetail: String { BrowserAppLanguage.localized(
        "browser.settings.general.automatic_updates.detail",
        comment: "Automatic updates row detail.",
    ) }

    static var settingsUpdateChannel: String { BrowserAppLanguage.localized(
        "browser.settings.general.update_channel",
        comment: "Update channel setting title.",
    ) }

    static var settingsUpdateChannelDetail: String { BrowserAppLanguage.localized(
        "browser.settings.general.update_channel.detail",
        comment: "Update channel setting detail.",
    ) }

    static var settingsUpdateEdition: String { BrowserAppLanguage.localized(
        "browser.settings.general.update_edition",
        comment: "Setting title: which edition, the set of page engines, updates install.",
    ) }

    static var settingsUpdateEditionDetail: String { BrowserAppLanguage.localized(
        "browser.settings.general.update_edition.detail",
        comment: "Explains the edition setting.",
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

    static var settingsAppearance: String { BrowserAppLanguage.localized(
        "browser.settings.general.appearance",
        comment: "Appearance setting title.",
    ) }

    static var settingsAppearanceDetail: String { BrowserAppLanguage.localized(
        "browser.settings.general.appearance.detail",
        comment: "Appearance setting detail.",
    ) }

    static var settingsPluginsSection: String { BrowserAppLanguage.localized(
        "browser.settings.plugins.section",
        comment: "Settings section title for plugins from the config folder.",
    ) }

    static var settingsPluginsEmpty: String { BrowserAppLanguage.localized(
        "browser.settings.plugins.empty",
        comment: "Shown in the Plugins section when the config folder holds none.",
    ) }

    static var pluginConsentTitle: String { BrowserAppLanguage.localized(
        "browser.plugins.consent.title",
        comment: "Title of the sheet that asks to approve a plugin; the argument is the plugin's title.",
    ) }

    static var pluginConsentAllow: String { BrowserAppLanguage.localized(
        "browser.plugins.consent.allow",
        comment: "Button that approves a plugin and turns it on.",
    ) }

    static var pluginConsentCancel: String { BrowserAppLanguage.localized(
        "browser.plugins.consent.cancel",
        comment: "Button that leaves a plugin off.",
    ) }

    static var settingsTheme: String { BrowserAppLanguage.localized(
        "browser.settings.general.theme",
        comment: "Theme setting title: which theme file from the config folder draws the interface.",
    ) }

    static var settingsThemeDetail: String { BrowserAppLanguage.localized(
        "browser.settings.general.theme.detail",
        comment: "Theme setting detail, naming where theme files live.",
    ) }

    static var settingsThemeDefault: String { BrowserAppLanguage.localized(
        "browser.settings.general.theme.default",
        comment: "Theme setting option for OpenArc's own look, without a theme file.",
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

    static var settingsWarnBeforeQuitting: String { BrowserAppLanguage.localized(
        "browser.settings.general.warn_before_quitting",
        comment: "Warn before quitting setting title.",
    ) }

    static var settingsBlurredBackground: String { BrowserAppLanguage.localized(
        "browser.settings.general.blurred_background",
        comment: "Blurred browser background setting title.",
    ) }

    static var settingsBatterySaver: String { BrowserAppLanguage.localized(
        "browser.settings.general.battery_saver",
        comment: "Battery Saver setting title.",
    ) }

    static var settingsSplitFocusRing: String { BrowserAppLanguage.localized(
        "browser.settings.general.split_focus_ring",
        comment: "Setting title: highlight the focused pane of a Split View with a border and a glow.",
    ) }

    static var settingsBatterySaverDetail: String { BrowserAppLanguage.localized(
        "browser.settings.general.battery_saver.detail",
        comment: "Battery Saver setting description.",
    ) }

    static var settingsProfilesTab: String { BrowserAppLanguage.localized(
        "browser.settings.profiles",
        comment: "Title for the profiles settings tab.",
    ) }

    static var settingsProfilesIntro: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.intro",
        comment: "Intro copy for profiles.",
    ) }

    static var settingsDefaultProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.default_profile",
        comment: "Default profile title.",
    ) }

    static var settingsDefaultProfileDetail: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.default_profile.detail",
        comment: "Default profile detail.",
    ) }

    static var settingsCurrentProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.current_profile",
        comment: "Label for the profile used by the current browser window.",
    ) }

    static var settingsOpenProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.open_profile",
        comment: "Button title for opening a browser window with a profile.",
    ) }

    static var settingsNewProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.new_profile",
        comment: "Button title for creating a new browser profile.",
    ) }

    static var settingsRenameProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.rename",
        comment: "Button title for renaming a browser profile.",
    ) }

    static var settingsRenameProfileTitle: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.rename_prompt.title",
        comment: "Title of the prompt that renames a browser profile.",
    ) }

    static var settingsRenameProfileConfirm: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.rename_prompt.confirm",
        comment: "Confirm button of the prompt that renames a browser profile.",
    ) }

    static var settingsBackUpProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.back_up",
        comment: "Button title for creating a backup archive of a browser profile.",
    ) }

    static var settingsDeleteProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.delete",
        comment: "Button title for deleting a browser profile.",
    ) }

    static var settingsDeleteUnusedProfiles: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.delete_unused",
        comment: "Button title for deleting every profile that no Space uses.",
    ) }

    static var settingsDeleteUnusedProfilesTitle: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.delete_unused_prompt.title",
        comment: "Title of the question before deleting the profiles no Space uses.",
    ) }

    static var settingsDefaultBrowserPrompt: String { BrowserAppLanguage.localized(
        "browser.settings.default_browser.prompt",
        comment: "Settings row title prompting the user to set OpenArc as default.",
    ) }

    static var settingsDefaultBrowserAction: String { BrowserAppLanguage.localized(
        "browser.settings.default_browser.action",
        comment: "Settings row button title for setting OpenArc as default.",
    ) }

    static var settingsDefaultBrowserAskAgain: String { BrowserAppLanguage.localized(
        "browser.settings.default_browser.ask_again",
        comment: "Settings switch: whether OpenArc asks again to be the default browser after the welcome's step was skipped.",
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

    static var settingsSearchEngine: String { BrowserAppLanguage.localized(
        "browser.settings.search_engine",
        comment: "Search engine setting title.",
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

    static var settingsManageSearch: String { BrowserAppLanguage.localized(
        "browser.settings.manage_search",
        comment: "Manage search button title.",
    ) }

    static var settingsSearchSuggestions: String { BrowserAppLanguage.localized(
        "browser.settings.search_suggestions",
        comment: "Search engine suggestions toggle title.",
    ) }

    static var settingsInstantAnswers: String { BrowserAppLanguage.localized(
        "browser.settings.instant_answers",
        comment: "Toggle title for the command bar's answer cards (sums, conversions, weather, encyclopedia).",
    ) }

    static var settingsAISearchProvider: String { BrowserAppLanguage.localized(
        "browser.settings.ai_search_provider",
        comment: "AI provider picker title.",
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

    static var settingsPrivacyAndSecurity: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.privacy_and_security",
        comment: "Privacy and security settings link title.",
    ) }

    static var settingsPasswordsTab: String { BrowserAppLanguage.localized(
        "browser.settings.passwords",
        comment: "Title for the passwords settings tab.",
    ) }

    static var settingsPasswordsIntro: String { BrowserAppLanguage.localized(
        "browser.settings.passwords.intro",
        comment: "Intro above the saved passwords list in Settings.",
    ) }

    static var settingsProfileSettingsProfile: String { BrowserAppLanguage.localized(
        "browser.settings.profile_settings.profile",
        comment: "Label of the picker that chooses whose search engine, new-documents app and download folder the Profiles tab shows.",
    ) }

    static var settingsProfileSettingsDetail: String { BrowserAppLanguage.localized(
        "browser.settings.profile_settings.detail",
        comment: "Note under the Profiles tab's profile picker: what each profile keeps for itself.",
    ) }

    static var settingsPasswordsProfile: String { BrowserAppLanguage.localized(
        "browser.settings.passwords.profile",
        comment: "Label of the picker that chooses whose saved passwords the Passwords tab lists.",
    ) }

    static var settingsNotifications: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.notifications",
        comment: "Notifications settings link title.",
    ) }

    static var settingsClearBrowsingData: String { BrowserAppLanguage.localized(
        "browser.settings.profiles.clear_browsing_data",
        comment: "Clear browsing data settings link title.",
    ) }

    static var settingsShortcutsTab: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts",
        comment: "Title for the shortcuts settings tab.",
    ) }

    static var settingsShortcutsSearchPlaceholder: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts.search_placeholder",
        comment: "Placeholder for the shortcut search field.",
    ) }

    static var settingsShortcutRecord: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts.record",
        comment: "Button title for recording a shortcut.",
    ) }

    static var settingsShortcutReset: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts.reset",
        comment: "Button title for resetting one shortcut.",
    ) }

    static var settingsShortcutResetAll: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts.reset_all",
        comment: "Button title for resetting all shortcuts.",
    ) }

    static var settingsShortcutPressShortcut: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts.press_shortcut",
        comment: "Prompt shown while recording a shortcut.",
    ) }

    static var settingsShortcutNotSet: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts.not_set",
        comment: "Displayed when a command has no keyboard shortcut.",
    ) }

    static var settingsExtensionShortcuts: String { BrowserAppLanguage.localized(
        "browser.settings.shortcuts.extension_shortcuts",
        comment: "Button title for opening extension shortcut settings.",
    ) }

    static var settingsLinksTab: String { BrowserAppLanguage.localized(
        "browser.settings.links_tab",
        comment: "Settings pane for the small window, Peek and rules for links from other apps.",
    ) }

    static var settingsSmallWindowSection: String { BrowserAppLanguage.localized(
        "browser.settings.small_window_section",
        comment: "Settings section title for the small window of its own.",
    ) }

    static var settingsPeekSection: String { BrowserAppLanguage.localized(
        "browser.settings.peek_section",
        comment: "Settings section title for Peek, the floating card for links.",
    ) }

    static var settingsAdvancedTab: String { BrowserAppLanguage.localized(
        "browser.settings.advanced",
        comment: "Settings pane with advanced options.",
    ) }

    static var settingsYourData: String { BrowserAppLanguage.localized(
        "browser.settings.your_data",
        comment: "Settings section with links to a profile's data.",
    ) }

    static var settingsOpenArcToolbar: String { BrowserAppLanguage.localized(
        "browser.settings.openarc_toolbar",
        comment: "Use the Space theme and edit addresses in the toolbar.",
    ) }

    static var settingsToolbarFullURL: String { BrowserAppLanguage.localized(
        "browser.settings.toolbar_full_url",
        comment: "Toggle: show the full address in the toolbar.",
    ) }

    static var settingsShareThemeWithWebsites: String { BrowserAppLanguage.localized(
        "browser.settings.share_theme_with_websites",
        comment: "Toggle: websites can read the Space's colors.",
    ) }

    static var settingsExportData: String { BrowserAppLanguage.localized(
        "browser.settings.export_data",
        comment: "Button that saves a copy of the tabs and Spaces.",
    ) }

    static var settingsExportDataDetail: String { BrowserAppLanguage.localized(
        "browser.settings.export_data.detail",
        comment: "Label beside the button that saves a copy of the tabs and Spaces.",
    ) }

    static var settingsHapticFeedback: String { BrowserAppLanguage.localized(
        "browser.settings.content.haptic_feedback",
        comment: "Haptic feedback toggle title.",
    ) }

    static var settingsRestoreWindows: String { BrowserAppLanguage.localized(
        "browser.settings.content.restore_windows",
        comment: "Restore windows setting title.",
    ) }

    static var settingsPictureInPicture: String { BrowserAppLanguage.localized(
        "browser.settings.content.picture_in_picture",
        comment: "Picture in Picture setting title.",
    ) }

    static var settingsWindowDraggingFromPageTop: String { BrowserAppLanguage.localized(
        "browser.settings.content.window_dragging_from_page_top",
        comment: "Setting that lets the top of web pages move the window when dragged.",
    ) }

    static var settingsShowBookmarksBar: String { BrowserAppLanguage.localized(
        "browser.settings.content.show_bookmarks_bar",
        comment: "Show bookmarks bar setting title.",
    ) }

    static var settingsMoreSettings: String { BrowserAppLanguage.localized(
        "browser.settings.content.more_settings",
        comment: "More settings button title.",
    ) }

    static var settingsTranslateSitePrompts: String { BrowserAppLanguage.localized(
        "browser.settings.content.translate_site_prompts",
        comment: "Translate site prompts button title.",
    ) }

    static var settingsQuitWarningTitle: String { BrowserAppLanguage.localized(
        "browser.settings.quit_warning.title",
        comment: "Quit warning alert title.",
    ) }

    static var settingsQuitWarningMessage: String { BrowserAppLanguage.localized(
        "browser.settings.quit_warning.message",
        comment: "Quit warning alert message.",
    ) }

    static var settingsQuitWarningQuit: String { BrowserAppLanguage.localized(
        "browser.settings.quit_warning.quit",
        comment: "Quit button title in quit warning alert.",
    ) }

    static var settingsQuitWarningCancel: String { BrowserAppLanguage.localized(
        "browser.settings.quit_warning.cancel",
        comment: "Cancel button title in quit warning alert.",
    ) }

    static var quitWarningDownloadsTitle: String { BrowserAppLanguage.localized(
        "browser.quit_warning.downloads.title",
        comment: "Title of the alert Quit shows while downloads are running.",
    ) }

    static var quitWarningDownloadsMessage: String { BrowserAppLanguage.localized(
        "browser.quit_warning.downloads.message",
        comment: "Message of the alert Quit shows while downloads are running: quitting cancels them.",
    ) }

    static var settingsTemporaryTabsDescription: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.description",
        comment: "Description for the temporary tab settings section.",
    ) }

    static var settingsTemporaryTabsLifetimeLabel: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.lifetime_label",
        comment: "Label for the temporary tab archival lifetime picker.",
    ) }

    static var settingsLifetimeTwelveHours: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.lifetime.12h",
        comment: "Option title for archiving temporary tabs after 12 hours.",
    ) }

    static var settingsAutomaticArchivalNever: String { BrowserAppLanguage.localized(
        "browser.settings.automatic_archival.never",
        comment: "Temporary tab lifetime option that never archives tabs automatically.",
    ) }
    static var settingsAutomaticArchivalOff: String { BrowserAppLanguage.localized(
        "browser.settings.automatic_archival.off",
        comment: "Disable automatic archiving for this synchronized profile.",
    ) }
    static var settingsAutomaticArchivalThirtyDays: String { BrowserAppLanguage.localized(
        "browser.settings.automatic_archival.30d",
        comment: "Thirty days without the local-only Default label; synced profiles default to Off.",
    ) }
    static var settingsAutomaticArchivalSyncDescription: String { BrowserAppLanguage.localized(
        "browser.settings.automatic_archival.sync_description",
        comment: "Synchronized automatic archive behavior and recovery entry point.",
    ) }
    static var settingsTemporaryTabsSyncUnavailable: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.sync_unavailable",
        comment: "Explains why automatic archiving is disabled for synchronized desktop profiles.",
    ) }

    static var settingsTemporaryTabsSaveFailed: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.save_failed",
        comment: "Archive timing preference could not be saved.",
    ) }

    static var settingsTemporaryTabsLoadFailed: String { BrowserAppLanguage.localized(
        "browser.settings.temporary_tabs.load_failed",
        comment: "Automatic archive settings could not be read.",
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

    static var notificationPermissionTitle: String { BrowserAppLanguage.localized(
        "browser.permissions.notifications.title",
        comment: "Notification permission prompt title.",
    ) }

    static var notificationPermissionAllow: String { BrowserAppLanguage.localized(
        "browser.permissions.allow",
        comment: "Allow button title for notification permissions.",
    ) }

    static var notificationPermissionDontAllow: String { BrowserAppLanguage.localized(
        "browser.permissions.dont_allow",
        comment: "Don't Allow button title for notification permissions.",
    ) }

    static var menuHideOthers: String { BrowserAppLanguage.localized(
        "browser.menu.hide_others",
        comment: "App menu item that hides the other apps.",
    ) }

    static var menuShowAll: String { BrowserAppLanguage.localized(
        "browser.menu.show_all",
        comment: "App menu item that shows every hidden app.",
    ) }

    static var menuServices: String { BrowserAppLanguage.localized(
        "browser.menu.services",
        comment: "App menu title of the system Services submenu.",
    ) }

    static var menuWindow: String { BrowserAppLanguage.localized(
        "browser.menu.window",
        comment: "Title of the Window menu.",
    ) }

    static var menuMinimize: String { BrowserAppLanguage.localized(
        "browser.menu.minimize",
        comment: "Window menu item that minimizes the front window.",
    ) }

    static var menuZoom: String { BrowserAppLanguage.localized(
        "browser.menu.zoom",
        comment: "Window menu item that zooms the front window.",
    ) }

    static var windowFullScreenButton: String { BrowserAppLanguage.localized(
        "browser.window.full_screen_button",
        comment: "Accessibility name of the green window button, which enters or leaves full screen.",
    ) }

    static var menuBringAllToFront: String { BrowserAppLanguage.localized(
        "browser.menu.bring_all_to_front",
        comment: "Window menu item that brings every app window to the front.",
    ) }

    static var onboardingProfiles: String { BrowserAppLanguage.localized(
        "browser.onboarding.profiles",
        comment: "First-run welcome window: heads the checkboxes that pick which profiles of a browser to import.",
    ) }

    static var onboardingSafariExportHint: String { BrowserAppLanguage.localized(
        "browser.onboarding.safari_export_hint",
        comment: "First-run welcome window: how to export Safari's data for import.",
    ) }

    static var onboardingChooseSafariExport: String { BrowserAppLanguage.localized(
        "browser.onboarding.choose_safari_export",
        comment: "First-run welcome window: opens a file panel for Safari's exported ZIP.",
    ) }

    static var onboardingChooseAnother: String { BrowserAppLanguage.localized(
        "browser.onboarding.choose_another",
        comment: "First-run welcome window: picks a different Safari export.",
    ) }

    static var onboardingTryAgain: String { BrowserAppLanguage.localized(
        "browser.onboarding.try_again",
        comment: "First-run welcome window: retries an import that brought nothing.",
    ) }

    static var menuBoostThisSite: String { BrowserAppLanguage.localized(
        "browser.menu.boost_this_site",
        comment: "View menu and command: open the Boost editor for the current site, which has no Boost yet.",
    ) }
    static var menuEditBoost: String { BrowserAppLanguage.localized(
        "browser.menu.edit_boost",
        comment: "View menu: open the current site's Boost editor.",
    ) }
    static var menuViewBoosts: String { BrowserAppLanguage.localized(
        "browser.menu.view_boosts",
        comment: "Command bar and shortcuts: open the Library's Boosts.",
    ) }
    static var menuViewBoostsEllipsis: String { BrowserAppLanguage.localized(
        "browser.menu.view_boosts_ellipsis",
        comment: "Window menu: open the Library's Boosts.",
    ) }
    static var boostNewMenu: String { BrowserAppLanguage.localized(
        "browser.boost.new_menu",
        comment: "Sidebar plus menu: open the Boost editor for the current site.",
    ) }
    static var boostDefaultTitle: String { BrowserAppLanguage.localized(
        "browser.boost.default_title",
        comment: "Name of a Boost the user has not renamed.",
    ) }
    static var boostEditorTitle: String { BrowserAppLanguage.localized(
        "browser.boost_editor.title",
        comment: "Accessibility title of the Boost editor panel.",
    ) }
    static var boostEditorClose: String { BrowserAppLanguage.localized(
        "browser.boost_editor.close",
        comment: "Boost editor: button that closes the editor.",
    ) }
    static var boostEditorUndo: String { BrowserAppLanguage.localized(
        "browser.boost_editor.undo",
        comment: "Boost editor: button that takes back the last change.",
    ) }
    static var boostEditorRename: String { BrowserAppLanguage.localized(
        "browser.boost_editor.rename",
        comment: "Boost editor title menu: rename the Boost.",
    ) }
    static var boostEditorResetAll: String { BrowserAppLanguage.localized(
        "browser.boost_editor.reset_all",
        comment: "Boost editor title menu: undo every change of the Boost.",
    ) }
    static var boostEditorDeleteMenu: String { BrowserAppLanguage.localized(
        "browser.boost_editor.delete_menu",
        comment: "Boost editor title menu: delete the Boost.",
    ) }
    static var boostEditorColors: String { BrowserAppLanguage.localized(
        "browser.boost_editor.colors",
        comment: "Boost editor: accessibility label of the color wheel.",
    ) }
    static var boostEditorInvert: String { BrowserAppLanguage.localized(
        "browser.boost_editor.invert",
        comment: "Boost editor: button that turns the page's lightness around.",
    ) }
    static var boostEditorAdvanced: String { BrowserAppLanguage.localized(
        "browser.boost_editor.advanced",
        comment: "Boost editor: button that shows the contrast, brightness and saturation sliders.",
    ) }
    static var boostEditorResetColors: String { BrowserAppLanguage.localized(
        "browser.boost_editor.reset_colors",
        comment: "Boost editor: button that removes every color change.",
    ) }
    static var boostEditorContrast: String { BrowserAppLanguage.localized(
        "browser.boost_editor.contrast",
        comment: "Boost editor: slider.",
    ) }
    static var boostEditorBrightness: String { BrowserAppLanguage.localized(
        "browser.boost_editor.brightness",
        comment: "Boost editor: slider.",
    ) }
    static var boostEditorOriginalSaturation: String { BrowserAppLanguage.localized(
        "browser.boost_editor.original_saturation",
        comment: "Boost editor: slider of how much of the page's own color stays under the tint.",
    ) }
    static var boostEditorFonts: String { BrowserAppLanguage.localized(
        "browser.boost_editor.fonts",
        comment: "Boost editor: accessibility label of the font grid.",
    ) }
    static var boostEditorSize: String { BrowserAppLanguage.localized(
        "browser.boost_editor.size",
        comment: "Boost editor: button with the page's text size.",
    ) }
    static var boostEditorSizeHelp: String { BrowserAppLanguage.localized(
        "browser.boost_editor.size_help",
        comment: "Boost editor: tooltip of the Size button.",
    ) }
    static var boostEditorCase: String { BrowserAppLanguage.localized(
        "browser.boost_editor.case",
        comment: "Boost editor: button with the page's text case.",
    ) }
    static var boostEditorCaseHelp: String { BrowserAppLanguage.localized(
        "browser.boost_editor.case_help",
        comment: "Boost editor: tooltip of the Case button.",
    ) }
    static var boostEditorCaseOriginal: String { BrowserAppLanguage.localized(
        "browser.boost_editor.case_original",
        comment: "Boost editor Case menu: keep the site's own case.",
    ) }
    static var boostEditorCaseCapitalize: String { BrowserAppLanguage.localized(
        "browser.boost_editor.case_capitalize",
        comment: "Boost editor Case menu.",
    ) }
    static var boostEditorCaseUppercase: String { BrowserAppLanguage.localized(
        "browser.boost_editor.case_uppercase",
        comment: "Boost editor Case menu.",
    ) }
    static var boostEditorCaseLowercase: String { BrowserAppLanguage.localized(
        "browser.boost_editor.case_lowercase",
        comment: "Boost editor Case menu.",
    ) }
    static var boostEditorZap: String { BrowserAppLanguage.localized(
        "browser.boost_editor.zap",
        comment: "Boost editor: button that lets the user click page elements to hide them.",
    ) }
    static var boostEditorZapHint: String { BrowserAppLanguage.localized(
        "browser.boost_editor.zap_hint",
        comment: "Boost editor: shown while zapping.",
    ) }
    static var boostEditorRemoveHiddenElement: String { BrowserAppLanguage.localized(
        "browser.boost_editor.remove_hidden_element",
        comment: "Boost editor: button that stops hiding a zapped element.",
    ) }
    static var boostEditorCode: String { BrowserAppLanguage.localized(
        "browser.boost_editor.code",
        comment: "Boost editor: button that opens the CSS and JavaScript editor.",
    ) }
    static var boostEditorCSS: String { BrowserAppLanguage.localized(
        "browser.boost_editor.css",
        comment: "Boost code editor: tab with the site's style rules.",
    ) }
    static var boostEditorJavaScript: String { BrowserAppLanguage.localized(
        "browser.boost_editor.javascript",
        comment: "Boost code editor: tab with the site's script.",
    ) }
    static var boostEditorCSSDetail: String { BrowserAppLanguage.localized(
        "browser.boost_editor.css_detail",
        comment: "Boost code editor: when the site's CSS applies.",
    ) }
    static var boostEditorJavaScriptDetail: String { BrowserAppLanguage.localized(
        "browser.boost_editor.javascript_detail",
        comment: "Boost code editor: when the site's script runs.",
    ) }
    static var boostRenameTitle: String { BrowserAppLanguage.localized(
        "browser.boost.rename_title",
        comment: "Rename dialog title.",
    ) }
    static var boostRenameDone: String { BrowserAppLanguage.localized(
        "browser.boost.rename_done",
        comment: "Rename dialog button.",
    ) }
    static var boostDeleteTitle: String { BrowserAppLanguage.localized(
        "browser.boost.delete_title",
        comment: "Delete confirmation title.",
    ) }
    static var boostDeleteDetail: String { BrowserAppLanguage.localized(
        "browser.boost.delete_detail",
        comment: "Delete confirmation detail.",
    ) }
    static var boostDeleteConfirm: String { BrowserAppLanguage.localized(
        "browser.boost.delete_confirm",
        comment: "Delete confirmation button.",
    ) }
    static var boostCancel: String { BrowserAppLanguage.localized(
        "browser.boost.cancel",
        comment: "Rename and delete dialog button.",
    ) }
    static var boostTurnOff: String { BrowserAppLanguage.localized(
        "browser.boost.turn_off",
        comment: "Menu item that disables a Boost.",
    ) }
    static var boostTurnOn: String { BrowserAppLanguage.localized(
        "browser.boost.turn_on",
        comment: "Menu item that enables a Boost.",
    ) }
    static var boostRenameMenu: String { BrowserAppLanguage.localized(
        "browser.boost.rename_menu",
        comment: "Library Boost menu item.",
    ) }
    static var boostDeleteMenu: String { BrowserAppLanguage.localized(
        "browser.boost.delete_menu",
        comment: "Library Boost menu item.",
    ) }
    static var boostEdit: String { BrowserAppLanguage.localized(
        "browser.boost.edit",
        comment: "Site control center: button that opens the Boost editor.",
    ) }
    static var boostStateOn: String { BrowserAppLanguage.localized(
        "browser.boost.state_on",
        comment: "Site control center: a Boost that is on.",
    ) }
    static var boostStateOff: String { BrowserAppLanguage.localized(
        "browser.boost.state_off",
        comment: "Site control center and Library: a Boost that is off.",
    ) }
    static var libraryBoosts: String { BrowserAppLanguage.localized(
        "browser.library.boosts",
        comment: "Library section with Boosts.",
    ) }
    static var libraryEmptyBoosts: String { BrowserAppLanguage.localized(
        "browser.library.empty_boosts",
        comment: "Detail of the empty Boosts section of the Library.",
    ) }
    static var siteControlBoosts: String { BrowserAppLanguage.localized(
        "browser.site_control.boosts",
        comment: "Site control center section with the site's Boost.",
    ) }
    static var siteControlNewBoost: String { BrowserAppLanguage.localized(
        "browser.site_control.new_boost",
        comment: "Site control center: tooltip of the button that opens the Boost editor.",
    ) }
    static var siteControlManageBoosts: String { BrowserAppLanguage.localized(
        "browser.site_control.manage_boosts",
        comment: "Site control center menu: open the Library's Boosts.",
    ) }
    static var siteControlNewBoostMenu: String { BrowserAppLanguage.localized(
        "browser.site_control.new_boost_menu",
        comment: "Site control center menu: open the Boost editor.",
    ) }
    static var settingsBoostsTitle: String { BrowserAppLanguage.localized(
        "browser.settings.boosts",
        comment: "Settings section about Boosts.",
    ) }
    static var settingsBoostsEnabled: String { BrowserAppLanguage.localized(
        "browser.settings.boosts.enabled",
        comment: "Settings switch that turns every Boost on or off.",
    ) }
    static var settingsBoostsDetail: String { BrowserAppLanguage.localized(
        "browser.settings.boosts.detail",
        comment: "Settings: what Boosts are.",
    ) }

    static var profileMoveTabsConfirm: String { BrowserAppLanguage.localized(
        "browser.profile_move.tabs_confirm",
        comment: "Button that moves tabs to a Space of another profile.",
    ) }
    static var profileMoveSpaceConfirm: String { BrowserAppLanguage.localized(
        "browser.profile_move.space_confirm",
        comment: "Button that gives a Space another profile.",
    ) }
    static var settingsConfirmProfileMoves: String { BrowserAppLanguage.localized(
        "browser.settings.confirm_profile_moves",
        comment: "Settings toggle: ask before tabs or a Space change profile.",
    ) }
    static var profileMoveCancel: String { BrowserAppLanguage.localized(
        "browser.profile_move.cancel",
        comment: "Button that keeps tabs or a Space in their profile.",
    ) }
    static var profileMoveDontAsk: String { BrowserAppLanguage.localized(
        "browser.profile_move.dont_ask",
        comment: "Checkbox that stops the profile change question.",
    ) }

    static var systemNotificationsOffOpenSettings: String { BrowserAppLanguage.localized(
        "browser.site_permission.notifications_off.open_settings",
        comment: "Button that opens System Settings at the app's notifications.",
    ) }

    static var systemNotificationsOffNotNow: String { BrowserAppLanguage.localized(
        "browser.site_permission.notifications_off.not_now",
        comment: "Button that closes the alert about notifications being off in macOS.",
    ) }

    static var libraryDownloadKindDownload: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.download",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }
    static var libraryDownloadKindZipArchive: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.zip_archive",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }
    static var libraryDownloadKindDiskImage: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.disk_image",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }
    static var libraryDownloadKindArchive: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.archive",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }
    static var libraryDownloadKindPDF: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.pdf",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }
    static var libraryDownloadKindImage: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.image",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }
    static var libraryDownloadKindMovie: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.movie",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }
    static var libraryDownloadKindAudio: String { BrowserAppLanguage.localized(
        "browser.library.download_kind.audio",
        comment: "Library download row: the file's kind, before \"from\" and the site.",
    ) }

    static func settingsDeleteUnusedProfilesMessage(_ names: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.profiles.delete_unused_prompt.message",
                comment: "Message of the question before deleting the profiles no Space uses; the argument lists their names.",
            ),
            names,
        )
    }

    static func movedToSpaceToast(_ space: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.toast.moved_to_space",
                comment: "Note after Move to; the argument is the Space's name.",
            ),
            space,
        )
    }

    static func shortcutCapturedToast(_ keys: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.toast.shortcut_captured",
                comment: "Note after the page kept a shortcut for itself; the argument is the keys, such as ⌘K.",
            ),
            keys,
        )
    }

    static func smallWindowProfileTooltip(_ profile: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.small_window.profile_tooltip",
                comment: "Tooltip of the small window's profile button. %@ is the profile.",
            ),
            profile,
        )
    }

    static func smallWindowProfileChangeTitle(_ profile: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.small_window.profile_change_title",
                comment: "Asks before the small window's page moves to another profile. %@ is the profile.",
            ),
            profile,
        )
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

    static func agentConsentRefused(_ caller: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.agent.consent_refused",
                comment: "Error an agent gets when the person did not let it control the browser. Value: who.",
            ),
            caller,
        )
    }

    static func agentPresenceTitle(_ caller: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.agent.presence_title",
                comment: "Pill shown while an agent acts in a page. Value: who, such as Claude Code in Terminal.",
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

    /// "Open in Preview": the app that opens the file by default.
    static func downloadsOpenIn(_ application: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.downloads.open_in_app",
                comment: "Menu item that opens a downloaded file. %@ is the app's name.",
            ),
            application,
        )
    }

    static func syncAccountLastSynced(_ date: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sync.account.last_synced",
                comment: "Sync status; the argument is a short date and time.",
            ),
            date,
        )
    }

    /// A canceled download in the sidebar's tray: "Canceled · from example.com".
    static func downloadsTrayCanceled(host: String?) -> String {
        guard let host, !host.isEmpty else { return downloadsCanceledDetail }
        return String(
            format: BrowserAppLanguage.localized(
                "browser.downloads.tray_canceled_from_host",
                comment: "Tray row detail for a canceled download. %@ is the site.",
            ),
            host,
        )
    }

    static func profileMoveTabsTitle(space: String, count: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                count == 1 ? "browser.profile_move.tab_title" : "browser.profile_move.tabs_title",
                comment: "Asks before tabs move to a Space of another profile. %@ is the Space.",
            ),
            space,
        )
    }

    static func profileMoveTabsMessage(space: String, count: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                count == 1 ? "browser.profile_move.tab_message" : "browser.profile_move.tabs_message",
                comment: "Why moving tabs to a Space of another profile can lose their state. %@ is the Space.",
            ),
            space,
        )
    }

    static func profileMoveSpaceTitle(space: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.profile_move.space_title",
                comment: "Asks before a Space takes another profile. %@ is the Space.",
            ),
            space,
        )
    }

    static func profileMoveSpaceMessage(space: String, profile: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.profile_move.space_message",
                comment: "What changes when a Space takes another profile. %1$@ is the Space, %2$@ the profile.",
            ),
            space,
            profile,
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

    static func bookmarksImport(from browser: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.bookmarks.import.from",
                comment: "Menu item title for importing bookmarks from another browser. Value: the browser's name.",
            ),
            browser,
        )
    }

    static func bookmarksImported(from browser: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.bookmarks.imported_from",
                comment: "Folder title for bookmarks imported from another browser. Value: the browser's name.",
            ),
            browser,
        )
    }

    static func settingsImportBookmarksHTMLResult(_ count: Int) -> String {
        if count == 1 {
            return BrowserAppLanguage.localized(
                "browser.settings.import_bookmarks_html_one",
                comment: "Settings: alert message when one bookmark was imported from an HTML file.",
            )
        }
        return String(
            format: BrowserAppLanguage.localized(
                "browser.settings.import_bookmarks_html_result",
                comment: "Settings: alert message showing how many bookmarks were imported from an HTML file.",
            ),
            count,
        )
    }

    static func onboardingImportResult(_ parts: [String]) -> String {
        parts.isEmpty
            ? BrowserAppLanguage.localized(
                "browser.onboarding.import_nothing_done",
                comment: "Result when nothing was imported.",
            )
            : parts.joined(separator: " · ")
    }

    static func onboardingStepCounter(_ step: Int, _ count: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.step_counter",
                comment: "First-run welcome window: which step of how many. First value: step. Second: count.",
            ),
            step,
            count,
        )
    }

    /// "Used 5 hours ago" under a browser found on this Mac.
    static func onboardingUsedAgo(_ date: Date) -> String {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .full
        return String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.used_ago",
                comment: "First-run welcome window: when a browser was last used. Value: a relative time, such as 5 hours ago.",
            ),
            formatter.localizedString(for: date, relativeTo: Date()),
        )
    }

    static func onboardingImportFrom(_ browser: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.import_from",
                comment: "First-run welcome window: the import button. Value: browser name.",
            ),
            browser,
        )
    }

    static func onboardingImporting(_ browser: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.importing",
                comment: "First-run welcome window: shown while importing. Value: browser name.",
            ),
            browser,
        )
    }

    static func onboardingImportCount(_ count: Int, _ item: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.import_count",
                comment: "Import result for a category. Values are its name and the number imported.",
            ),
            item,
            count,
        )
    }

    /// "Boosts × 3 (1 with JavaScript, off until you turn them on)".
    static func importBoostsScriptsOff(_ count: String, scripts: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.import_boosts_scripts_off",
                comment: "Import result: Boosts brought over. First value: the count, such as Boosts × 3. Second: how many run JavaScript and stay off.",
            ),
            count,
            scripts,
        )
    }

    static func importLinkRulesSkipped(_ count: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.import_link_rules_skipped",
                comment: "Import result: link rules that had no Space to go to. Value: count.",
            ),
            count,
        )
    }

    static func importShortcutsTaken(_ count: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.import_shortcuts_taken",
                comment: "Import result: shortcuts whose key another command holds. Value: count.",
            ),
            count,
        )
    }

    static func importShortcutsUnmapped(_ names: [String]) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.import_shortcuts_unmapped",
                comment: "Import result: the other browser's commands OpenArc has no equivalent for. Value: their names.",
            ),
            names.joined(separator: ", "),
        )
    }

    static func easelImportResult(_ count: Int) -> String {
        count == 1
            ? BrowserAppLanguage.localized("browser.easel_import.one", comment: "Easel import result: one Easel.")
            : String(
                format: BrowserAppLanguage.localized(
                    "browser.easel_import.result",
                    comment: "Easel import result. Value: how many Easels.",
                ),
                count,
            )
    }

    static func onboardingImportPrimaryPassword(_ browserName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.onboarding.import_primary_password",
                comment: "Import result when a Primary Password locks Firefox's passwords. %1$@ is the browser.",
            ),
            browserName,
        )
    }

    static func agentSignInPrompt(username: String, host: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.agent.signin_prompt",
                comment: "Asks before an agent signs in with a saved password. First value: username. Second: site.",
            ),
            username,
            host,
        )
    }

    static func spaceExportAction(_ name: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.space.export_into_folder",
                comment: "Space submenu; the Space's name.",
            ),
            name,
        )
    }

    static func libraryWeeksAgo(_ weeks: UInt8) -> String {
        if weeks == 1 {
            return BrowserAppLanguage.localized(
                "browser.library.one_week_ago",
                comment: "Library heading for one week ago.",
            )
        }
        return String(
            format: BrowserAppLanguage.localized(
                "browser.library.weeks_ago",
                comment: "Library heading for two to four weeks ago.",
            ),
            Int(weeks),
        )
    }

    static func librarySearch(_ section: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.library.search_format",
                comment: "Search field placeholder in a Library section; the argument is the section's name.",
            ),
            section,
        )
    }

    static func syncAccountCodeSent(to email: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sync.account.code_sent",
                comment: "Instruction after a sign-in code was emailed, with the email placeholder.",
            ),
            email,
        )
    }

    static func systemNotificationsOffTitle(appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.site_permission.notifications_off.title",
                comment: "Alert title after a site is allowed to notify while macOS has notifications off for the app. %@ is the app name.",
            ),
            appName,
        )
    }

    static func systemNotificationsOffMessage(origin: String, appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.site_permission.notifications_off.message",
                comment: "Alert text after a site is allowed to notify while macOS has notifications off for the app. %1$@ is the site, %2$@ the app name.",
            ),
            origin,
            appName,
        )
    }

    static func sitePermissionPromptTitle(_ origin: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.site_permission.title",
                comment: "Site permission prompt title before the list of requests. %@ is the site.",
            ),
            origin,
        )
    }

    static func settingsSitePermissionsState(camera: Bool?, microphone: Bool?) -> String {
        func state(_ format: String, _ allowed: Bool?) -> String? {
            allowed.map { String(format: format, $0 ? sitePermissionAllowedState : sitePermissionBlockedState) }
        }
        return [
            state(BrowserAppLanguage.localized(
                "browser.settings.site_permissions.camera_state",
                comment: "A site's remembered camera answer in Settings. %@ is Allowed or Blocked.",
            ), camera),
            state(BrowserAppLanguage.localized(
                "browser.settings.site_permissions.microphone_state",
                comment: "A site's remembered microphone answer in Settings. %@ is Allowed or Blocked.",
            ), microphone),
        ]
            .compactMap(\.self)
            .joined(separator: ", ")
    }

    static func libraryDownloadKindFromHost(kind: String, host: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.library.download_kind_from_host",
                comment: "Library download row detail. First %@ is the file kind, such as Zip Archive, second the site.",
            ),
            kind,
            host,
        )
    }

    static func commandBarSiteSearchOffer(_ siteName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.command_bar.site_search.offer",
                comment: "Hint at the end of the command bar field, before a Tab key cap. %@ is a site name.",
            ),
            siteName,
        )
    }

    static func commandBarSiteSearchScope(_ siteName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.command_bar.site_search.scope",
                comment: "Accessibility label of the chip of the site the command bar searches. %@ is a site name.",
            ),
            siteName,
        )
    }

    static func settingsSiteSearchImportResult(_ count: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.site_search.import.result",
                comment: "Alert after importing site searches. %d is how many were imported.",
            ),
            count,
        )
    }

    /// A rule's Space that this window does not have: closed in another profile or deleted.
    static func settingsLinkRouteUnavailableSpace(_ title: String?, profileName: String?) -> String {
        let space = title ?? BrowserAppLanguage.localized(
            "browser.settings.link_routes.missing_space",
            comment: "Link rule destination whose Space no longer exists.",
        )
        guard let profileName else { return space }
        return String(
            format: BrowserAppLanguage.localized(
                "browser.settings.link_routes.other_profile_space",
                comment: "Link rule destination in another profile. The arguments are the Space and profile names.",
            ),
            space,
            profileName,
        )
    }

    /// Shared with iOS, so it takes counts rather than the macOS import result.
    static func sidebarImportResult(spaces: Int, pinnedTabs: Int, folders: Int, favorites: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sidebar_import.result",
                comment: "Alert after importing another browser's sidebar: Spaces, pinned tabs, folders, Favorites.",
            ),
            spaces,
            pinnedTabs,
            folders,
            favorites,
        )
    }

    static func sidebarImportMissing(from browserName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sidebar_import.missing",
                comment: "Alert shown when a browser's sidebar files do not exist. %@ is the browser.",
            ),
            browserName,
        )
    }

    static func sidebarImportUnreadable(from browserName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sidebar_import.unreadable",
                comment: "Alert shown when a browser's sidebar files cannot be parsed. %@ is the browser.",
            ),
            browserName,
        )
    }

    static func sidebarImportNothing(from browserName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sidebar_import.nothing",
                comment: "Alert shown when a browser's sidebar has nothing to import. %@ is the browser.",
            ),
            browserName,
        )
    }

    static func sidebarImportAlreadyImported(from browserName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sidebar_import.already_imported",
                comment: "Shown when every Space in a browser's sidebar is already in OpenArc. %@ is the browser.",
            ),
            browserName,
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

    static func bookmarksOpenAllAction(count: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.bookmarks.open_all_action",
                comment: "Context menu title for opening all bookmarks in a folder. Receives the bookmark count.",
            ),
            count,
        )
    }

    static func commandBarAskAI(_ providerName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.command_bar.ask_ai",
                comment: "Command bar suggestion title for opening the query in the selected AI provider.",
            ),
            providerName,
        )
    }

    static func settingsProfileDirectory(_ directoryName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.profiles.directory",
                comment: "Detail text showing the Chromium profile directory name.",
            ),
            directoryName,
        )
    }

    static func settingsProfileBackupCreated(_ filename: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.profiles.backup_created",
                comment: "Message shown after a profile backup archive was created. The argument is the archive filename.",
            ),
            filename,
        )
    }

    static func settingsProfileBackupFailed(_ message: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.profiles.backup_failed",
                comment: "Message shown when creating a profile backup archive fails. The argument is the error message.",
            ),
            message,
        )
    }

    static func syncAccountDevice(_ deviceID: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.sync.account.device",
                comment: "Sync account device detail with device identifier placeholder.",
            ),
            deviceID,
        )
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

    static func settingsShortcutConflict(_ commandTitle: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.settings.shortcuts.conflict",
                comment: "Shortcut conflict message with conflicting command title.",
            ),
            commandTitle,
        )
    }

    static func downloadsProgressKnownTotal(received: String, total: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.downloads.progress.known_total",
                comment: "Download progress detail with received and total byte counts.",
            ),
            received,
            total,
        )
    }

    static func downloadsProgressKnownTotalWithSpeed(
        received: String,
        total: String,
        speed: String,
    ) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.downloads.progress.known_total_with_speed",
                comment: "Download progress detail with received bytes, total bytes, and speed.",
            ),
            received,
            total,
            speed,
        )
    }

    static func downloadsProgressUnknownTotal(_ received: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.downloads.progress.unknown_total",
                comment: "Download progress detail when total size is unknown.",
            ),
            received,
        )
    }

    static func downloadsProgressUnknownTotalWithSpeed(received: String, speed: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.downloads.progress.unknown_total_with_speed",
                comment: "Download progress detail with received bytes and speed when total size is unknown.",
            ),
            received,
            speed,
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

    static func quitMenuItem(appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.menu.quit",
                comment: "Quit menu item title with the app name placeholder.",
            ),
            appName,
        )
    }

    static func aboutMenuItem(appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.menu.about",
                comment: "About menu item title with the app name placeholder.",
            ),
            appName,
        )
    }

    static func webAppUninstallAction(_ appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.web_app.uninstall_action",
                comment: "Menu item for uninstalling a web app, with its name as the placeholder.",
            ),
            appName,
        )
    }

    static func webAppZoomMenu(_ percent: Int) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.web_app.zoom_menu",
                comment: "Web app zoom submenu title with the current percentage.",
            ),
            percent,
        )
    }

    static func webAppUninstallPromptMessage(_ appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.web_app.uninstall_prompt.message",
                comment: "Uninstall confirmation message with the web app name.",
            ),
            appName,
        )
    }

    static func aboutWindowTitle(appName: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.about.window_title",
                comment: "About window title with the app name placeholder.",
            ),
            appName,
        )
    }

    static func aboutApplicationVersion(marketingVersion: String, buildVersion: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.about.application_version",
                comment: "Application version text with marketing version and build number placeholders.",
            ),
            marketingVersion,
            buildVersion,
        )
    }

    static func aboutChromiumVersion(_ chromiumVersion: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.about.chromium_version",
                comment: "Chromium version text with the Chromium version placeholder.",
            ),
            chromiumVersion,
        )
    }

    static func aboutLadybirdVersion(_ ladybirdVersion: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.about.ladybird_version",
                comment: "Ladybird version text with the Ladybird version placeholder.",
            ),
            ladybirdVersion,
        )
    }

    static func notificationPermissionMessage(origin: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.permissions.notifications.message",
                comment: "Notification permission prompt body with the site origin placeholder.",
            ),
            origin,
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

extension BrowserStrings {
    static var settingsPrivacySection: String { BrowserAppLanguage.localized(
        "browser.settings.privacy",
        comment: "Settings: the section with the built-in ad, tracker and cookie banner blocker.",
    ) }
    static var settingsBlockAds: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.block_ads",
        comment: "Settings: the built-in ad blocker.",
    ) }
    static var settingsBlockAdsDetail: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.block_ads.detail",
        comment: "Settings: what the ad blocker does.",
    ) }
    static var settingsBlockTrackers: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.block_trackers",
        comment: "Settings: the built-in tracker blocker.",
    ) }
    static var settingsBlockTrackersDetail: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.block_trackers.detail",
        comment: "Settings: what the tracker blocker does.",
    ) }
    static var settingsBlockCookieBanners: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.block_cookie_banners",
        comment: "Settings: the built-in cookie banner blocker.",
    ) }
    static var settingsBlockCookieBannersDetail: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.block_cookie_banners.detail",
        comment: "Settings: what the cookie banner blocker does.",
    ) }
    static var settingsFilterLists: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.filter_lists",
        comment: "Settings: the filter lists behind the blocker.",
    ) }
    static var settingsFilterListsBundled: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.filter_lists.bundled",
        comment: "Settings: the blocker still uses the filter lists that came with the app.",
    ) }
    static var settingsFilterListsUpdating: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.filter_lists.updating",
        comment: "Settings: the filter lists are downloading.",
    ) }
    static var settingsFilterListsUpdateNow: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.filter_lists.update_now",
        comment: "Settings: button that downloads the filter lists now.",
    ) }
    static var settingsAllowedSites: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.allowed_sites",
        comment: "Settings: sites where ads are allowed.",
    ) }
    static var settingsAllowedSitesDetail: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.allowed_sites.detail",
        comment: "Settings: how to allow ads on a site.",
    ) }
    static var settingsAllowedSitesEmpty: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.allowed_sites.empty",
        comment: "Settings: no site is allowed to show ads.",
    ) }
    static var settingsAllowedSitesRemove: String { BrowserAppLanguage.localized(
        "browser.settings.privacy.allowed_sites.remove",
        comment: "Settings: button that blocks ads on an allowed site again.",
    ) }
    static var siteSettingContentBlocking: String { BrowserAppLanguage.localized(
        "browser.site_setting.content_blocking",
        comment: "Site setting: the built-in blocker on this site.",
    ) }
    static var siteSettingContentBlockingBlock: String { BrowserAppLanguage.localized(
        "browser.site_setting.content_blocking.block",
        comment: "Site setting's menu item: block ads and trackers on the site.",
    ) }
    static var siteSettingContentBlockingAllow: String { BrowserAppLanguage.localized(
        "browser.site_setting.content_blocking.allow",
        comment: "Site setting's menu item: allow ads on the site.",
    ) }

    /// "Updated 2 days ago" under the filter lists.
    static func settingsFilterListsUpdated(_ date: Date) -> String {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .full
        return String(
            format: BrowserAppLanguage.localized(
                "browser.settings.privacy.filter_lists.updated",
                comment: "Settings: when the filter lists were last downloaded. Value: a relative time, such as 2 days ago.",
            ),
            formatter.localizedString(for: date, relativeTo: Date()),
        )
    }
}

// MARK: - BrowserStrings + Sharing

extension BrowserStrings {
    static var shareSpaceAction: String { BrowserAppLanguage.localized(
        "browser.share.space",
        comment: "Space menu item; publishes the Space's pinned tabs as a link.",
    ) }
    static var shareFolderAction: String { BrowserAppLanguage.localized(
        "browser.share.folder",
        comment: "Folder menu item; publishes the folder's tabs as a link.",
    ) }
    static var shareSignInTitle: String { BrowserAppLanguage.localized(
        "browser.share.sign_in.title",
        comment: "Alert title when sharing while signed out.",
    ) }
    static var shareSignInDetail: String { BrowserAppLanguage.localized(
        "browser.share.sign_in.detail",
        comment: "Alert detail when sharing while signed out.",
    ) }
    static var shareOpenSettings: String { BrowserAppLanguage.localized(
        "browser.share.open_settings",
        comment: "Button opening the account settings.",
    ) }
    static var shareNothingTitle: String { BrowserAppLanguage.localized(
        "browser.share.nothing.title",
        comment: "Alert title when a Space or folder has no web pages.",
    ) }
    static var shareNothingSpace: String { BrowserAppLanguage.localized(
        "browser.share.nothing.space",
        comment: "Alert detail for a Space without pinned web pages.",
    ) }
    static var shareNothingFolder: String { BrowserAppLanguage.localized(
        "browser.share.nothing.folder",
        comment: "Alert detail for a folder without web pages.",
    ) }
    static var shareConfirmTitleFormat: String { BrowserAppLanguage.localized(
        "browser.share.confirm.title",
        comment: "Alert title before publishing; the Space or folder name.",
    ) }
    static var shareConfirmSpaceFormat: String { BrowserAppLanguage.localized(
        "browser.share.confirm.space",
        comment: "What a Space link shows; a tab count.",
    ) }
    static var shareConfirmFolderFormat: String { BrowserAppLanguage.localized(
        "browser.share.confirm.folder",
        comment: "What a folder link shows; a tab count.",
    ) }
    static var shareConfirmUpdateFormat: String { BrowserAppLanguage.localized(
        "browser.share.confirm.update",
        comment: "Sharing again; the date of the earlier share.",
    ) }
    static var shareConfirmStop: String { BrowserAppLanguage.localized(
        "browser.share.confirm.stop",
        comment: "Where shared links are managed.",
    ) }
    static var shareConfirmAction: String { BrowserAppLanguage.localized(
        "browser.share.confirm.action",
        comment: "Button that publishes and copies the link.",
    ) }
    static var shareCancel: String { BrowserAppLanguage.localized("browser.share.cancel", comment: "Cancel button.") }
    static var shareCopiedTitleFormat: String { BrowserAppLanguage.localized(
        "browser.share.copied.title",
        comment: "Alert after publishing; the Space or folder name.",
    ) }
    static var shareDone: String { BrowserAppLanguage.localized(
        "browser.share.done",
        comment: "Button closing the alert.",
    ) }
    static var shareOpenLink: String { BrowserAppLanguage.localized(
        "browser.share.open_link",
        comment: "Button opening the shared page in a new tab.",
    ) }
    static var shareFailed: String { BrowserAppLanguage.localized(
        "browser.share.failed",
        comment: "Alert title when publishing fails.",
    ) }
    static var shareFailedDetail: String { BrowserAppLanguage.localized(
        "browser.share.failed.detail",
        comment: "Fallback error text for sharing.",
    ) }
    static var shareSignedOut: String { BrowserAppLanguage.localized(
        "browser.share.signed_out",
        comment: "Error when the account session ended.",
    ) }
    static var shareNotFound: String { BrowserAppLanguage.localized(
        "browser.share.not_found",
        comment: "Error for a missing shared link.",
    ) }
    static var shareAddUnavailable: String { BrowserAppLanguage.localized(
        "browser.share.add.unavailable",
        comment: "Alert when the window cannot take a shared Space.",
    ) }
    static var shareRemovedTitle: String { BrowserAppLanguage.localized(
        "browser.share.removed.title",
        comment: "Alert title for a link that no longer exists.",
    ) }
    static var shareRemovedDetail: String { BrowserAppLanguage.localized(
        "browser.share.removed.detail",
        comment: "Alert detail for a link that no longer exists.",
    ) }
    static var shareAddFailed: String { BrowserAppLanguage.localized(
        "browser.share.add.failed",
        comment: "Alert title when reading or adding a shared link fails.",
    ) }
    static var shareAddTitleFormat: String { BrowserAppLanguage.localized(
        "browser.share.add.title",
        comment: "Alert title before adding a shared Space or folder.",
    ) }
    static var shareAddSpaceFormat: String { BrowserAppLanguage.localized(
        "browser.share.add.space",
        comment: "Adding a shared Space; tab and folder counts.",
    ) }
    static var shareAddFolderFormat: String { BrowserAppLanguage.localized(
        "browser.share.add.folder",
        comment: "Adding a shared folder; counts and the current Space.",
    ) }
    static var shareAddSpaceAction: String { BrowserAppLanguage.localized(
        "browser.share.add.space_action",
        comment: "Button adding a shared Space.",
    ) }
    static var shareAddFolderAction: String { BrowserAppLanguage.localized(
        "browser.share.add.folder_action",
        comment: "Button adding a shared folder.",
    ) }
    static var shareAlreadyAdded: String { BrowserAppLanguage.localized(
        "browser.share.already_added",
        comment: "Alert when the shared Space was added before.",
    ) }
    static var shareOneTab: String { BrowserAppLanguage.localized(
        "browser.share.count.tab",
        comment: "Count of one tab.",
    ) }
    static var shareTabsFormat: String { BrowserAppLanguage.localized(
        "browser.share.count.tabs",
        comment: "Count of several tabs.",
    ) }
    static var shareOneFolder: String { BrowserAppLanguage.localized(
        "browser.share.count.folder",
        comment: "Count of one folder.",
    ) }
    static var shareFoldersFormat: String { BrowserAppLanguage.localized(
        "browser.share.count.folders",
        comment: "Count of several folders.",
    ) }
    static var shareTabsInFoldersFormat: String { BrowserAppLanguage.localized(
        "browser.share.count.tabs_in_folders",
        comment: "Tabs in folders, such as 7 tabs in 2 folders.",
    ) }
    static var shareKindSpace: String { BrowserAppLanguage.localized(
        "browser.share.kind.space",
        comment: "Kind of a shared link.",
    ) }
    static var shareKindFolder: String { BrowserAppLanguage.localized(
        "browser.share.kind.folder",
        comment: "Kind of a shared link.",
    ) }
    static var shareKindQuote: String { BrowserAppLanguage.localized(
        "browser.share.kind.quote",
        comment: "Kind of a shared link.",
    ) }
    static var shareKindEasel: String { BrowserAppLanguage.localized(
        "browser.share.kind.easel",
        comment: "Kind of a shared link.",
    ) }
    static var shareKindBoost: String { BrowserAppLanguage.localized(
        "browser.share.kind.boost",
        comment: "Kind of a shared link.",
    ) }
    static var shareSplitMenu: String { BrowserAppLanguage.localized(
        "browser.share.split.menu",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitTitle: String { BrowserAppLanguage.localized(
        "browser.share.split.title",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitFallback: String { BrowserAppLanguage.localized(
        "browser.share.split.fallback",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitConfirm: String { BrowserAppLanguage.localized(
        "browser.share.split.confirm",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitUpdate: String { BrowserAppLanguage.localized(
        "browser.share.split.update",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitAdd: String { BrowserAppLanguage.localized(
        "browser.share.split.add",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitUnavailable: String { BrowserAppLanguage.localized(
        "browser.share.split.unavailable",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitInvalid: String { BrowserAppLanguage.localized(
        "browser.share.split.invalid",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareSplitChanged: String { BrowserAppLanguage.localized(
        "browser.share.split.changed",
        comment: "Sharing a Split View by link.",
    ) }
    static var shareEaselAction: String { BrowserAppLanguage.localized(
        "browser.share.easel",
        comment: "Easel share menu item: publish a link anyone can view.",
    ) }
    static var shareBoostAction: String { BrowserAppLanguage.localized(
        "browser.share.boost",
        comment: "Boost menu item: publish a link others can add the Boost from.",
    ) }
    static var shareNothingEasel: String { BrowserAppLanguage.localized(
        "browser.share.nothing.easel",
        comment: "Alert detail when an empty Easel is shared.",
    ) }
    static var shareConfirmEasel: String { BrowserAppLanguage.localized(
        "browser.share.confirm.easel",
        comment: "What sharing an Easel shows, before publishing.",
    ) }
    static var shareConfirmBoostFormat: String { BrowserAppLanguage.localized(
        "browser.share.confirm.boost",
        comment: "What sharing a Boost shows, before publishing; the argument is its site.",
    ) }
    static var shareConfirmBoostScript: String { BrowserAppLanguage.localized(
        "browser.share.confirm.boost_script",
        comment: "Added when the shared Boost has JavaScript.",
    ) }
    static var shareAddBoostFormat: String { BrowserAppLanguage.localized(
        "browser.share.add.boost",
        comment: "Detail before adding a shared Boost; the argument is its site.",
    ) }
    static var shareAddBoostAction: String { BrowserAppLanguage.localized(
        "browser.share.add.boost_action",
        comment: "Button adding a shared Boost.",
    ) }
    static var shareAddBoostScriptTitleFormat: String { BrowserAppLanguage.localized(
        "browser.share.add.boost_script.title",
        comment: "Title of the question before adding a shared Boost with JavaScript; the argument is its site.",
    ) }
    static var shareAddBoostScriptDetailFormat: String { BrowserAppLanguage.localized(
        "browser.share.add.boost_script.detail",
        comment: "Warning before adding a shared Boost with JavaScript; the argument is its site.",
    ) }
    static var shareAddBoostWithScript: String { BrowserAppLanguage.localized(
        "browser.share.add.boost_with_script",
        comment: "Button adding a shared Boost with its JavaScript.",
    ) }
    static var shareAddBoostWithoutScript: String { BrowserAppLanguage.localized(
        "browser.share.add.boost_without_script",
        comment: "Button adding a shared Boost without its JavaScript.",
    ) }
    static var shareAddBoostUnavailable: String { BrowserAppLanguage.localized(
        "browser.share.add.boost_unavailable",
        comment: "Alert when a Boost link opens where Boosts cannot be added.",
    ) }
    static var shareUnavailableEasel: String { BrowserAppLanguage.localized(
        "browser.share.unavailable.easel",
        comment: "Alert title when the server does not take shared Easels yet.",
    ) }
    static var shareUnavailableBoost: String { BrowserAppLanguage.localized(
        "browser.share.unavailable.boost",
        comment: "Alert title when the server does not take shared Boosts yet.",
    ) }
    static var shareUnavailableDetail: String { BrowserAppLanguage.localized(
        "browser.share.unavailable.detail",
        comment: "Alert detail when the server does not take shared Easels or Boosts yet.",
    ) }
    static var boostShuffle: String { BrowserAppLanguage.localized(
        "browser.boost.shuffle",
        comment: "Boost menu item: random colors and font.",
    ) }
    static var settingsSharedLinksSection: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links",
        comment: "Settings section listing the account's links.",
    ) }
    static var settingsSharedLinksEmpty: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links.empty",
        comment: "Empty list of shared links.",
    ) }
    static var settingsSharedLinksLoading: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links.loading",
        comment: "Shared links are loading.",
    ) }
    static var settingsSharedLinksRetry: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links.retry",
        comment: "Button reloading the shared links.",
    ) }
    static var settingsSharedLinksCopy: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links.copy",
        comment: "Button copying a shared link.",
    ) }
    static var settingsSharedLinksStop: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links.stop",
        comment: "Button removing a shared link.",
    ) }
    static var settingsSharedLinksStopTitleFormat: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links.stop.title",
        comment: "Alert title before removing a link.",
    ) }
    static var settingsSharedLinksStopDetail: String { BrowserAppLanguage.localized(
        "browser.settings.shared_links.stop.detail",
        comment: "Alert detail before removing a link.",
    ) }

    static func shareTabCount(_ count: Int) -> String {
        count == 1 ? shareOneTab : String(format: shareTabsFormat, count)
    }

    static func shareFolderCount(_ count: Int) -> String {
        count == 1 ? shareOneFolder : String(format: shareFoldersFormat, count)
    }

    /// "7 tabs", or "7 tabs in 2 folders".
    static func shareContents(tabs: Int, folders: Int) -> String {
        folders == 0
            ? shareTabCount(tabs)
            : String(format: shareTabsInFoldersFormat, shareTabCount(tabs), shareFolderCount(folders))
    }

    static func shareKindName(_ kind: BrowserShareKind) -> String {
        switch kind {
        case .space: shareKindSpace
        case .folder: shareKindFolder
        case .quote: shareKindQuote
        case .easel: shareKindEasel
        case .boost: shareKindBoost
        case .split: shareSplitFallback
        }
    }

    static func shareNothingDetail(_ kind: BrowserShareKind) -> String {
        switch kind {
        case .folder: shareNothingFolder
        case .easel: shareNothingEasel
        default: shareNothingSpace
        }
    }

    /// Before an Easel or a Boost is shared: what the link shows, and when it was shared before.
    static func shareConfirmDocumentDetail(_ document: BrowserShareDocument, sharedOn: Date?) -> String {
        var lines =
            document.kind == .easel
                ? [shareConfirmEasel]
                : [String(format: shareConfirmBoostFormat, document.host ?? "")]
        if document.hasJavaScript {
            lines.append(shareConfirmBoostScript)
        }
        if let sharedOn {
            lines.append(String(
                format: shareConfirmUpdateFormat,
                sharedOn.formatted(date: .abbreviated, time: .omitted),
            ))
        }
        lines.append(shareConfirmStop)
        return lines.joined(separator: " ")
    }

    static func shareConfirmTitle(_ title: String) -> String { String(format: shareConfirmTitleFormat, title) }

    static func shareConfirmDetail(kind: BrowserShareKind, tabs: Int, sharedOn: Date?) -> String {
        let format = kind == .folder ? shareConfirmFolderFormat : shareConfirmSpaceFormat
        var lines = [String(format: format, shareTabCount(tabs))]
        if let sharedOn {
            lines.append(String(
                format: shareConfirmUpdateFormat,
                sharedOn.formatted(date: .abbreviated, time: .omitted),
            ))
        }
        lines.append(shareConfirmStop)
        return lines.joined(separator: " ")
    }

    static func shareCopiedTitle(_ title: String) -> String { String(format: shareCopiedTitleFormat, title) }

    static func shareCopiedDetail(_ url: String) -> String { url + "\n\n" + shareConfirmStop }

    static func shareAddTitle(_ title: String) -> String { String(format: shareAddTitleFormat, title) }

    static func shareAddDetail(kind: BrowserShareKind, tabs: Int, folders: Int, into spaceTitle: String?) -> String {
        let contents = shareContents(tabs: tabs, folders: folders)
        return kind == .folder
            ? String(format: shareAddFolderFormat, contents, spaceTitle ?? shareKindSpace)
            : String(format: shareAddSpaceFormat, contents)
    }

    static func settingsSharedLinksStopTitle(_ title: String) -> String {
        String(format: settingsSharedLinksStopTitleFormat, title)
    }
}
