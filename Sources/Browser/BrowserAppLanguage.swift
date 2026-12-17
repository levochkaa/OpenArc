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
    /// Locale.preferredLanguages can already include the app's AppleLanguages override.
    static let systemCode = systemLanguage(
        preferences: UserDefaults.standard.persistentDomain(forName: UserDefaults.globalDomain)?["AppleLanguages"]
            as? [String] ?? Locale.preferredLanguages,
        available: Bundle.main.localizations,
    )

    static let options = [""] + Bundle.main.localizations.filter { $0 != "Base" }.sorted {
        name($0).localizedStandardCompare(name($1)) == .orderedAscending
    }

    static func systemLanguage(preferences: [String], available: [String]) -> String {
        let codes = ["en"] + available.filter { $0 != "Base" && $0 != "en" }
        return Bundle.preferredLocalizations(from: codes, forPreferences: preferences).first ?? "en"
    }

    static func filtered(_ query: String, options: [String] = options) -> [String] {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return options }
        let english = Locale(identifier: "en")
        return options.filter { code in
            if code.isEmpty { return name(code).localizedStandardContains(query) }
            return [
                code,
                name(code),
                Locale.current.localizedString(forIdentifier: code),
                english.localizedString(forIdentifier: code),
            ]
                .contains { $0?.localizedStandardContains(query) == true }
        }
    }

    static func name(_ code: String) -> String {
        guard !code.isEmpty else {
            let format = NSLocalizedString(
                "browser.settings.app_language.system",
                comment: "System language with its name",
            )
            return String(format: format, name(systemCode))
        }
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
