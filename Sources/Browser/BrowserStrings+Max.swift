// BrowserStrings+Max.swift

import Foundation

// MARK: - BrowserStrings + Max

extension BrowserStrings {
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

    static var sidebarTidyTabsHelp: String { BrowserAppLanguage.localized(
        "browser.max.sidebar.tidy.help",
        comment: "Tooltip and accessibility label of the Tidy button.",
    ) }

    static var maxAnswerFailed: String { BrowserAppLanguage.localized(
        "browser.max.answer.failed",
        comment: "Shown when Apple Intelligence gave no answer.",
    ) }

    static var maxAnswerRefused: String { BrowserAppLanguage.localized(
        "browser.max.answer.refused",
        comment: "Shown when Apple Intelligence declined to answer.",
    ) }

    static var maxAskOnPageNoText: String { BrowserAppLanguage.localized(
        "browser.max.ask_on_page.no_text",
        comment: "Shown when the page has no text to answer from.",
    ) }

    static var menuTidyTodayTabs: String { BrowserAppLanguage.localized(
        "browser.max.menu.tidy_today_tabs",
        comment: "Command: sort the Space's Today tabs into groups (Tidy Tabs).",
    ) }
}
