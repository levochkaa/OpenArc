// BrowserMaxFeature.swift

import Foundation

// MARK: - BrowserMaxFeature

/// A Max feature: browser help that runs on the Apple Intelligence model on
/// this Mac. Every feature is off until the person turns it on in Settings.
enum BrowserMaxFeature: String, CaseIterable, Codable, Hashable, Sendable {
    case tidyTabs
    case instantLinks
    case fiveSecondPreviews
    case askOnPage
    case tidyTabTitles
    case tidyDownloads
    case commandBarAnswers

    // MARK: Internal

    var title: String {
        switch self {
        case .tidyTabs: BrowserStrings.maxTidyTabs
        case .instantLinks: BrowserStrings.maxInstantLinks
        case .fiveSecondPreviews: BrowserStrings.maxFiveSecondPreviews
        case .askOnPage: BrowserStrings.maxAskOnPage
        case .tidyTabTitles: BrowserStrings.maxTidyTabTitles
        case .tidyDownloads: BrowserStrings.maxTidyDownloads
        case .commandBarAnswers: BrowserStrings.maxCommandBarAnswers
        }
    }

    var detail: String {
        switch self {
        case .tidyTabs: BrowserStrings.maxTidyTabsDetail
        case .instantLinks: BrowserStrings.maxInstantLinksDetail
        case .fiveSecondPreviews: BrowserStrings.maxFiveSecondPreviewsDetail
        case .askOnPage: BrowserStrings.maxAskOnPageDetail
        case .tidyTabTitles: BrowserStrings.maxTidyTabTitlesDetail
        case .tidyDownloads: BrowserStrings.maxTidyDownloadsDetail
        case .commandBarAnswers: BrowserStrings.maxCommandBarAnswersDetail
        }
    }

    /// The symbol on the feature's picture in Settings.
    var systemImageName: String {
        switch self {
        case .tidyTabs: "wand.and.sparkles"
        case .instantLinks: "bolt.fill"
        case .fiveSecondPreviews: "text.bubble"
        case .askOnPage: "text.magnifyingglass"
        case .tidyTabTitles: "character.cursor.ibeam"
        case .tidyDownloads: "arrow.down.doc"
        case .commandBarAnswers: "sparkle.magnifyingglass"
        }
    }
}

// MARK: - BrowserMaxSettings

/// Which Max features are on. Features added in a later version stay off
/// unless the person asked for future features to turn on by themselves.
struct BrowserMaxSettings: Codable, Equatable, Sendable {
    // MARK: Lifecycle

    init(
        enabledFeatures: Set<BrowserMaxFeature> = [],
        enablesFutureFeatures: Bool = false,
        knownFeatures: Set<String> = Set(BrowserMaxFeature.allCases.map(\.rawValue)),
    ) {
        self.enabledFeatures = enabledFeatures
        self.enablesFutureFeatures = enablesFutureFeatures
        self.knownFeatures = knownFeatures
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        // Unknown names come from a newer version and are dropped here.
        let enabled = try container.decodeIfPresent([String].self, forKey: .enabledFeatures) ?? []
        self.enabledFeatures = Set(enabled.compactMap(BrowserMaxFeature.init(rawValue:)))
        self.enablesFutureFeatures = try container.decodeIfPresent(Bool.self, forKey: .enablesFutureFeatures) ?? false
        self.knownFeatures = try Set(container.decodeIfPresent([String].self, forKey: .knownFeatures) ?? [])
    }

    // MARK: Internal

    var enabledFeatures: Set<BrowserMaxFeature>
    var enablesFutureFeatures: Bool
    /// Every feature this Mac has offered so far, including ones a newer
    /// version added, so a feature is only "new" once.
    var knownFeatures: Set<String>

    var allEnabled: Bool { enabledFeatures.count == BrowserMaxFeature.allCases.count }

    func isEnabled(_ feature: BrowserMaxFeature) -> Bool {
        enabledFeatures.contains(feature)
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(enabledFeatures.map(\.rawValue).sorted(), forKey: .enabledFeatures)
        try container.encode(enablesFutureFeatures, forKey: .enablesFutureFeatures)
        try container.encode(knownFeatures.sorted(), forKey: .knownFeatures)
    }

    /// Takes in the features this version adds: on when the person asked
    /// for future features, otherwise off, and known from now on.
    func addingNewFeatures(_ features: [BrowserMaxFeature] = BrowserMaxFeature.allCases) -> Self {
        var settings = self
        for feature in features where !knownFeatures.contains(feature.rawValue) {
            settings.knownFeatures.insert(feature.rawValue)
            if enablesFutureFeatures {
                settings.enabledFeatures.insert(feature)
            }
        }
        return settings
    }

    // MARK: Private

    private enum CodingKeys: String, CodingKey {
        case enabledFeatures
        case enablesFutureFeatures
        case knownFeatures
    }
}
