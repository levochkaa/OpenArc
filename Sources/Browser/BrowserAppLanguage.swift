// BrowserAppLanguage.swift

import Foundation

/// Bundle chooses the app's localization at launch. Leave the language list inherited
/// unless the user explicitly asks for an app-specific language.
enum BrowserAppLanguage {
    static let title = NSLocalizedString("browser.settings.app_language", comment: "Language of the browser interface")
    static let detail = NSLocalizedString(
        "browser.settings.app_language.detail",
        comment: "When the choice takes effect",
    )
    static let system = NSLocalizedString("browser.settings.app_language.system", comment: "Follow the system language")

    static let options = [""] + Bundle.main.localizations.filter { $0 != "Base" }.sorted {
        name($0).localizedStandardCompare(name($1)) == .orderedAscending
    }

    static func name(_ code: String) -> String {
        guard !code.isEmpty else { return system }
        let locale = Locale(identifier: code)
        return (locale.localizedString(forIdentifier: code) ?? code).capitalized(with: locale)
    }

    static func selected(_ defaults: UserDefaults) -> String {
        defaults.string(forKey: "browser.settings.appLanguage") ?? ""
    }

    static func select(_ code: String, in defaults: UserDefaults) {
        if code.isEmpty {
            defaults.removeObject(forKey: "browser.settings.appLanguage")
            defaults.removeObject(forKey: "AppleLanguages")
        } else {
            defaults.set(code, forKey: "browser.settings.appLanguage")
            defaults.set([code], forKey: "AppleLanguages")
        }
    }
}
