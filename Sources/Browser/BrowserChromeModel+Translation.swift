// BrowserChromeModel+Translation.swift

import Foundation
import NaturalLanguage

// MARK: - BrowserTranslationButtonState

/// What the address row's translate button shows for the shown page.
enum BrowserTranslationButtonState: Equatable {
    case hidden
    /// The page is in `language`, which the person does not read.
    case offered(language: String)
    case translating
    /// A click shows the original.
    case translated
}

// MARK: - BrowserTranslationChoice

/// The translate button's menu choices, kept by the Rust core (`translation`).
enum BrowserTranslationChoice {
    case neverSite
    case neverLanguage
    case alwaysLanguage

    var core: CoreTranslationChoice {
        switch self {
        case .neverSite: .neverSite
        case .neverLanguage: .neverLanguage
        case .alwaysLanguage: .alwaysLanguage
        }
    }
}

// MARK: - BrowserChromeModel + translation offer

extension BrowserChromeModel {
    /// Never write a private window's sites to the shared preferences.
    private var storedTranslationChoices: String? {
        get { isIncognito ? privateTranslationChoices : userPreferencesStore.translationChoices }
        set {
            if isIncognito {
                privateTranslationChoices = newValue
            } else {
                userPreferencesStore.translationChoices = newValue
            }
        }
    }

    /// How long a translation is watched for the button to follow it: every half second, this many times.
    private static let translationWatchAttempts = 60

    /// The page's language from a sample of it: the system's guess from its text (`NLLanguageRecognizer`) when it is
    /// sure enough, checked against what the page declares (`core_page_language`).
    nonisolated static func pageLanguage(sample: CoreLanguageSample) -> String? {
        var recognized: String?
        if sample.text.count >= 40 {
            let recognizer = NLLanguageRecognizer()
            recognizer.processString(sample.text)
            if let (language, probability) = recognizer.languageHypotheses(withMaximum: 1).first, probability >= 0.6 {
                recognized = language.rawValue
            }
        }
        return corePageLanguage(declared: sample.declared, text: sample.text, recognized: recognized)
    }

    /// A page finished loading: its language is read once, and a page in a language the person chose Always
    /// Translate for is translated at once.
    func detectPageLanguage(tabID: String) {
        guard !windowMode.isWebApp, let tab = tabs.first(where: { $0.id == tabID }),
              let scheme = URL(string: tab.urlString)?.scheme?.lowercased(), scheme == "http" || scheme == "https",
              pageTranslationState(tabID: tabID) == .none
        else { return }
        let urlString = tab.urlString
        evaluateJavaScript(coreLanguageSampleScript(), inTabWithID: tabID) { [weak self] answer in
            guard let self, !hasNoPage(tabID), tabs.first(where: { $0.id == tabID })?.urlString == urlString,
                  let sample = coreLanguageSample(answer: answer)
            else { return }
            let language = Self.pageLanguage(sample: sample)
            guard pageLanguages[tabID] != language else { return }
            pageLanguages[tabID] = language
            objectWillChange.send()
            if case .translate = translationOffer(forTabID: tabID) {
                translateTab(id: tabID, fallingBack: false)
            }
        }
    }

    /// A new page in the tab: what was read of the old one goes.
    func forgetPageLanguage(tabID: String) {
        translationFallbacks.removeValue(forKey: tabID)?.cancel()
        guard pageLanguages.removeValue(forKey: tabID) != nil else { return }
        objectWillChange.send()
    }

    func translationOffer(forTabID tabID: String) -> CoreTranslationOffer {
        guard let tab = tabs.first(where: { $0.id == tabID }) else { return .none }
        return coreTranslationOffer(
            language: pageLanguages[tabID],
            preferred: readingLanguages,
            urlString: tab.urlString,
            choices: storedTranslationChoices,
        )
    }

    var translationButtonState: BrowserTranslationButtonState {
        guard let tab = currentTab, !showsMovedPage else { return .hidden }
        switch pageTranslationState(tabID: tab.id) {
        case .translated: return .translated
        case .translating: return .translating
        case .none: break
        }
        switch translationOffer(forTabID: tab.id) {
        case .offer(let language), .translate(let language): return .offered(language: language)
        case .none: return .hidden
        }
    }

    /// The language the shown page was read as, for the menu's Never and Always items.
    var currentPageLanguage: String? {
        currentTab.flatMap { pageLanguages[$0.id] }
    }

    func translationChoices() -> CoreTranslationChoices? {
        guard let tab = currentTab, let language = pageLanguages[tab.id] else { return nil }
        return coreTranslationChoices(
            choices: storedTranslationChoices,
            urlString: tab.urlString,
            language: language,
        )
    }

    /// Turns one of the menu's choices on or off for the shown page. Never takes the offer away at once; Always
    /// translates the page.
    func setTranslationChoice(_ choice: BrowserTranslationChoice, on: Bool) {
        guard let tab = currentTab else { return }
        storedTranslationChoices = coreSetTranslationChoice(
            choices: storedTranslationChoices,
            choice: choice.core,
            urlString: tab.urlString,
            language: pageLanguages[tab.id] ?? "",
            on: on,
        )
        objectWillChange.send()
        if choice == .alwaysLanguage, on, pageTranslationState(tabID: tab.id) == .none {
            translateTab(id: tab.id, fallingBack: true)
        }
    }

    /// Settings › Advanced › Reset Translation Choices.
    func resetTranslationChoices() {
        storedTranslationChoices = nil
        objectWillChange.send()
    }

    /// Translates a tab in place into the person's first language. With `fallingBack`, a page the engine cannot
    /// translate opens in Google's translator, as Translate Page does; an automatic translation stays in place or
    /// does not happen.
    private func translateTab(id: String, fallingBack: Bool) {
        if fallingBack {
            if id == currentTab?.id {
                _ = translateCurrentPage()
            }
            return
        }
        let language = Self.translationLanguage(forPreferredLanguage: readingLanguages.first)
        if startPageTranslation(tabID: id, language: language) == .started {
            watchTranslation(tabID: id)
        }
    }

    /// The button follows a translation as it starts, finishes or is taken back: the engine says nothing itself.
    func watchTranslation(tabID: String, attemptsLeft: Int = translationWatchAttempts) {
        if attemptsLeft == Self.translationWatchAttempts {
            objectWillChange.send()
        }
        let before = pageTranslationState(tabID: tabID)
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(500))
            guard let self, tabs.contains(where: { $0.id == tabID }) else { return }
            let now = pageTranslationState(tabID: tabID)
            if now != before {
                objectWillChange.send()
            }
            if now == .translating || (now == before && attemptsLeft > Self.translationWatchAttempts - 4),
               attemptsLeft > 0
            {
                watchTranslation(tabID: tabID, attemptsLeft: attemptsLeft - 1)
            }
        }
    }
}
