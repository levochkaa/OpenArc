// BrowserStrings+Max.swift

import Foundation

// MARK: - BrowserStrings + Max

extension BrowserStrings {
    static var maxPaneTitle: String { BrowserAppLanguage.localized(
        "browser.max.title",
        comment: "Settings tab and banner word for Max, the Apple Intelligence features.",
    ) }

    static var maxBannerAccessibilityLabel: String { BrowserAppLanguage.localized(
        "browser.max.banner",
        comment: "Accessibility label of the Max settings banner.",
    ) }

    static var maxIntro: String { BrowserAppLanguage.localized(
        "browser.max.intro",
        comment: "Intro text of the Max settings pane.",
    ) }

    static var maxEnable: String { BrowserAppLanguage.localized(
        "browser.max.enable",
        comment: "Row title before the Turn On All button.",
    ) }

    static var maxTurnOnAll: String { BrowserAppLanguage.localized(
        "browser.max.turn_on_all",
        comment: "Button that turns on every Max feature.",
    ) }

    static var maxTurnOffAll: String { BrowserAppLanguage.localized(
        "browser.max.turn_off_all",
        comment: "Button that turns off every Max feature.",
    ) }

    static var maxEnableFutureFeatures: String { BrowserAppLanguage.localized(
        "browser.max.future_features",
        comment: "Toggle: new Max features in later versions turn on by themselves.",
    ) }

    static var maxOpenAppleIntelligenceSettings: String { BrowserAppLanguage.localized(
        "browser.max.open_system_settings",
        comment: "Button that opens System Settings at Apple Intelligence.",
    ) }

    static var maxUnavailableNotEnabled: String { BrowserAppLanguage.localized(
        "browser.max.unavailable.not_enabled",
        comment: "Shown when Apple Intelligence is off.",
    ) }

    static var maxUnavailableNotReady: String { BrowserAppLanguage.localized(
        "browser.max.unavailable.not_ready",
        comment: "Shown while the Apple Intelligence model downloads.",
    ) }

    static var maxUnavailableNotEligible: String { BrowserAppLanguage.localized(
        "browser.max.unavailable.not_eligible",
        comment: "Shown on a Mac that cannot run Apple Intelligence.",
    ) }

    static var maxPrivacyFooter: String { BrowserAppLanguage.localized(
        "browser.max.privacy",
        comment: "Footer of the Max settings pane.",
    ) }

    static var maxTidyTabs: String { BrowserAppLanguage.localized(
        "browser.max.tidy_tabs",
        comment: "Max feature name.",
    ) }

    static var maxTidyTabsDetail: String { BrowserAppLanguage.localized(
        "browser.max.tidy_tabs.detail",
        comment: "Max feature description.",
    ) }

    static var maxInstantLinks: String { BrowserAppLanguage.localized(
        "browser.max.instant_links",
        comment: "Max feature name.",
    ) }

    static var maxInstantLinksDetail: String { BrowserAppLanguage.localized(
        "browser.max.instant_links.detail",
        comment: "Max feature description.",
    ) }

    static var maxFiveSecondPreviews: String { BrowserAppLanguage.localized(
        "browser.max.previews",
        comment: "Max feature name.",
    ) }

    static var maxFiveSecondPreviewsDetail: String { BrowserAppLanguage.localized(
        "browser.max.previews.detail",
        comment: "Max feature description.",
    ) }

    static var maxAskOnPage: String { BrowserAppLanguage.localized(
        "browser.max.ask_on_page",
        comment: "Max feature name.",
    ) }

    static var maxAskOnPageDetail: String { BrowserAppLanguage.localized(
        "browser.max.ask_on_page.detail",
        comment: "Max feature description.",
    ) }

    static var maxTidyTabTitles: String { BrowserAppLanguage.localized(
        "browser.max.tidy_titles",
        comment: "Max feature name.",
    ) }

    static var maxTidyTabTitlesDetail: String { BrowserAppLanguage.localized(
        "browser.max.tidy_titles.detail",
        comment: "Max feature description.",
    ) }

    static var maxTidyDownloads: String { BrowserAppLanguage.localized(
        "browser.max.tidy_downloads",
        comment: "Max feature name.",
    ) }

    static var maxTidyDownloadsDetail: String { BrowserAppLanguage.localized(
        "browser.max.tidy_downloads.detail",
        comment: "Max feature description.",
    ) }

    static var maxAskAI: String { BrowserAppLanguage.localized(
        "browser.max.ask_ai",
        comment: "Max setting name: an Ask row in the command bar that opens the question with an AI assistant.",
    ) }

    static func maxAskAIDetail(_ provider: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.max.ask_ai.detail",
                comment: "Max setting description. %@ is the AI assistant chosen in Settings › Profiles, such as ChatGPT.",
            ),
            provider,
        )
    }

    static var maxDownloadRenamedTo: String { BrowserAppLanguage.localized(
        "browser.max.download_renamed",
        comment: "Tidy Downloads card heading before the new file name.",
    ) }

    static var maxDownloadRenameUndo: String { BrowserAppLanguage.localized(
        "browser.max.download_renamed.undo",
        comment: "Tidy Downloads card button: give the file its old name back.",
    ) }

    static var maxDownloadRenameDismiss: String { BrowserAppLanguage.localized(
        "browser.max.download_renamed.dismiss",
        comment: "Tidy Downloads card button: close the card.",
    ) }

    static var maxPreviewLoading: String { BrowserAppLanguage.localized(
        "browser.max.preview.loading",
        comment: "Accessibility label of a link preview while its summary is written.",
    ) }

    static var maxPreviewFailed: String { BrowserAppLanguage.localized(
        "browser.max.preview.failed",
        comment: "Link preview text when the page could not be summarized.",
    ) }

    static var maxPreviewShare: String { BrowserAppLanguage.localized(
        "browser.max.preview.share",
        comment: "Accessibility label and tooltip of the share button on a link preview's summary.",
    ) }

    static var maxPreviewCopySummary: String { BrowserAppLanguage.localized(
        "browser.max.preview.copy_summary",
        comment: "Share menu item: copy a link preview's summary as text with its link.",
    ) }

    static var maxPreviewCopyImage: String { BrowserAppLanguage.localized(
        "browser.max.preview.copy_image",
        comment: "Share menu item: copy a link preview's card as an image.",
    ) }

    static var sidebarTidyTabs: String { BrowserAppLanguage.localized(
        "browser.max.sidebar.tidy",
        comment: "Sidebar button left of Clear that sorts Today tabs into groups. Short, like Clear.",
    ) }

    static var sidebarTidyTabsHelp: String { BrowserAppLanguage.localized(
        "browser.max.sidebar.tidy.help",
        comment: "Tooltip and accessibility label of the Tidy button.",
    ) }

    static var sidebarUngroupTabs: String { BrowserAppLanguage.localized(
        "browser.max.sidebar.ungroup",
        comment: "Menu item on a Today group heading: remove the heading, keep the tabs.",
    ) }

    static var sidebarArchiveGroupTabs: String { BrowserAppLanguage.localized(
        "browser.max.sidebar.archive_group",
        comment: "Menu item on a Today group heading: archive the group's tabs.",
    ) }

    static var maxRenameHint: String { BrowserAppLanguage.localized(
        "browser.max.rename_hint",
        comment: "Caption under a pinned tab Tidy Tab Titles just renamed.",
    ) }

    static var maxAnswerThinking: String { BrowserAppLanguage.localized(
        "browser.max.answer.thinking",
        comment: "Shown in the command bar until the first words of the answer arrive.",
    ) }

    static var maxAnswerWriting: String { BrowserAppLanguage.localized(
        "browser.max.answer.writing",
        comment: "Caption above an answer Apple Intelligence is still writing.",
    ) }

    static var maxAnswerCaption: String { BrowserAppLanguage.localized(
        "browser.max.answer.caption",
        comment: "Caption above a finished answer in the command bar and under Find.",
    ) }

    static var maxAnswerFailed: String { BrowserAppLanguage.localized(
        "browser.max.answer.failed",
        comment: "Shown when Apple Intelligence gave no answer.",
    ) }

    static var maxAnswerRefused: String { BrowserAppLanguage.localized(
        "browser.max.answer.refused",
        comment: "Shown when Apple Intelligence declined to answer.",
    ) }

    static func maxAskOnPageRow(_ value0: String) -> String {
        String(format: BrowserAppLanguage.localized(
            "browser.max.ask_on_page.row",
            comment: "Row under Find on Page; %@ is the typed question.",
        ), value0)
    }

    static var maxAskOnPageNoText: String { BrowserAppLanguage.localized(
        "browser.max.ask_on_page.no_text",
        comment: "Shown when the page has no text to answer from.",
    ) }

    static var menuTidyTodayTabs: String { BrowserAppLanguage.localized(
        "browser.max.menu.tidy_today_tabs",
        comment: "Command: sort the Space's Today tabs into groups (Tidy Tabs).",
    ) }

    static var maxPictureSearching: String { BrowserAppLanguage.localized(
        "browser.max.picture.searching",
        comment: "Tiny text in the Instant Links picture in Settings: a tab looking for the top result.",
    ) }

    static var maxPictureQuestion: String { BrowserAppLanguage.localized(
        "browser.max.picture.question",
        comment: "Tiny sample question typed into Find in the Ask on Page picture.",
    ) }

    static var maxPictureTabTitle: String { BrowserAppLanguage.localized(
        "browser.max.picture.tab_title",
        comment: "Tiny sample tidied tab title in the Tidy Tab Titles picture.",
    ) }

    static var maxPictureRenamedFile: String { BrowserAppLanguage.localized(
        "browser.max.picture.renamed_file",
        comment: "Tiny sample renamed file in the Tidy Downloads picture.",
    ) }

    static var maxPictureAsk: String { BrowserAppLanguage.localized(
        "browser.max.picture.ask",
        comment: "Tiny placeholder after the chip in the command bar picture.",
    ) }

    static var tabMoveToFolderAction: String { BrowserAppLanguage.localized(
        "browser.today_folder.move_to",
        comment: "Tab menu: submenu listing the Space's folders in Today to move the tab into.",
    ) }

    static var tabRemoveFromFolderAction: String { BrowserAppLanguage.localized(
        "browser.today_folder.remove_tab",
        comment: "Tab menu: take the tab out of its folder in Today.",
    ) }

    static var tabRemoveFromGroupAction: String { BrowserAppLanguage.localized(
        "browser.today_folder.remove_from_group",
        comment: "Tab menu: take the tab out of its Tidy Tabs group in Today.",
    ) }

    static var sidebarRemoveTodayFolder: String { BrowserAppLanguage.localized(
        "browser.today_folder.remove",
        comment: "Folder menu in Today: remove the folder and keep its tabs.",
    ) }

    static var sidebarArchiveFolderTabs: String { BrowserAppLanguage.localized(
        "browser.today_folder.archive",
        comment: "Folder menu in Today: archive the folder's tabs.",
    ) }
}
