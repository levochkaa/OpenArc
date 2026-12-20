// BrowserMobileSearchProvider.swift

import UIKit

enum BrowserMobileAISearch: String, CaseIterable {
    case off, googleAI, chatGPT, claude, perplexity, gemini, deepSeek, duckAI, brave, kagi

    private static let key = "BrowserMobileSettings.aiSearch"

    var title: String {
        switch self {
        case .off: String(mobile: "Off")
        case .googleAI: "Google AI Mode"
        case .chatGPT: BrowserStrings.settingsAISearchProviderChatGPT
        case .claude: BrowserStrings.settingsAISearchProviderClaude
        case .perplexity: BrowserStrings.settingsAISearchProviderPerplexity
        case .gemini: BrowserStrings.settingsAISearchProviderGemini
        case .deepSeek: BrowserStrings.settingsAISearchProviderDeepSeek
        case .duckAI: "Duck.ai"
        case .brave: BrowserStrings.settingsSearchEngineBrave
        case .kagi: "Kagi"
        }
    }

    private var provider: CoreAiSearchProvider? {
        switch self {
        case .off: nil
        case .googleAI: .googleAi
        case .chatGPT: .chatGpt
        case .claude: .claude
        case .perplexity: .perplexity
        case .gemini: .gemini
        case .deepSeek: .deepSeek
        case .duckAI: .duckAi
        case .brave: .brave
        case .kagi: .kagi
        }
    }

    static func current(_ defaults: UserDefaults = .standard) -> Self {
        defaults.string(forKey: key).flatMap(Self.init(rawValue:)) ?? .googleAI
    }

    @MainActor static func menu(defaults: UserDefaults, changed: @escaping (String) -> Void) -> UIMenu {
        let selected = current(defaults)
        return UIMenu(options: .singleSelection, children: allCases.map { choice in
            UIAction(
                title: choice.title,
                identifier: .init("browser.aiSearch." + choice.rawValue),
                state: choice == selected ? .on : .off,
            ) { _ in
                choice.save(in: defaults)
                changed(choice.title)
            }
        })
    }

    func save(in defaults: UserDefaults) {
        defaults.set(rawValue, forKey: Self.key)
    }

    func address(for query: String) -> String? {
        provider.map { coreAiSearchUrl(provider: $0, query: query) }
    }
}
