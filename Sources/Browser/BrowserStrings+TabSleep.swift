// BrowserStrings+TabSleep.swift

import Foundation

/// Settings ▸ Advanced ▸ Performance.
extension BrowserStrings {
    static let settingsPerformanceSection = NSLocalizedString(
        "browser.settings.performance",
        comment: "Settings section with the background tab sleep switches.",
    )
    static let settingsTabSleepUnload = NSLocalizedString(
        "browser.settings.tab_sleep.unload",
        comment: "Settings switch: background tabs unload under memory pressure.",
    )
    static let settingsTabSleepUnloadDetail = NSLocalizedString(
        "browser.settings.tab_sleep.unload.detail",
        comment: "Settings detail under the unload switch.",
    )
    static let settingsTabSleepFreeze = NSLocalizedString(
        "browser.settings.tab_sleep.freeze",
        comment: "Settings switch: background tabs that burn the CPU pause.",
    )
    static let settingsTabSleepFreezeDetail = NSLocalizedString(
        "browser.settings.tab_sleep.freeze.detail",
        comment: "Settings detail under the pause switch.",
    )
    static let settingsTabSleepExceptions = NSLocalizedString(
        "browser.settings.tab_sleep.exceptions",
        comment: "Settings field: sites whose tabs never sleep.",
    )
    static let settingsTabSleepExceptionsDetail = NSLocalizedString(
        "browser.settings.tab_sleep.exceptions.detail",
        comment: "Settings detail under the sites field.",
    )
    static let settingsTabSleepExceptionsPlaceholder = NSLocalizedString(
        "browser.settings.tab_sleep.exceptions.placeholder",
        comment: "Placeholder of the sites field.",
    )
}
