// BrowserStrings+Max.swift

import Foundation

// MARK: - BrowserStrings + Max

extension BrowserStrings {
    static let maxPaneTitle = NSLocalizedString(
        "browser.max.title",
        comment: "Settings tab and banner word for Max, the Apple Intelligence features.",
    )

    static let maxBannerAccessibilityLabel = NSLocalizedString(
        "browser.max.banner",
        comment: "Accessibility label of the Max settings banner.",
    )

    static let maxIntro = NSLocalizedString(
        "browser.max.intro",
        comment: "Intro text of the Max settings pane.",
    )

    static let maxEnable = NSLocalizedString(
        "browser.max.enable",
        comment: "Row title before the Turn On All button.",
    )

    static let maxTurnOnAll = NSLocalizedString(
        "browser.max.turn_on_all",
        comment: "Button that turns on every Max feature.",
    )

    static let maxTurnOffAll = NSLocalizedString(
        "browser.max.turn_off_all",
        comment: "Button that turns off every Max feature.",
    )

    static let maxEnableFutureFeatures = NSLocalizedString(
        "browser.max.future_features",
        comment: "Toggle: new Max features in later versions turn on by themselves.",
    )

    static let maxOpenAppleIntelligenceSettings = NSLocalizedString(
        "browser.max.open_system_settings",
        comment: "Button that opens System Settings at Apple Intelligence.",
    )

    static let maxUnavailableNotEnabled = NSLocalizedString(
        "browser.max.unavailable.not_enabled",
        comment: "Shown when Apple Intelligence is off.",
    )

    static let maxUnavailableNotReady = NSLocalizedString(
        "browser.max.unavailable.not_ready",
        comment: "Shown while the Apple Intelligence model downloads.",
    )

    static let maxUnavailableNotEligible = NSLocalizedString(
        "browser.max.unavailable.not_eligible",
        comment: "Shown on a Mac that cannot run Apple Intelligence.",
    )

    static let maxPrivacyFooter = NSLocalizedString(
        "browser.max.privacy",
        comment: "Footer of the Max settings pane.",
    )

    static let maxTidyTabs = NSLocalizedString(
        "browser.max.tidy_tabs",
        comment: "Max feature name.",
    )

    static let maxTidyTabsDetail = NSLocalizedString(
        "browser.max.tidy_tabs.detail",
        comment: "Max feature description.",
    )

    static let maxInstantLinks = NSLocalizedString(
        "browser.max.instant_links",
        comment: "Max feature name.",
    )

    static let maxInstantLinksDetail = NSLocalizedString(
        "browser.max.instant_links.detail",
        comment: "Max feature description.",
    )

    static let maxFiveSecondPreviews = NSLocalizedString(
        "browser.max.previews",
        comment: "Max feature name.",
    )

    static let maxFiveSecondPreviewsDetail = NSLocalizedString(
        "browser.max.previews.detail",
        comment: "Max feature description.",
    )

    static let maxAskOnPage = NSLocalizedString(
        "browser.max.ask_on_page",
        comment: "Max feature name.",
    )

    static let maxAskOnPageDetail = NSLocalizedString(
        "browser.max.ask_on_page.detail",
        comment: "Max feature description.",
    )

    static let maxTidyTabTitles = NSLocalizedString(
        "browser.max.tidy_titles",
        comment: "Max feature name.",
    )

    static let maxTidyTabTitlesDetail = NSLocalizedString(
        "browser.max.tidy_titles.detail",
        comment: "Max feature description.",
    )

    static let maxTidyDownloads = NSLocalizedString(
        "browser.max.tidy_downloads",
        comment: "Max feature name.",
    )

    static let maxTidyDownloadsDetail = NSLocalizedString(
        "browser.max.tidy_downloads.detail",
        comment: "Max feature description.",
    )

    static let maxAskAI = NSLocalizedString(
        "browser.max.ask_ai",
        comment: "Max setting name: an Ask row in the command bar that opens the question with an AI assistant.",
    )

    static func maxAskAIDetail(_ provider: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.max.ask_ai.detail",
                comment: "Max setting description. %@ is the AI assistant chosen in Settings › Profiles, such as ChatGPT.",
            ),
            provider,
        )
    }

    static let maxDownloadRenamedTo = NSLocalizedString(
        "browser.max.download_renamed",
        comment: "Tidy Downloads card heading before the new file name.",
    )

    static let maxDownloadRenameUndo = NSLocalizedString(
        "browser.max.download_renamed.undo",
        comment: "Tidy Downloads card button: give the file its old name back.",
    )

    static let maxDownloadRenameDismiss = NSLocalizedString(
        "browser.max.download_renamed.dismiss",
        comment: "Tidy Downloads card button: close the card.",
    )

    static let maxPreviewLoading = NSLocalizedString(
        "browser.max.preview.loading",
        comment: "Accessibility label of a link preview while its summary is written.",
    )

    static let maxPreviewFailed = NSLocalizedString(
        "browser.max.preview.failed",
        comment: "Link preview text when the page could not be summarized.",
    )

    static let maxPreviewShare = NSLocalizedString(
        "browser.max.preview.share",
        comment: "Accessibility label and tooltip of the share button on a link preview's summary.",
    )

    static let maxPreviewCopySummary = NSLocalizedString(
        "browser.max.preview.copy_summary",
        comment: "Share menu item: copy a link preview's summary as text with its link.",
    )

    static let maxPreviewCopyImage = NSLocalizedString(
        "browser.max.preview.copy_image",
        comment: "Share menu item: copy a link preview's card as an image.",
    )

    static let sidebarTidyTabs = NSLocalizedString(
        "browser.max.sidebar.tidy",
        comment: "Sidebar button left of Clear that sorts Today tabs into groups. Short, like Clear.",
    )

    static let sidebarTidyTabsHelp = NSLocalizedString(
        "browser.max.sidebar.tidy.help",
        comment: "Tooltip and accessibility label of the Tidy button.",
    )

    static let sidebarUngroupTabs = NSLocalizedString(
        "browser.max.sidebar.ungroup",
        comment: "Menu item on a Today group heading: remove the heading, keep the tabs.",
    )

    static let sidebarArchiveGroupTabs = NSLocalizedString(
        "browser.max.sidebar.archive_group",
        comment: "Menu item on a Today group heading: archive the group's tabs.",
    )

    static let maxRenameHint = NSLocalizedString(
        "browser.max.rename_hint",
        comment: "Caption under a pinned tab Tidy Tab Titles just renamed.",
    )

    static let maxAnswerThinking = NSLocalizedString(
        "browser.max.answer.thinking",
        comment: "Shown in the command bar until the first words of the answer arrive.",
    )

    static let maxAnswerWriting = NSLocalizedString(
        "browser.max.answer.writing",
        comment: "Caption above an answer Apple Intelligence is still writing.",
    )

    static let maxAnswerCaption = NSLocalizedString(
        "browser.max.answer.caption",
        comment: "Caption above a finished answer in the command bar and under Find.",
    )

    static let maxAnswerFailed = NSLocalizedString(
        "browser.max.answer.failed",
        comment: "Shown when Apple Intelligence gave no answer.",
    )

    static let maxAnswerRefused = NSLocalizedString(
        "browser.max.answer.refused",
        comment: "Shown when Apple Intelligence declined to answer.",
    )

    static func maxAskOnPageRow(_ value0: String) -> String {
        String(format: NSLocalizedString(
            "browser.max.ask_on_page.row",
            comment: "Row under Find on Page; %@ is the typed question.",
        ), value0)
    }

    static let maxAskOnPageNoText = NSLocalizedString(
        "browser.max.ask_on_page.no_text",
        comment: "Shown when the page has no text to answer from.",
    )

    static let menuTidyTodayTabs = NSLocalizedString(
        "browser.max.menu.tidy_today_tabs",
        comment: "Command: sort the Space's Today tabs into groups (Tidy Tabs).",
    )

    static let maxPictureSearching = NSLocalizedString(
        "browser.max.picture.searching",
        comment: "Tiny text in the Instant Links picture in Settings: a tab looking for the top result.",
    )

    static let maxPictureQuestion = NSLocalizedString(
        "browser.max.picture.question",
        comment: "Tiny sample question typed into Find in the Ask on Page picture.",
    )

    static let maxPictureTabTitle = NSLocalizedString(
        "browser.max.picture.tab_title",
        comment: "Tiny sample tidied tab title in the Tidy Tab Titles picture.",
    )

    static let maxPictureRenamedFile = NSLocalizedString(
        "browser.max.picture.renamed_file",
        comment: "Tiny sample renamed file in the Tidy Downloads picture.",
    )

    static let maxPictureAsk = NSLocalizedString(
        "browser.max.picture.ask",
        comment: "Tiny placeholder after the chip in the command bar picture.",
    )

    static let tabMoveToFolderAction = NSLocalizedString(
        "browser.today_folder.move_to",
        comment: "Tab menu: submenu listing the Space's folders in Today to move the tab into.",
    )

    static let tabRemoveFromFolderAction = NSLocalizedString(
        "browser.today_folder.remove_tab",
        comment: "Tab menu: take the tab out of its folder in Today.",
    )

    static let tabRemoveFromGroupAction = NSLocalizedString(
        "browser.today_folder.remove_from_group",
        comment: "Tab menu: take the tab out of its Tidy Tabs group in Today.",
    )

    static let sidebarRemoveTodayFolder = NSLocalizedString(
        "browser.today_folder.remove",
        comment: "Folder menu in Today: remove the folder and keep its tabs.",
    )

    static let sidebarArchiveFolderTabs = NSLocalizedString(
        "browser.today_folder.archive",
        comment: "Folder menu in Today: archive the folder's tabs.",
    )
}
