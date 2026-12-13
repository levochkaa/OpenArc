// BrowserAppIntents.swift

import AppIntents
import CoreTransferable
import Foundation
import UniformTypeIdentifiers

// MARK: - BrowserAppIntentsBridge

/// What Siri and Shortcuts see of OpenArc: the pages open in its windows,
/// their text, and a way to open one. Incognito windows show nothing.
@MainActor final class BrowserAppIntentsBridge {
    struct Page {
        let tabID: String
        let title: String
        let url: URL

        // A tab ID can also exist in another window. This binding is local to the
        // resolved entity. A query after relaunch resolves the stable ID again.
        weak var source: (any BrowserScriptModel & Sendable)?
        var profile: String?
        var pageID: UInt64?
    }

    static let shared = BrowserAppIntentsBridge()

    /// The pages open in OpenArc's windows, the shown ones first.
    var pages: () -> [Page] = { [] }
    /// Reads the text of a tab's page; nil when it has none loaded.
    var readText: (Page, @escaping (String?) -> Void) -> Void = { $1(nil) }
    /// Opens an address in a new tab of the front window.
    var open: (URL) -> Void = { _ in }

    nonisolated static func currentPages() async -> [Page] {
        await MainActor.run { shared.pages() }
    }

    nonisolated static func text(of page: Page) async -> String? {
        await withCheckedContinuation { continuation in
            Task { @MainActor in
                shared.readText(page) { continuation.resume(returning: $0) }
            }
        }
    }
}

// MARK: - BrowserPageEntity

/// A page open in OpenArc. Siri reads the shown one, as text, when asked
/// about what is on the screen.
struct BrowserPageEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Web Page")
    static let defaultQuery = BrowserPageQuery()

    let id: String
    @Property(title: "Title") var title: String
    @Property(title: "Address") var url: URL

    private let source: BrowserAppIntentsBridge.Page

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(title)", subtitle: "\(url.host() ?? url.absoluteString)")
    }

    init(_ page: BrowserAppIntentsBridge.Page) {
        self.source = page
        self.id = page.tabID
        self.title = page.title
        self.url = page.url
    }

    /// The page's text as it is now, or its address when it has none.
    func text() async -> String {
        let text = await BrowserAppIntentsBridge.text(of: source)
        guard let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return "\(title)\n\(url.absoluteString)"
        }
        return "\(title)\n\(url.absoluteString)\n\n\(text)"
    }
}

// MARK: Transferable

extension BrowserPageEntity: Transferable {
    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .plainText) { page in
            await Data(page.text().utf8)
        }
        ProxyRepresentation(exporting: \.url)
    }
}

// MARK: - BrowserPageQuery

struct BrowserPageQuery: EntityQuery {
    func entities(for identifiers: [String]) async -> [BrowserPageEntity] {
        let pages = await BrowserAppIntentsBridge.currentPages()
        return pages.filter { identifiers.contains($0.tabID) }.map(BrowserPageEntity.init)
    }

    func suggestedEntities() async -> [BrowserPageEntity] {
        await BrowserAppIntentsBridge.currentPages().prefix(20).map(BrowserPageEntity.init)
    }
}

// MARK: - BrowserOpenPageIntent

/// Opens an address in OpenArc.
struct BrowserOpenPageIntent: AppIntent {
    static let title: LocalizedStringResource = "Open Page"
    static let description = IntentDescription("Opens a web page in a new tab of OpenArc.")
    static let openAppWhenRun = true

    @Parameter(title: "Address") var url: URL

    @MainActor func perform() -> some IntentResult {
        BrowserAppIntentsBridge.shared.open(url)
        return .result()
    }
}

// MARK: - BrowserGetShownPageIntent

/// The page shown in the front window, for Shortcuts.
struct BrowserGetShownPageIntent: AppIntent {
    static let title: LocalizedStringResource = "Get Shown Page"
    static let description = IntentDescription("Gives the page shown in OpenArc's front window.")

    @MainActor func perform() -> some IntentResult & ReturnsValue<BrowserPageEntity?> {
        .result(value: BrowserAppIntentsBridge.shared.pages().first.map(BrowserPageEntity.init))
    }
}

// MARK: - BrowserGetPageTextIntent

/// A page's text, for Shortcuts and Siri: "summarize this page", "save the
/// recipe to a note".
struct BrowserGetPageTextIntent: AppIntent {
    static let title: LocalizedStringResource = "Get Text of Page"
    static let description = IntentDescription("Gives the text of a page open in OpenArc.")

    @Parameter(title: "Page") var page: BrowserPageEntity?

    func perform() async -> some IntentResult & ReturnsValue<String> {
        if let page {
            return await .result(value: page.text())
        }
        guard let shown = await BrowserAppIntentsBridge.currentPages().first else {
            return .result(value: "")
        }
        return await .result(value: BrowserPageEntity(shown).text())
    }
}

// MARK: - BrowserAppShortcuts

struct BrowserAppShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: BrowserGetPageTextIntent(),
            phrases: ["Get the text of the page in \(.applicationName)", "Read the page in \(.applicationName)"],
            shortTitle: "Text of Page",
            systemImageName: "doc.plaintext",
        )
    }
}
