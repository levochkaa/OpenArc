// BrowserAppIntents.swift

import AppIntents
import CoreTransferable
import Foundation
import UniformTypeIdentifiers

// MARK: - BrowserAppIntentsBridge

/// What Siri and Shortcuts see of OpenArc: the pages open in its windows,
/// their text, and a way to open one. Incognito windows show nothing.
@MainActor final class BrowserAppIntentsBridge {
    struct Page: Sendable {
        let tabID: String
        let title: String
        let url: URL
    }

    static let shared = BrowserAppIntentsBridge()

    /// The pages open in OpenArc's windows, the shown ones first.
    var pages: () -> [Page] = { [] }
    /// Reads the text of a tab's page; nil when it has none loaded.
    var readText: (String, @escaping (String?) -> Void) -> Void = { $1(nil) }
    /// Opens an address in a new tab of the front window.
    var open: (URL) -> Void = { _ in }

    nonisolated static func currentPages() async -> [Page] {
        await MainActor.run { shared.pages() }
    }

    nonisolated static func text(ofTab tabID: String) async -> String? {
        await withCheckedContinuation { continuation in
            Task { @MainActor in
                shared.readText(tabID) { continuation.resume(returning: $0) }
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

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(title)", subtitle: "\(url.host() ?? url.absoluteString)")
    }

    init(_ page: BrowserAppIntentsBridge.Page) {
        self.id = page.tabID
        self.title = page.title
        self.url = page.url
    }

    /// The page's text as it is now, or its address when it has none.
    func text() async -> String {
        let id = id
        let text = await BrowserAppIntentsBridge.text(ofTab: id)
        guard let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return "\(title)\n\(url.absoluteString)"
        }
        return "\(title)\n\(url.absoluteString)\n\n\(text)"
    }
}

extension BrowserPageEntity: Transferable {
    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .plainText) { page in
            Data(await page.text().utf8)
        }
        ProxyRepresentation(exporting: \.url)
    }
}

// MARK: - BrowserPageQuery

struct BrowserPageQuery: EntityQuery {
    func entities(for identifiers: [String]) async throws -> [BrowserPageEntity] {
        let pages = await BrowserAppIntentsBridge.currentPages()
        return pages.filter { identifiers.contains($0.tabID) }.map(BrowserPageEntity.init)
    }

    func suggestedEntities() async throws -> [BrowserPageEntity] {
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

    @MainActor func perform() async throws -> some IntentResult {
        BrowserAppIntentsBridge.shared.open(url)
        return .result()
    }
}

// MARK: - BrowserGetShownPageIntent

/// The page shown in the front window, for Shortcuts.
struct BrowserGetShownPageIntent: AppIntent {
    static let title: LocalizedStringResource = "Get Shown Page"
    static let description = IntentDescription("Gives the page shown in OpenArc's front window.")

    @MainActor func perform() async throws -> some IntentResult & ReturnsValue<BrowserPageEntity?> {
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

    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        if let page {
            return .result(value: await page.text())
        }
        guard let shown = await BrowserAppIntentsBridge.currentPages().first else {
            return .result(value: "")
        }
        return .result(value: await BrowserPageEntity(shown).text())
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
