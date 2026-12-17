// BrowserNewDocuments.swift

import Foundation

// MARK: - BrowserNewDocument

/// A page that starts a new document, offered in the command bar. The pages and
/// the matching rule live in the Rust core (`new_documents`, docs/rust-core.md).
struct BrowserNewDocument: Equatable {
    static var googleDoc: Self { Self(.googleDoc, title: BrowserStrings.newDocumentGoogleDoc) }
    static var wordDocument: Self { Self(.wordDocument, title: BrowserStrings.newDocumentWord) }
    static var notionPage: Self { Self(.notionPage, title: BrowserStrings.newDocumentNotion) }

    static var others: [Self] { [
        Self(.googleSheet, title: BrowserStrings.newDocumentGoogleSheet),
        Self(.googleSlides, title: BrowserStrings.newDocumentGoogleSlides),
        Self(.figma, title: BrowserStrings.newDocumentFigma),
        Self(.figJam, title: BrowserStrings.newDocumentFigJam),
        Self(.meeting, title: BrowserStrings.newDocumentMeeting),
    ] }

    /// Every document, in `CoreNewDocument` order.
    private static var all: [(kind: CoreNewDocument, document: Self)] {
        [(.googleDoc, googleDoc), (.wordDocument, wordDocument), (.notionPage, notionPage)]
            + zip([CoreNewDocument.googleSheet, .googleSlides, .figma, .figJam, .meeting], others).map { ($0, $1) }
    }

    let title: String
    let urlString: String

    init(title: String, urlString: String) {
        self.title = title
        self.urlString = urlString
    }

    private init(_ kind: CoreNewDocument, title: String) {
        self.init(title: title, urlString: coreNewDocumentUrl(document: kind))
    }

    /// The documents to offer for a query, the preferred kind first. Short queries match
    /// nothing, so ordinary typing keeps its usual suggestions.
    static func matching(_ query: String, app: BrowserNewDocumentsApp) -> [Self] {
        let all = Self.all
        let selected = app.document
        let preferred = all.first { $0.document == selected }?.kind ?? .googleDoc
        return coreNewDocumentsMatching(query: query, preferred: preferred, titles: all.map(\.document.title))
            .compactMap { kind in all.first { $0.kind == kind }?.document }
    }
}

// MARK: - BrowserNewDocumentsApp

/// The app new documents open in first.
enum BrowserNewDocumentsApp: String, CaseIterable {
    case googleDocs
    case word
    case notion

    // MARK: Internal

    var title: String {
        switch self {
        case .googleDocs: BrowserStrings.newDocumentsAppGoogleDocs
        case .word: BrowserStrings.newDocumentsAppWord
        case .notion: BrowserStrings.newDocumentsAppNotion
        }
    }

    var document: BrowserNewDocument {
        switch self {
        case .googleDocs: .googleDoc
        case .word: .wordDocument
        case .notion: .notionPage
        }
    }
}

// MARK: - BrowserSmallWindowLifetime

/// How long an unused small window stays open.
enum BrowserSmallWindowLifetime: Double, CaseIterable {
    case oneHour = 3600
    case twelveHours = 43200
    case oneDay = 86400
    case never = 0

    // MARK: Internal

    var title: String {
        switch self {
        case .oneHour: BrowserStrings.settingsSmallWindowLifetimeOneHour
        case .twelveHours: BrowserStrings.settingsSmallWindowLifetimeTwelveHours
        case .oneDay: BrowserStrings.settingsSmallWindowLifetimeOneDay
        case .never: BrowserStrings.settingsSmallWindowLifetimeNever
        }
    }
}
