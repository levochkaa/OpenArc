// BrowserShareModels.swift

import Foundation

// MARK: - BrowserShareKind

enum BrowserShareKind: String, Equatable {
    case space
    case folder
    case quote
    case easel
    case boost
}

// MARK: - BrowserShareItem

/// A tab or a folder of a shared Space or folder. `parent` is the index of an
/// earlier folder in the same list; items without one sit at the top level.
struct BrowserShareItem: Equatable {
    enum Kind: String, Equatable {
        case tab
        case folder
    }

    var kind: Kind
    var title: String?
    var urlString: String?
    var faviconPNG: Data?
    var icon: String?
    var parent: Int?

    static func tab(title: String?, urlString: String, faviconPNG: Data? = nil, parent: Int? = nil) -> Self {
        Self(kind: .tab, title: title, urlString: urlString, faviconPNG: faviconPNG, parent: parent)
    }

    static func folder(title: String?, icon: String? = nil, parent: Int? = nil) -> Self {
        Self(kind: .folder, title: title, icon: icon, parent: parent)
    }
}

// MARK: - BrowserShareCollection

/// A Space or folder as it is shared: its pinned tabs and folders, depth first.
struct BrowserShareCollection: Equatable {
    var sourceID: String
    var title: String
    /// An emoji, or a symbol name.
    var icon: String?
    /// The symbol drawn as a PNG, for viewers without it.
    var iconPNG: Data?
    /// `#RRGGBB`, the leading color first.
    var colors: [String]
    var items: [BrowserShareItem]

    var tabCount: Int { items.count { $0.kind == .tab } }
    var folderCount: Int { items.count { $0.kind == .folder } }
}

// MARK: - BrowserShareQuote

struct BrowserShareQuote: Equatable {
    var text: String
    var title: String?
    /// The page with a text fragment that opens it at the quote.
    var urlString: String
    var faviconPNG: Data?
}

// MARK: - BrowserShareDocument

/// An Easel or a Boost as it is shared: the request the Rust core wrote, as JSON.
struct BrowserShareDocument: Equatable {
    var kind: BrowserShareKind
    var sourceID: String
    var title: String
    var json: String
    /// A Boost's site.
    var host: String?
    /// A Boost with its own JavaScript.
    var hasJavaScript = false
}

// MARK: - BrowserShareRequest

enum BrowserShareRequest: Equatable {
    case space(BrowserShareCollection)
    case folder(BrowserShareCollection)
    case quote(BrowserShareQuote)
    /// An Easel or a Boost.
    case document(BrowserShareDocument)

    // MARK: Internal

    var kind: BrowserShareKind {
        switch self {
        case .space: .space
        case .folder: .folder
        case .quote: .quote
        case .document(let document): document.kind
        }
    }
}

// MARK: - BrowserSharedLink

/// One of the account's links, as the server lists it.
struct BrowserSharedLink: Equatable, Identifiable {
    let id: String
    let kind: BrowserShareKind
    let url: URL
    let sourceID: String
    let title: String
    let excerpt: String?
    let itemCount: Int
    let createdAt: Date
    let updatedAt: Date
}

// MARK: - BrowserSharedContent

/// What anyone with a link reads, to add it: a Space's or folder's tree, or a Boost.
struct BrowserSharedContent: Equatable {
    let id: String
    let kind: BrowserShareKind
    let title: String?
    let icon: String?
    let colors: [String]
    let items: [BrowserShareItem]
    let updatedAt: Date
    /// The link's page.
    var pageURL: URL?
    /// A Boost as the sync protocol writes it, as JSON.
    var boostJSON: String?

    var tabCount: Int { items.count { $0.kind == .tab } }
    var folderCount: Int { items.count { $0.kind == .folder } }
}

// MARK: - BrowserShareError

enum BrowserShareError: Error, Equatable {
    case signedOut
    case notFound
    case tooManyRequests(String?)
    case rejected(String?)
    case server(statusCode: Int, message: String?)

    /// A server from before Easel and Boost links refuses their kind.
    static func isUnsupportedKind(_ error: Error, of request: BrowserShareRequest) -> Bool {
        guard request.kind == .easel || request.kind == .boost,
              case .rejected(let message) = error as? BrowserShareError
        else { return false }
        return message?.hasPrefix("kind") ?? false
    }
}

// MARK: - BrowserShareTransport

protocol BrowserShareTransport: AnyObject, Sendable {
    func publishShare(_ request: BrowserShareRequest, authSession: BrowserAuthSession) async throws
        -> BrowserSharedLink
    func listShares(authSession: BrowserAuthSession) async throws -> [BrowserSharedLink]
    func deleteShare(id: String, authSession: BrowserAuthSession) async throws
    func readShare(id: String) async throws -> BrowserSharedContent
}

// MARK: - BrowserShareLink

/// `openarc://share/<id>`, which a shared page's Add to OpenArc button opens.
enum BrowserShareLink {
    // MARK: Internal

    static let scheme = "openarc"
    static let host = "share"

    /// The identifier a share link names, nil for any other address.
    static func id(from url: URL) -> String? {
        coreShareLinkId(url: url.absoluteString)
    }

    static func url(id: String) -> URL? {
        coreShareLinkUrl(id: id).flatMap(URL.init(string:))
    }

    static func isShareID(_ id: String) -> Bool {
        coreShareIsId(id: id)
    }

    static func dataURL(png: Data) -> String {
        coreSharePngDataUrl(png: png)
    }

    static func png(dataURL: String) -> Data? {
        coreSharePngFromDataUrl(dataUrl: dataURL)
    }
}

extension BrowserShareItem {
    /// `favicons` holds the shared tree's tab favicons, depth first, which the core names by index.
    init(_ core: CoreShareItem, favicons: [Data?] = []) {
        self.init(
            kind: core.kind == .tab ? .tab : .folder,
            title: core.title,
            urlString: core.urlString,
            faviconPNG: core.faviconTab.flatMap { favicons.indices.contains(Int($0)) ? favicons[Int($0)] : nil },
            icon: core.icon,
            parent: core.parent.map(Int.init),
        )
    }

    var core: CoreShareItem {
        CoreShareItem(
            kind: kind == .tab ? .tab : .folder,
            title: title,
            urlString: urlString,
            faviconTab: nil,
            icon: icon,
            parent: parent.flatMap(UInt32.init(exactly:)),
        )
    }
}
