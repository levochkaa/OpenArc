// BrowserShareStore.swift

import CryptoKit
import Foundation

// MARK: - BrowserShareLinkEvents

/// What the engine posts when a page opens `openarc://share/<id>`, which the
/// app takes instead of the page. Posted on the main thread.
@objc final class BrowserShareLinkEvents: NSObject {
    @objc static let open = Notification.Name("BrowserShareLinkOpen")
    /// The link's address in `open`'s user info.
    @objc static let urlKey = "url"
}

// MARK: - BrowserShareStore

/// The signed-in account's shared links: publishing, the list Settings shows,
/// and removing. One per profile, like the account.
@MainActor final class BrowserShareStore: ObservableObject {
    // MARK: Internal

    enum LoadState: Equatable {
        case idle
        case loading
        case loaded
        case failed(String)
    }

    private static let fingerprintsKey = "browser.shareFingerprints"

    /// Most recently shared first.
    @Published private(set) var links = [BrowserSharedLink]()
    @Published private(set) var loadState = LoadState.idle

    // MARK: Live links

    /// What a shared Space or folder holds now, nil once it is gone.
    var currentCollection: (BrowserSharedLink) -> BrowserShareCollection? = { _ in nil }

    /// Keeps the window's Spaces observed for `publishChangedLinks()`.
    var sourceObservation: AnyObject?
    /// Reads the links of added shared Spaces and folders again now and then.
    var followTimer: Timer?

    // MARK: Private

    private let transport: (any BrowserShareTransport)?
    private let session: @MainActor () -> BrowserAuthSession?

    private var isPublishingChanges = false

    /// Whether a link can be published now: a server and a signed-in account.
    var canPublish: Bool { transport != nil && session() != nil }
    /// Whether shared links can be read, signed in or not.
    var canRead: Bool { transport != nil }

    /// What each link last published, to tell whether its source changed since.
    private var publishedFingerprints: [String: String] {
        get { UserDefaults.standard.dictionary(forKey: Self.fingerprintsKey) as? [String: String] ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: Self.fingerprintsKey) }
    }

    /// `session` is the profile's signed-in account, nil while signed out.
    init(transport: (any BrowserShareTransport)?, session: @escaping @MainActor () -> BrowserAuthSession?) {
        self.transport = transport
        self.session = session
    }

    static func message(for error: Error) -> String {
        switch error as? BrowserShareError {
        case .signedOut: BrowserStrings.shareSignedOut
        case .notFound: BrowserStrings.shareNotFound
        case .rejected(let message),
             .tooManyRequests(let message):
            message ?? BrowserStrings.shareFailedDetail
        case .server(_, let message): message ?? BrowserStrings.shareFailedDetail
        case nil: (error as? LocalizedError)?.errorDescription ?? BrowserStrings.shareFailedDetail
        }
    }

    /// The parts of a collection a viewer sees, without the icons' pictures.
    static func fingerprint(_ collection: BrowserShareCollection) -> String {
        var lines = [collection.title, collection.icon ?? "", collection.colors.joined(separator: ",")]
        for item in collection.items {
            lines.append([
                item.kind.rawValue, item.title ?? "", item.urlString ?? "", item.icon ?? "",
                item.parent.map(String.init) ?? "",
            ].joined(separator: "\u{1f}"))
        }
        return SHA256.hash(data: Data(lines.joined(separator: "\n").utf8))
            .map { String(format: "%02x", $0) }
            .joined()
    }

    /// The link this Space or folder already has, if it was shared before.
    func link(forSourceID sourceID: String, kind: BrowserShareKind) -> BrowserSharedLink? {
        links.first { $0.sourceID == sourceID && $0.kind == kind }
    }

    /// Publishes, or updates the link the same Space, folder or quote has.
    func publish(_ request: BrowserShareRequest) async throws -> BrowserSharedLink {
        guard let transport, let session = session() else { throw BrowserShareError.signedOut }
        let link = try await transport.publishShare(request, authSession: session)
        links.removeAll { $0.id == link.id }
        links.insert(link, at: 0)
        switch request {
        case .folder(let collection), .space(let collection):
            publishedFingerprints[link.id] = Self.fingerprint(collection)
        case .quote:
            break
        }
        return link
    }

    func refresh() async {
        guard let transport, let session = session() else {
            reset()
            return
        }
        loadState = .loading
        do {
            let fetched = try await transport.listShares(authSession: session)
            // A sign-out or another account while loading drops the answer.
            guard self.session()?.userID == session.userID else { return }
            links = fetched
            loadState = .loaded
        } catch {
            loadState = .failed(Self.message(for: error))
        }
    }

    /// Stops sharing: the link stops working for everyone.
    func remove(_ link: BrowserSharedLink) async throws {
        guard let transport, let session = session() else { throw BrowserShareError.signedOut }
        do {
            try await transport.deleteShare(id: link.id, authSession: session)
        } catch BrowserShareError.notFound {
            // Already gone, as from another Mac.
        }
        links.removeAll { $0.id == link.id }
    }

    func content(id: String) async throws -> BrowserSharedContent {
        guard let transport else { throw BrowserShareError.notFound }
        return try await transport.readShare(id: id)
    }

    /// Forgets the list, as after signing out.
    func reset() {
        guard !links.isEmpty || loadState != .idle else { return }
        links = []
        loadState = .idle
    }

    /// A shared link follows its Space or folder: once the tabs, folders, names
    /// or colors change, the link is published again, so everyone who opens it
    /// gets what is there now. Links whose source is gone stay as they are.
    func publishChangedLinks() async {
        guard canPublish, !isPublishingChanges else { return }
        isPublishingChanges = true
        defer { isPublishingChanges = false }
        if loadState != .loaded {
            await refresh()
        }
        for link in links where link.kind != .quote {
            guard let collection = currentCollection(link) else { continue }
            let fingerprint = Self.fingerprint(collection)
            guard publishedFingerprints[link.id] != fingerprint else { continue }
            _ = try? await publish(link.kind == .folder ? .folder(collection) : .space(collection))
        }
    }
}
