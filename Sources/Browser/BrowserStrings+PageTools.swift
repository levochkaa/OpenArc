// BrowserStrings+PageTools.swift

import Foundation

// MARK: - BrowserStrings + PageTools

extension BrowserStrings {
    // MARK: Instant answers

    static func instantAnswerHighLow(_ high: String, low: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.instant_answer.high_low",
                comment: "Today's highest and lowest temperature in the command bar's weather answer.",
            ),
            high, low,
        )
    }

    static var instantAnswerCopied: String { BrowserAppLanguage.localized(
        "browser.instant_answer.copied",
        comment: "Shown on the command bar's answer after a click copied it.",
    ) }

    static var instantAnswerCopyHint: String { BrowserAppLanguage.localized(
        "browser.instant_answer.copy_hint",
        comment: "Tooltip of a command bar answer that a click copies.",
    ) }

    static var instantAnswerOpenHint: String { BrowserAppLanguage.localized(
        "browser.instant_answer.open_hint",
        comment: "Tooltip of a command bar answer that a click opens.",
    ) }

    static var weatherClear: String { BrowserAppLanguage.localized(
        "browser.weather.clear",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var weatherPartlyCloudy: String { BrowserAppLanguage.localized(
        "browser.weather.partly_cloudy",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var weatherCloudy: String { BrowserAppLanguage.localized(
        "browser.weather.cloudy",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var weatherFog: String { BrowserAppLanguage.localized(
        "browser.weather.fog",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var weatherDrizzle: String { BrowserAppLanguage.localized(
        "browser.weather.drizzle",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var weatherRain: String { BrowserAppLanguage.localized(
        "browser.weather.rain",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var weatherSnow: String { BrowserAppLanguage.localized(
        "browser.weather.snow",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var weatherThunderstorm: String { BrowserAppLanguage.localized(
        "browser.weather.thunderstorm",
        comment: "Weather condition in the command bar's weather answer.",
    ) }

    static var commandBarSearchMenu: String { BrowserAppLanguage.localized(
        "browser.command_bar.search_menu",
        comment: "Tooltip and accessibility label of the magnifier in the command bar's field, which opens a menu.",
    ) }

    static var commandBarSearchEngineSection: String { BrowserAppLanguage.localized(
        "browser.command_bar.search_engine_section",
        comment: "Section heading in the menu of the command bar's magnifier.",
    ) }

    static var commandBarRecentSearchesSection: String { BrowserAppLanguage.localized(
        "browser.command_bar.recent_searches_section",
        comment: "Section heading in the menu of the command bar's magnifier.",
    ) }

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

    static var menuRecentlyClosed: String { BrowserAppLanguage.localized(
        "browser.menu.recently_closed",
        comment: "Submenu and menu heading listing the latest closed tabs.",
    ) }

    static var menuRecentlyClosedEmpty: String { BrowserAppLanguage.localized(
        "browser.menu.recently_closed_empty",
        comment: "Disabled item in the Recently Closed menu when there are none.",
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

    static var readerUnavailable: String { BrowserAppLanguage.localized(
        "browser.reader.unavailable",
        comment: "Note at the page's corner when the page has no article to show in Reader.",
    ) }

    static var videoViewerNoVideo: String { BrowserAppLanguage.localized(
        "browser.video_viewer.no_video",
        comment: "Note at the page's corner when the video viewer finds no video.",
    ) }

    static var hideDistractingItemsHint: String { BrowserAppLanguage.localized(
        "browser.hide_items.hint",
        comment: "Note at the page's corner while Hide Distracting Items runs.",
    ) }

    static var highlightNoSelection: String { BrowserAppLanguage.localized(
        "browser.highlight.no_selection",
        comment: "Note at the page's corner when Highlight Selection finds no selected text.",
    ) }

    static func highlightAdded(_ title: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.highlight.added",
                comment: "Note at the page's corner after a highlight; the argument is the page's title, which is the note's.",
            ),
            title,
        )
    }

    static var backToSearchResultsNone: String { BrowserAppLanguage.localized(
        "browser.back_to_search_results.none",
        comment: "Note at the page's corner when Back to Search Results finds no results page.",
    ) }

    static var contextHighlight: String { BrowserAppLanguage.localized(
        "browser.context.highlight",
        comment: "Page context menu item on selected text: marks it and adds it to the page's note.",
    ) }

    // MARK: Notify Me

    static var menuWatchPage: String { BrowserAppLanguage.localized(
        "browser.menu.watch_page",
        comment: "Command: OpenArc checks the page and notifies when it changes the way the person describes.",
    ) }

    static var pageWatchTitle: String { BrowserAppLanguage.localized(
        "browser.page_watch.title",
        comment: "Title of the sheet that sets up a page watch.",
    ) }

    static var pageWatchIntro: String { BrowserAppLanguage.localized(
        "browser.page_watch.intro",
        comment: "Text under the Notify Me title.",
    ) }

    static var pageWatchQuestion: String { BrowserAppLanguage.localized(
        "browser.page_watch.question",
        comment: "Label above the field of the Notify Me sheet.",
    ) }

    static var pageWatchPlaceholder: String { BrowserAppLanguage.localized(
        "browser.page_watch.placeholder",
        comment: "Placeholder of the Notify Me field.",
    ) }

    static var pageWatchFrequency: String { BrowserAppLanguage.localized(
        "browser.page_watch.frequency",
        comment: "Label of the Notify Me frequency menu.",
    ) }

    static var pageWatchTime: String { BrowserAppLanguage.localized(
        "browser.page_watch.time",
        comment: "Label of the Notify Me time of day.",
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

    static var pageWatchWithoutIntelligence: String { BrowserAppLanguage.localized(
        "browser.page_watch.without_intelligence",
        comment: "Note in the Notify Me sheet when Apple Intelligence is unavailable.",
    ) }

    static var pageWatchChanged: String { BrowserAppLanguage.localized(
        "browser.page_watch.changed",
        comment: "Notification text when a watched page changed and Apple Intelligence is unavailable.",
    ) }

    static var pageWatchDone: String { BrowserAppLanguage.localized(
        "browser.page_watch.done",
        comment: "Button that saves the Notify Me watch.",
    ) }

    static var pageWatchCancel: String { BrowserAppLanguage.localized(
        "browser.page_watch.cancel",
        comment: "Button that closes a page tool sheet without saving.",
    ) }

    static var pageWatchStop: String { BrowserAppLanguage.localized(
        "browser.page_watch.stop",
        comment: "Button that removes the page's watch.",
    ) }

    // MARK: Boost from a description

    static var menuDescribeBoost: String { BrowserAppLanguage.localized(
        "browser.menu.describe_boost",
        comment: "Command: Apple Intelligence writes a Boost from what the person describes.",
    ) }

    static var boostDescriptionTitle: String { BrowserAppLanguage.localized(
        "browser.boost_description.title",
        comment: "Title of the sheet that writes a Boost from a description.",
    ) }

    static func boostDescriptionIntro(_ host: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.boost_description.intro",
                comment: "Text under the title; the argument is the site's host.",
            ),
            host,
        )
    }

    static var boostDescriptionPlaceholder: String { BrowserAppLanguage.localized(
        "browser.boost_description.placeholder",
        comment: "Placeholder of the Boost description field.",
    ) }

    static var boostDescriptionCreate: String { BrowserAppLanguage.localized(
        "browser.boost_description.create",
        comment: "Button that writes the Boost.",
    ) }

    static var boostDescriptionBack: String { BrowserAppLanguage.localized(
        "browser.boost_description.back",
        comment: "Button that goes back to the kinds of Boosts.",
    ) }

    static var boostDescriptionWorking: String { BrowserAppLanguage.localized(
        "browser.boost_description.working",
        comment: "Status while Apple Intelligence writes the Boost.",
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

    static var settingsAdaptiveDarkMode: String { BrowserAppLanguage.localized(
        "browser.settings.general.adaptive_dark_mode",
        comment: "Setting: websites show dark while the appearance is dark.",
    ) }

    static var settingsAdaptiveDarkModeDetail: String { BrowserAppLanguage.localized(
        "browser.settings.general.adaptive_dark_mode.detail",
        comment: "Adaptive Dark Mode setting description.",
    ) }
}
