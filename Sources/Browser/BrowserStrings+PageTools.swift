// BrowserStrings+PageTools.swift

import Foundation

// MARK: - BrowserStrings + PageTools

extension BrowserStrings {
    // MARK: Instant answers

    static func instantAnswerHighLow(_ high: String, low: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.instant_answer.high_low",
                comment: "Today's highest and lowest temperature in the command bar's weather answer.",
            ),
            high, low,
        )
    }

    static let instantAnswerCopied = NSLocalizedString(
        "browser.instant_answer.copied",
        comment: "Shown on the command bar's answer after a click copied it.",
    )

    static let instantAnswerCopyHint = NSLocalizedString(
        "browser.instant_answer.copy_hint",
        comment: "Tooltip of a command bar answer that a click copies.",
    )

    static let instantAnswerOpenHint = NSLocalizedString(
        "browser.instant_answer.open_hint",
        comment: "Tooltip of a command bar answer that a click opens.",
    )

    static let weatherClear = NSLocalizedString(
        "browser.weather.clear",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let weatherPartlyCloudy = NSLocalizedString(
        "browser.weather.partly_cloudy",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let weatherCloudy = NSLocalizedString(
        "browser.weather.cloudy",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let weatherFog = NSLocalizedString(
        "browser.weather.fog",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let weatherDrizzle = NSLocalizedString(
        "browser.weather.drizzle",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let weatherRain = NSLocalizedString(
        "browser.weather.rain",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let weatherSnow = NSLocalizedString(
        "browser.weather.snow",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let weatherThunderstorm = NSLocalizedString(
        "browser.weather.thunderstorm",
        comment: "Weather condition in the command bar's weather answer.",
    )

    static let commandBarSearchMenu = NSLocalizedString(
        "browser.command_bar.search_menu",
        comment: "Tooltip and accessibility label of the magnifier in the command bar's field, which opens a menu.",
    )

    static let commandBarSearchEngineSection = NSLocalizedString(
        "browser.command_bar.search_engine_section",
        comment: "Section heading in the menu of the command bar's magnifier.",
    )

    static let commandBarRecentSearchesSection = NSLocalizedString(
        "browser.command_bar.recent_searches_section",
        comment: "Section heading in the menu of the command bar's magnifier.",
    )

    // MARK: Page tools

    static let menuBackToSearchResults = NSLocalizedString(
        "browser.menu.back_to_search_results",
        comment: "Command: goes back in the tab's history to the latest search results page.",
    )

    static let menuToggleReader = NSLocalizedString(
        "browser.menu.toggle_reader",
        comment: "Command: shows the page's article in Reader, or hides Reader.",
    )

    static let menuSummarizePage = NSLocalizedString(
        "browser.menu.summarize_page",
        comment: "Command: Apple Intelligence summarizes the page on screen.",
    )

    static let menuShowMobileTabs = NSLocalizedString(
        "browser.menu.show_mobile_tabs",
        comment: "Command: opens the Library at the tabs open on the person's iPhone and iPad.",
    )

    static let menuHideDistractingItems = NSLocalizedString(
        "browser.menu.hide_distracting_items",
        comment: "Command: click parts of the page to hide them on this site.",
    )

    static let menuToggleVideoViewer = NSLocalizedString(
        "browser.menu.toggle_video_viewer",
        comment: "Command: shows the page's video alone over the page.",
    )

    static let menuHighlightSelection = NSLocalizedString(
        "browser.menu.highlight_selection",
        comment: "Command: marks the selected text on the page and adds it to the page's note.",
    )

    static let menuToggleSiteDarkMode = NSLocalizedString(
        "browser.menu.toggle_site_dark_mode",
        comment: "Command: turns Adaptive Dark Mode on, or off or back on for the shown site.",
    )

    static let menuRecentlyClosed = NSLocalizedString(
        "browser.menu.recently_closed",
        comment: "Submenu and menu heading listing the latest closed tabs.",
    )

    static let menuRecentlyClosedEmpty = NSLocalizedString(
        "browser.menu.recently_closed_empty",
        comment: "Disabled item in the Recently Closed menu when there are none.",
    )

    static let readerSummarize = NSLocalizedString(
        "browser.reader.summarize",
        comment: "Button at the top of Reader that asks Apple Intelligence for a summary.",
    )

    static let readerSummary = NSLocalizedString(
        "browser.reader.summary",
        comment: "Heading of the summary at the top of Reader and on the summary card.",
    )

    static let readerClose = NSLocalizedString(
        "browser.reader.close",
        comment: "Tooltip of Reader's and the video viewer's close button.",
    )

    static let readerAppearance = NSLocalizedString(
        "browser.reader.appearance",
        comment: "Tooltip of Reader's Aa button with themes, fonts and text size.",
    )

    static let readerThemeLight = NSLocalizedString(
        "browser.reader.theme.light",
        comment: "Reader theme name.",
    )

    static let readerThemeSepia = NSLocalizedString(
        "browser.reader.theme.sepia",
        comment: "Reader theme name.",
    )

    static let readerThemeGray = NSLocalizedString(
        "browser.reader.theme.gray",
        comment: "Reader theme name.",
    )

    static let readerThemeDark = NSLocalizedString(
        "browser.reader.theme.dark",
        comment: "Reader theme name.",
    )

    static let readerUnavailable = NSLocalizedString(
        "browser.reader.unavailable",
        comment: "Note at the page's corner when the page has no article to show in Reader.",
    )

    static let videoViewerNoVideo = NSLocalizedString(
        "browser.video_viewer.no_video",
        comment: "Note at the page's corner when the video viewer finds no video.",
    )

    static let hideDistractingItemsHint = NSLocalizedString(
        "browser.hide_items.hint",
        comment: "Note at the page's corner while Hide Distracting Items runs.",
    )

    static let highlightNoSelection = NSLocalizedString(
        "browser.highlight.no_selection",
        comment: "Note at the page's corner when Highlight Selection finds no selected text.",
    )

    static func highlightAdded(_ title: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.highlight.added",
                comment: "Note at the page's corner after a highlight; the argument is the page's title, which is the note's.",
            ),
            title,
        )
    }

    static let backToSearchResultsNone = NSLocalizedString(
        "browser.back_to_search_results.none",
        comment: "Note at the page's corner when Back to Search Results finds no results page.",
    )

    static let contextHighlight = NSLocalizedString(
        "browser.context.highlight",
        comment: "Page context menu item on selected text: marks it and adds it to the page's note.",
    )

    // MARK: Notify Me

    static let menuWatchPage = NSLocalizedString(
        "browser.menu.watch_page",
        comment: "Command: OpenArc checks the page and notifies when it changes the way the person describes.",
    )

    static let pageWatchTitle = NSLocalizedString(
        "browser.page_watch.title",
        comment: "Title of the sheet that sets up a page watch.",
    )

    static let pageWatchIntro = NSLocalizedString(
        "browser.page_watch.intro",
        comment: "Text under the Notify Me title.",
    )

    static let pageWatchQuestion = NSLocalizedString(
        "browser.page_watch.question",
        comment: "Label above the field of the Notify Me sheet.",
    )

    static let pageWatchPlaceholder = NSLocalizedString(
        "browser.page_watch.placeholder",
        comment: "Placeholder of the Notify Me field.",
    )

    static let pageWatchFrequency = NSLocalizedString(
        "browser.page_watch.frequency",
        comment: "Label of the Notify Me frequency menu.",
    )

    static let pageWatchTime = NSLocalizedString(
        "browser.page_watch.time",
        comment: "Label of the Notify Me time of day.",
    )

    static let pageWatchHourly = NSLocalizedString(
        "browser.page_watch.hourly",
        comment: "Notify Me frequency.",
    )

    static let pageWatchEverySixHours = NSLocalizedString(
        "browser.page_watch.every_six_hours",
        comment: "Notify Me frequency.",
    )

    static let pageWatchDaily = NSLocalizedString(
        "browser.page_watch.daily",
        comment: "Notify Me frequency.",
    )

    static let pageWatchChecksHourly = NSLocalizedString(
        "browser.page_watch.checks_hourly",
        comment: "Notify Me schedule line.",
    )

    static let pageWatchChecksEverySixHours = NSLocalizedString(
        "browser.page_watch.checks_every_six_hours",
        comment: "Notify Me schedule line.",
    )

    static func pageWatchChecksDaily(_ time: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.page_watch.checks_daily",
                comment: "Notify Me schedule line; the argument is a time of day.",
            ),
            time,
        )
    }

    static let pageWatchWithoutIntelligence = NSLocalizedString(
        "browser.page_watch.without_intelligence",
        comment: "Note in the Notify Me sheet when Apple Intelligence is unavailable.",
    )

    static let pageWatchChanged = NSLocalizedString(
        "browser.page_watch.changed",
        comment: "Notification text when a watched page changed and Apple Intelligence is unavailable.",
    )

    static let pageWatchDone = NSLocalizedString(
        "browser.page_watch.done",
        comment: "Button that saves the Notify Me watch.",
    )

    static let pageWatchCancel = NSLocalizedString(
        "browser.page_watch.cancel",
        comment: "Button that closes a page tool sheet without saving.",
    )

    static let pageWatchStop = NSLocalizedString(
        "browser.page_watch.stop",
        comment: "Button that removes the page's watch.",
    )

    // MARK: Boost from a description

    static let menuDescribeBoost = NSLocalizedString(
        "browser.menu.describe_boost",
        comment: "Command: Apple Intelligence writes a Boost from what the person describes.",
    )

    static let boostDescriptionTitle = NSLocalizedString(
        "browser.boost_description.title",
        comment: "Title of the sheet that writes a Boost from a description.",
    )

    static func boostDescriptionIntro(_ host: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.boost_description.intro",
                comment: "Text under the title; the argument is the site's host.",
            ),
            host,
        )
    }

    static let boostDescriptionPlaceholder = NSLocalizedString(
        "browser.boost_description.placeholder",
        comment: "Placeholder of the Boost description field.",
    )

    static let boostDescriptionCreate = NSLocalizedString(
        "browser.boost_description.create",
        comment: "Button that writes the Boost.",
    )

    static let boostDescriptionBack = NSLocalizedString(
        "browser.boost_description.back",
        comment: "Button that goes back to the kinds of Boosts.",
    )

    static let boostDescriptionWorking = NSLocalizedString(
        "browser.boost_description.working",
        comment: "Status while Apple Intelligence writes the Boost.",
    )

    static let boostDescriptionEmpty = NSLocalizedString(
        "browser.boost_description.empty",
        comment: "Status when the model wrote neither CSS nor JavaScript.",
    )

    static let boostIdeaProductivity = NSLocalizedString(
        "browser.boost_idea.productivity",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    )

    static let boostIdeaProductivityDetail = NSLocalizedString(
        "browser.boost_idea.productivity_detail",
        comment: "Detail of a kind of Boost.",
    )

    static let boostIdeaFocus = NSLocalizedString(
        "browser.boost_idea.focus",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    )

    static let boostIdeaFocusDetail = NSLocalizedString(
        "browser.boost_idea.focus_detail",
        comment: "Detail of a kind of Boost.",
    )

    static let boostIdeaCreative = NSLocalizedString(
        "browser.boost_idea.creative",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    )

    static let boostIdeaCreativeDetail = NSLocalizedString(
        "browser.boost_idea.creative_detail",
        comment: "Detail of a kind of Boost.",
    )

    static let boostIdeaDevelop = NSLocalizedString(
        "browser.boost_idea.develop",
        comment: "Kind of Boost in the Describe a Boost sheet.",
    )

    static let boostIdeaDevelopDetail = NSLocalizedString(
        "browser.boost_idea.develop_detail",
        comment: "Detail of a kind of Boost.",
    )

    static let boostExampleReadingTime = NSLocalizedString(
        "browser.boost_example.reading_time",
        comment: "Example Boost request.",
    )

    static let boostExampleCitation = NSLocalizedString(
        "browser.boost_example.citation",
        comment: "Example Boost request.",
    )

    static let boostExampleWordCount = NSLocalizedString(
        "browser.boost_example.word_count",
        comment: "Example Boost request.",
    )

    static let boostExampleHideComments = NSLocalizedString(
        "browser.boost_example.hide_comments",
        comment: "Example Boost request.",
    )

    static let boostExampleHideSidebars = NSLocalizedString(
        "browser.boost_example.hide_sidebars",
        comment: "Example Boost request.",
    )

    static let boostExampleGrayscale = NSLocalizedString(
        "browser.boost_example.grayscale",
        comment: "Example Boost request.",
    )

    static let boostExampleRoundedImages = NSLocalizedString(
        "browser.boost_example.rounded_images",
        comment: "Example Boost request.",
    )

    static let boostExampleSerifText = NSLocalizedString(
        "browser.boost_example.serif_text",
        comment: "Example Boost request.",
    )

    static let boostExamplePastel = NSLocalizedString(
        "browser.boost_example.pastel",
        comment: "Example Boost request.",
    )

    static let boostExampleOutlineElements = NSLocalizedString(
        "browser.boost_example.outline_elements",
        comment: "Example Boost request.",
    )

    static let boostExampleShowImageSizes = NSLocalizedString(
        "browser.boost_example.show_image_sizes",
        comment: "Example Boost request.",
    )

    static let boostExampleShowHeadings = NSLocalizedString(
        "browser.boost_example.show_headings",
        comment: "Example Boost request.",
    )

    // MARK: Max

    static let maxAutoTidyTabs = NSLocalizedString(
        "browser.max.auto_tidy_tabs",
        comment: "Max feature: sorts Today tabs into topic groups by itself.",
    )

    static let maxAutoTidyTabsDetail = NSLocalizedString(
        "browser.max.auto_tidy_tabs.detail",
        comment: "Max feature description in Settings.",
    )

    static let settingsAdaptiveDarkMode = NSLocalizedString(
        "browser.settings.general.adaptive_dark_mode",
        comment: "Setting: websites show dark while the appearance is dark.",
    )

    static let settingsAdaptiveDarkModeDetail = NSLocalizedString(
        "browser.settings.general.adaptive_dark_mode.detail",
        comment: "Adaptive Dark Mode setting description.",
    )
}
