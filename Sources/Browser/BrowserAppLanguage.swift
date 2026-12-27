// BrowserAppLanguage.swift

import Foundation
import FoundationModels
import os

// MARK: - BrowserAppLanguage

enum BrowserAppLanguage {
    static let didChange = Notification.Name("BrowserAppLanguage.didChange")

    /// Locale.preferredLanguages can already include the app's AppleLanguages override.
    static let systemCode = systemLanguage(
        preferences: UserDefaults.standard.persistentDomain(forName: UserDefaults.globalDomain)?["AppleLanguages"]
            as? [String] ?? Locale.preferredLanguages,
        available: Bundle.main.localizations,
    )

    static let options = [""] + Bundle.main.localizations.filter { $0 != "Base" }.sorted {
        name($0).localizedStandardCompare(name($1)) == .orderedAscending
    }

    /// Start with the localization Foundation resolved at launch. A switch replaces
    /// just the string resources, including for lookups outside the main actor.
    private static let resources = BrowserMutex(Bundle.main)

    static var bundle: Bundle { resources.withLock { $0 } }

    /// The code of the language the interface shows now.
    static var code: String {
        let bundle = bundle
        guard bundle.bundleURL.pathExtension == "lproj" else { return bundle.preferredLocalizations.first ?? "en" }
        return bundle.bundleURL.deletingPathExtension().lastPathComponent
    }

    static var title: String {
        localized("browser.settings.app_language", comment: "Language of the browser interface")
    }

    static func localized(_ key: String, tableName: String? = nil, value: String = "", comment _: String) -> String {
        bundle.localizedString(forKey: key, value: value, table: tableName)
    }

    static func languageBundle(for code: String) -> Bundle? {
        let language = code.isEmpty ? systemCode : code
        guard options.contains(language),
              let url = Bundle.main.url(forResource: language, withExtension: "lproj") else { return nil }
        return Bundle(url: url)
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
            let format = BrowserAppLanguage.localized(
                "browser.settings.app_language.system",
                comment: "System language with its name",
            )
            return String(format: format, name(systemCode))
        }
        let locale = Locale(identifier: code)
        return (locale.localizedString(forIdentifier: code) ?? code).capitalized(with: locale)
    }

    /// A language as a prompt names it to a model, such as "Russian".
    static func englishName(_ code: String) -> String {
        Locale(identifier: "en").localizedString(forIdentifier: code) ?? code
    }

    /// The English name of a language Apple's on-device model writes, or nil:
    /// in the others its text is broken or never ends.
    @available(iOS 26, macOS 26, *) static func onDeviceName(_ code: String) -> String? {
        SystemLanguageModel.default.supportsLocale(Locale(identifier: code)) ? englishName(code) : nil
    }

    /// Ends a prompt whose answer comes in `language`, such as "Turkish"; nil
    /// keeps the page's. Said earlier, a small model forgets it over a long
    /// page in another language.
    static func answerInstruction(_ language: String?) -> String {
        guard let language else { return "Write every word of the answer in the page's language." }
        return "Write every word of the answer in \(language), whatever language the page is in."
    }

    static func selected(_ defaults: UserDefaults) -> String {
        defaults.string(forKey: "browser.settings.appLanguage") ?? ""
    }

    @MainActor static func select(_ code: String, in defaults: UserDefaults) {
        guard let next = languageBundle(for: code) else { return }
        if code.isEmpty {
            defaults.removeObject(forKey: "browser.settings.appLanguage")
            defaults.removeObject(forKey: "AppleLanguages")
        } else {
            defaults.set(code, forKey: "browser.settings.appLanguage")
            defaults.set([code], forKey: "AppleLanguages")
        }
        guard defaults === UserDefaults.standard else { return }
        resources.withLock { $0 = next }
        NotificationCenter.default.post(name: didChange, object: nil)
    }
}

#if os(iOS)
    extension String {
        init(mobile key: LocalizationValue) {
            self.init(localized: key, table: "Mobile", bundle: BrowserAppLanguage.bundle)
        }
    }
#endif
