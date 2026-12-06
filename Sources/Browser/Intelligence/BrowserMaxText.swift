// BrowserMaxText.swift

import Foundation

// MARK: - BrowserPageContent

/// What a fetched page says about itself, read from its HTML.
struct BrowserPageContent: Equatable {
    var title: String?
    var description: String?
    var siteName: String?
    var imageURL: URL?
    /// The page's video for embedding (`og:video`).
    var videoURL: URL?
    var text: String
}

// MARK: - BrowserMaxText

/// Text work around the model: reading pages, trimming prompts and checking
/// what the model wrote before the browser uses it. The Rust core
/// (`max_text`) holds the rules.
enum BrowserMaxText {
    /// About 1,500 tokens of page: the model's window is 4,096 tokens for
    /// instructions, page and answer together.
    static let pageCharacterLimit = 5000

    /// Reads a page's title, description, picture and visible text. The text
    /// prefers the page's `article` or `main`, without scripts, styles,
    /// navigation and footers.
    static func pageContent(fromHTML html: String, baseURL: URL?) -> BrowserPageContent {
        let content = coreMaxPageContent(html: html, baseUrl: baseURL?.absoluteString)
        return BrowserPageContent(
            title: content.title,
            description: content.description,
            siteName: content.siteName,
            imageURL: content.imageUrl.flatMap { URL(string: $0) },
            videoURL: content.videoUrl.flatMap { URL(string: $0) },
            text: content.text,
        )
    }

    /// The page's prose: its headings and paragraphs when it has enough of
    /// them, otherwise all of its visible text.
    static func readableText(fromHTML html: String) -> String {
        coreMaxReadableText(html: html)
    }

    /// The visible text of an HTML fragment, one line per block.
    static func plainText(fromHTML html: String) -> String {
        coreMaxPlainText(html: html)
    }

    /// Cuts text to a prompt's budget at a line or word end.
    static func trimmed(_ text: String, maximumCharacters: Int = pageCharacterLimit) -> String {
        coreMaxTrimmed(text: text, maximumCharacters: UInt32(clamping: maximumCharacters))
    }

    /// A model's short title, or nil when it wrote nothing usable.
    static func cleanedTitle(_ title: String, original: String) -> String? {
        coreMaxCleanedTitle(title: title, original: original)
    }

    /// The new name for a downloaded file, or nil to keep the old one.
    static func downloadFileName(suggested: String, original: String) -> String? {
        coreMaxDownloadFileName(suggested: suggested, original: original)
    }

    /// The model's tab groups made safe, at most `maximumGroups`.
    static func tidyGroups(
        _ groups: [(name: String, tabs: [Int])],
        tabCount: Int,
        maximumGroups: Int = 6,
    ) -> [(name: String, tabs: [Int])] {
        coreMaxTidyGroups(
            groups: groups.map { CoreMaxTabGroup(name: $0.name, tabs: $0.tabs.map(Int64.init)) },
            tabCount: Int64(tabCount),
            maximumGroups: UInt32(clamping: maximumGroups),
        ).map { (name: $0.name, tabs: $0.tabs.map { Int($0) }) }
    }

    /// A summary without repeats.
    static func cleanedSummary(_ summary: BrowserLinkSummary) -> BrowserLinkSummary {
        let cleaned = coreMaxCleanedSummary(summary: CoreMaxLinkSummary(
            headline: summary.headline,
            points: summary.points,
        ))
        var summary = summary
        summary.headline = cleaned.headline
        summary.points = cleaned.points
        return summary
    }

    /// The model's Instant Links plan, checked.
    static func normalizedInstantLinksPlan(_ plan: BrowserInstantLinksPlan, query: String) -> BrowserInstantLinksPlan {
        let checked = coreMaxInstantLinksPlan(
            plan: CoreInstantLinksPlan(
                searches: plan.searches, resultsPerSearch: Int64(plan.resultsPerSearch), layout: plan.layout.core,
                folderName: plan.folderName,
            ),
            query: query,
        )
        var plan = plan
        plan.searches = checked.searches
        plan.resultsPerSearch = Int(checked.resultsPerSearch)
        plan.layout = .init(checked.layout)
        plan.folderName = checked.folderName
        return plan
    }
}

// MARK: - BrowserInstantLinksLayout

extension BrowserInstantLinksLayout {
    init(_ core: CoreInstantLinksLayout) {
        self =
            switch core {
            case .tabs: .tabs
            case .split: .split
            case .folder: .folder
            }
    }

    var core: CoreInstantLinksLayout {
        switch self {
        case .tabs: .tabs
        case .split: .split
        case .folder: .folder
        }
    }
}
