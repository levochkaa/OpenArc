// BrowserStrings+PageTools.swift

import Foundation

// MARK: - BrowserStrings + PageTools

extension BrowserStrings {
    // MARK: Instant answers

    // MARK: Page tools

    static var menuBackToSearchResults: String { BrowserAppLanguage.localized(
        "browser.menu.back_to_search_results",
        comment: "Command: goes back in the tab's history to the latest search results page.",
    ) }

    static var menuToggleReader: String { BrowserAppLanguage.localized(
        "browser.menu.toggle_reader",
        comment: "Command: shows the page's article in Reader, or hides Reader.",
    ) }

    static var menuSummarizePage: String { BrowserAppLanguage.localized(
        "browser.menu.summarize_page",
        comment: "Command: Apple Intelligence summarizes the page on screen.",
    ) }

    static var menuShowMobileTabs: String { BrowserAppLanguage.localized(
        "browser.menu.show_mobile_tabs",
        comment: "Command: opens the Library at the tabs open on the person's iPhone and iPad.",
    ) }

    static var menuHideDistractingItems: String { BrowserAppLanguage.localized(
        "browser.menu.hide_distracting_items",
        comment: "Command: click parts of the page to hide them on this site.",
    ) }

    static var menuToggleVideoViewer: String { BrowserAppLanguage.localized(
        "browser.menu.toggle_video_viewer",
        comment: "Command: shows the page's video alone over the page.",
    ) }

    static var menuHighlightSelection: String { BrowserAppLanguage.localized(
        "browser.menu.highlight_selection",
        comment: "Command: marks the selected text on the page and adds it to the page's note.",
    ) }

    static var menuToggleSiteDarkMode: String { BrowserAppLanguage.localized(
        "browser.menu.toggle_site_dark_mode",
        comment: "Command: turns Adaptive Dark Mode on, or off or back on for the shown site.",
    ) }

    static var readerSummarize: String { BrowserAppLanguage.localized(
        "browser.reader.summarize",
        comment: "Button at the top of Reader that asks Apple Intelligence for a summary.",
    ) }

    static var readerSummary: String { BrowserAppLanguage.localized(
        "browser.reader.summary",
        comment: "Heading of the summary at the top of Reader and on the summary card.",
    ) }

    static var readerClose: String { BrowserAppLanguage.localized(
        "browser.reader.close",
        comment: "Tooltip of Reader's and the video viewer's close button.",
    ) }

    static var readerAppearance: String { BrowserAppLanguage.localized(
        "browser.reader.appearance",
        comment: "Tooltip of Reader's Aa button with themes, fonts and text size.",
    ) }

    static var readerThemeLight: String { BrowserAppLanguage.localized(
        "browser.reader.theme.light",
        comment: "Reader theme name.",
    ) }

    static var readerThemeSepia: String { BrowserAppLanguage.localized(
        "browser.reader.theme.sepia",
        comment: "Reader theme name.",
    ) }

    static var readerThemeGray: String { BrowserAppLanguage.localized(
        "browser.reader.theme.gray",
        comment: "Reader theme name.",
    ) }

    static var readerThemeDark: String { BrowserAppLanguage.localized(
        "browser.reader.theme.dark",
        comment: "Reader theme name.",
    ) }

    // MARK: Notify Me

    static var menuWatchPage: String { BrowserAppLanguage.localized(
        "browser.menu.watch_page",
        comment: "Command: OpenArc checks the page and notifies when it changes the way the person describes.",
    ) }

    static var pageWatchHourly: String { BrowserAppLanguage.localized(
        "browser.page_watch.hourly",
        comment: "Notify Me frequency.",
    ) }

    static var pageWatchEverySixHours: String { BrowserAppLanguage.localized(
        "browser.page_watch.every_six_hours",
        comment: "Notify Me frequency.",
    ) }

    static var pageWatchDaily: String { BrowserAppLanguage.localized(
        "browser.page_watch.daily",
        comment: "Notify Me frequency.",
    ) }

    static var pageWatchChecksHourly: String { BrowserAppLanguage.localized(
        "browser.page_watch.checks_hourly",
        comment: "Notify Me schedule line.",
    ) }

    static var pageWatchChecksEverySixHours: String { BrowserAppLanguage.localized(
        "browser.page_watch.checks_every_six_hours",
        comment: "Notify Me schedule line.",
    ) }

    static func pageWatchChecksDaily(_ time: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.page_watch.checks_daily",
                comment: "Notify Me schedule line; the argument is a time of day.",
            ),
            time,
        )
    }

    static var pageWatchChanged: String { BrowserAppLanguage.localized(
        "browser.page_watch.changed",
        comment: "Notification text when a watched page changed and Apple Intelligence is unavailable.",
    ) }

    // MARK: Boost from a description

    static var menuDescribeBoost: String { BrowserAppLanguage.localized(
        "browser.menu.describe_boost",
        comment: "Command: Apple Intelligence writes a Boost from what the person describes.",
    ) }

    static var boostDescriptionEmpty: String { BrowserAppLanguage.localized(
        "browser.boost_description.empty",
        comment: "Status when the model wrote neither CSS nor JavaScript.",
    ) }

    static var boostIdeaProductivity: String { BrowserAppLanguage.localized(
        "browser.boost_idea.productivity",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    ) }

    static var boostIdeaProductivityDetail: String { BrowserAppLanguage.localized(
        "browser.boost_idea.productivity_detail",
        comment: "Detail of a kind of Boost.",
    ) }

    static var boostIdeaFocus: String { BrowserAppLanguage.localized(
        "browser.boost_idea.focus",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    ) }

    static var boostIdeaFocusDetail: String { BrowserAppLanguage.localized(
        "browser.boost_idea.focus_detail",
        comment: "Detail of a kind of Boost.",
    ) }

    static var boostIdeaCreative: String { BrowserAppLanguage.localized(
        "browser.boost_idea.creative",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    ) }

    static var boostIdeaCreativeDetail: String { BrowserAppLanguage.localized(
        "browser.boost_idea.creative_detail",
        comment: "Detail of a kind of Boost.",
    ) }

    static var boostIdeaDevelop: String { BrowserAppLanguage.localized(
        "browser.boost_idea.develop",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    ) }

    static var boostIdeaDevelopDetail: String { BrowserAppLanguage.localized(
        "browser.boost_idea.develop_detail",
        comment: "Detail of a kind of Boost.",
    ) }

    static var boostExampleReadingTime: String { BrowserAppLanguage.localized(
        "browser.boost_example.reading_time",
        comment: "Example Boost request.",
    ) }

    static var boostExampleCitation: String { BrowserAppLanguage.localized(
        "browser.boost_example.citation",
        comment: "Example Boost request.",
    ) }

    static var boostExampleWordCount: String { BrowserAppLanguage.localized(
        "browser.boost_example.word_count",
        comment: "Example Boost request.",
    ) }

    static var boostExampleHideComments: String { BrowserAppLanguage.localized(
        "browser.boost_example.hide_comments",
        comment: "Example Boost request.",
    ) }

    static var boostExampleHideSidebars: String { BrowserAppLanguage.localized(
        "browser.boost_example.hide_sidebars",
        comment: "Example Boost request.",
    ) }

    static var boostExampleGrayscale: String { BrowserAppLanguage.localized(
        "browser.boost_example.grayscale",
        comment: "Example Boost request.",
    ) }

    static var boostExampleRoundedImages: String { BrowserAppLanguage.localized(
        "browser.boost_example.rounded_images",
        comment: "Example Boost request.",
    ) }

    static var boostExampleSerifText: String { BrowserAppLanguage.localized(
        "browser.boost_example.serif_text",
        comment: "Example Boost request.",
    ) }

    static var boostExamplePastel: String { BrowserAppLanguage.localized(
        "browser.boost_example.pastel",
        comment: "Example Boost request.",
    ) }

    static var boostExampleOutlineElements: String { BrowserAppLanguage.localized(
        "browser.boost_example.outline_elements",
        comment: "Example Boost request.",
    ) }

    static var boostExampleShowImageSizes: String { BrowserAppLanguage.localized(
        "browser.boost_example.show_image_sizes",
        comment: "Example Boost request.",
    ) }

    static var boostExampleShowHeadings: String { BrowserAppLanguage.localized(
        "browser.boost_example.show_headings",
        comment: "Example Boost request.",
    ) }
}
