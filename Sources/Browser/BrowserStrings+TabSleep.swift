// BrowserStrings+TabSleep.swift

import Foundation

/// Settings ▸ Advanced ▸ Performance.
extension BrowserStrings {
    static var settingsPerformanceSection: String { BrowserAppLanguage.localized(
        "browser.settings.performance",
        comment: "Settings section with the background tab sleep switches.",
    ) }
    static var settingsTabSleepUnload: String { BrowserAppLanguage.localized(
        "browser.settings.tab_sleep.unload",
        comment: "Settings switch: background tabs unload under memory pressure.",
    ) }
    static var settingsTabSleepUnloadDetail: String { BrowserAppLanguage.localized(
        "browser.settings.tab_sleep.unload.detail",
        comment: "Settings detail under the unload switch.",
    ) }
    static var settingsTabSleepFreeze: String { BrowserAppLanguage.localized(
        "browser.settings.tab_sleep.freeze",
        comment: "Settings switch: background tabs that burn the CPU pause.",
    ) }
    static var settingsTabSleepFreezeDetail: String { BrowserAppLanguage.localized(
        "browser.settings.tab_sleep.freeze.detail",
        comment: "Settings detail under the pause switch.",
    ) }
    static var settingsTabSleepExceptions: String { BrowserAppLanguage.localized(
        "browser.settings.tab_sleep.exceptions",
        comment: "Settings field: sites whose tabs never sleep.",
    ) }
    static var settingsTabSleepExceptionsDetail: String { BrowserAppLanguage.localized(
        "browser.settings.tab_sleep.exceptions.detail",
        comment: "Settings detail under the sites field.",
    ) }
    static var settingsTabSleepExceptionsPlaceholder: String { BrowserAppLanguage.localized(
        "browser.settings.tab_sleep.exceptions.placeholder",
        comment: "Placeholder of the sites field.",
    ) }
}
