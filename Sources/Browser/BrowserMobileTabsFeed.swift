// BrowserMobileTabsFeed.swift

import Foundation

// MARK: - BrowserMobileTabsFeed

/// The tabs of the account's phones and tablets, as a computer lists them
/// under From iPhone. A computer only reads them: they are no Space's, and
/// opening one makes an ordinary tab here.
@MainActor final class BrowserMobileTabsFeed: BrowserSyncMobileTabApplying {
    // MARK: Internal

    static let didChange = Notification.Name("BrowserMobileTabsFeed.didChange")
    /// The default profile's feed: mobile tabs follow that profile's account, as boosts do.
    weak static var current: BrowserMobileTabsFeed?

    /// The latest used first.
    private(set) var tabs = [BrowserSyncMobileTabEntry]()

    private(set) var groups = [CoreMobileTabGroup]()

    // MARK: Private

    private let load: () throws -> BrowserSyncMobileTabState?

    init(store: BrowserSQLiteSessionStore) {
        self.load = { [weak store] in try store?.loadSyncMobileTabState() }
        reload()
    }

    init(load: @escaping () throws -> BrowserSyncMobileTabState?) {
        self.load = load
        reload()
    }

    static func ordered(_ state: BrowserSyncMobileTabState?) -> [BrowserSyncMobileTabEntry] {
        guard let state else { return [] }
        return coreMobileTabFeed(state: state.core).map(BrowserSyncMobileTabEntry.init)
    }

    /// A computer has no mobile tabs of its own to upload.
    func localSyncMobileTabs() -> [BrowserSyncMobileTabEntry] { [] }

    func syncMobileTabsDidChange() { reload() }

    private func reload() {
        let next = Self.ordered(try? load())
        guard next != tabs else { return }
        tabs = next
        groups = coreMobileTabGroups(tabs: next.map(\.core))
        NotificationCenter.default.post(name: Self.didChange, object: self)
    }
}
