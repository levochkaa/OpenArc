// BrowserMailPreviews.swift

import Foundation

// MARK: - BrowserUnreadMail

/// One unread message from Gmail's Atom feed.
struct BrowserUnreadMail: Equatable {
    let title: String
    let sender: String
    let url: String
}

// MARK: - BrowserMailPreview

/// What a Gmail tab has to say. It stays in memory: nothing about mail is saved or sent anywhere.
enum BrowserMailPreview: Equatable {
    case loading
    case signedOut
    case unread(count: Int, messages: [BrowserUnreadMail])
}

// MARK: - BrowserMailFeed

/// The feed's address and reading live in the Rust core (`mail_feed`, docs/rust-core.md).
enum BrowserMailFeed {
    static let host = "mail.google.com"

    /// The feed of the account the tab shows.
    static func feedURLString(forTabURLString urlString: String) -> String? {
        coreMailFeedUrl(tabUrlString: urlString)
    }

    /// nil text is a refused request: Gmail answers 401 without a session.
    static func preview(forFeedText text: String?) -> BrowserMailPreview {
        switch coreMailPreview(feedText: text) {
        case .signedOut:
            .signedOut
        case .unread(let count, let messages):
            .unread(
                count: Int(count),
                messages: messages.map { BrowserUnreadMail(title: $0.title, sender: $0.sender, url: $0.url) },
            )
        }
    }
}

// MARK: - BrowserMailFeedBrowsing

protocol BrowserMailFeedBrowsing: BrowserLiveFolderBrowsing {
    /// With the page's profile and cookies. Never shows a password window; nil when refused.
    func fetchText(
        urlString: String,
        firstPartyURLString: String,
        inPageWithID id: String,
        completion: @escaping @MainActor (String?) -> Void,
    )
}

// MARK: - BrowserMailPreviewFetcher

/// Reads a tab's feed through a blank hidden page of the same profile, one at a time.
@MainActor final class BrowserMailPreviewFetcher {
    // MARK: Private

    private let browser: BrowserMailFeedBrowsing
    private let pollInterval: TimeInterval
    private var isFetching = false
    private var waiting = [(String, @MainActor (BrowserMailPreview) -> Void)]()

    // MARK: Internal

    init(browser: BrowserMailFeedBrowsing, pollInterval: TimeInterval = 0.2) {
        self.browser = browser
        self.pollInterval = pollInterval
    }

    func fetch(feedURLString: String, completion: @escaping @MainActor (BrowserMailPreview) -> Void) {
        guard !isFetching else {
            waiting.append((feedURLString, completion))
            return
        }
        isFetching = true
        let page = browser.openPage(urlString: "about:blank")
        waitForPage(id: page, attemptsLeft: 25, feedURLString: feedURLString, completion: completion)
    }

    private func waitForPage(
        id: String,
        attemptsLeft: Int,
        feedURLString: String,
        completion: @escaping @MainActor (BrowserMailPreview) -> Void,
    ) {
        DispatchQueue.main.asyncAfter(deadline: .now() + pollInterval) { [weak self] in
            guard let self else { return }
            browser.evaluate("'READY'", inPageWithID: id) { [weak self] value in
                guard let self else { return }
                if value == "READY" {
                    browser.fetchText(
                        urlString: feedURLString,
                        firstPartyURLString: "https://\(BrowserMailFeed.host)/",
                        inPageWithID: id,
                    ) { [weak self] text in
                        self?.finish(id: id, BrowserMailFeed.preview(forFeedText: text), completion)
                    }
                } else if attemptsLeft > 0 {
                    waitForPage(
                        id: id,
                        attemptsLeft: attemptsLeft - 1,
                        feedURLString: feedURLString,
                        completion: completion,
                    )
                } else {
                    finish(id: id, .signedOut, completion)
                }
            }
        }
    }

    private func finish(
        id: String,
        _ preview: BrowserMailPreview,
        _ completion: @MainActor (BrowserMailPreview) -> Void,
    ) {
        browser.closePage(id: id)
        isFetching = false
        completion(preview)
        if !waiting.isEmpty {
            let (feed, next) = waiting.removeFirst()
            fetch(feedURLString: feed, completion: next)
        }
    }
}

// MARK: - BrowserChromeModel + mail previews

extension BrowserChromeModel {
    private static let mailRefreshInterval: TimeInterval = 60

    private func mailFeedURLString(forTab tab: Tab) -> String? {
        let address = tab.pinnedURLString ?? tab.urlString
        guard tab.placement != .temporary, let feed = BrowserMailFeed.feedURLString(forTabURLString: address),
              userPreferencesStore.sidebarPreviewShows(urlString: address, tabID: tab.syncID)
        else { return nil }
        return feed
    }

    /// A pinned tab or Favorite on a site with a hover preview: its menu offers Show Hover Preview.
    func hasSidebarPreviewChoice(forTab tab: Tab) -> Bool {
        tab.placement != .temporary && coreSidebarPreviewKind(url: tab.pinnedURLString ?? tab.urlString) != nil
    }

    func showsSidebarPreview(forTab tab: Tab) -> Bool {
        hasSidebarPreviewChoice(forTab: tab)
            && userPreferencesStore.sidebarPreviewShows(
                urlString: tab.pinnedURLString ?? tab.urlString,
                tabID: tab.syncID,
            )
    }

    /// The menu changes just this pinned tab, even when another tab opens the same site.
    func setShowsSidebarPreview(_ shows: Bool, forTabID tabID: String) {
        guard let tab = tabs.first(where: { $0.id == tabID }), hasSidebarPreviewChoice(forTab: tab) else { return }
        setShowsSidebarPreview(shows, forURLString: tab.pinnedURLString ?? tab.urlString, tabID: tab.syncID)
    }

    func setShowsSidebarPreview(_ shows: Bool, forURLString urlString: String, tabID: String? = nil) {
        userPreferencesStore.setSidebarPreview(shows, forURLString: urlString, tabID: tabID)
        objectWillChange.send()
        onMailPreviewChanged?()
        refreshMailPreviews()
    }

    func isMailPreviewTab(_ tab: Tab) -> Bool {
        mailFeedURLString(forTab: tab) != nil
    }

    func unreadMailCount(forTabID tabID: String) -> Int {
        guard let tab = tabs.first(where: { $0.id == tabID }), isMailPreviewTab(tab),
              case .unread(let count, _)? = mailPreviews[tabID]
        else {
            return 0
        }
        return count
    }

    /// Pinned Gmail tabs and Favorites, each no more than once a minute.
    func refreshMailPreviews(now: Date = Date()) {
        for tab in tabs where isMailPreviewTab(tab) {
            refreshMailPreview(forTabID: tab.id, now: now)
        }
    }

    func refreshMailPreview(forTabID tabID: String, now: Date = Date()) {
        guard let tab = tabs.first(where: { $0.id == tabID }), let fetcher = mailPreviewFetcher,
              let feed = mailFeedURLString(forTab: tab),
              now.timeIntervalSince(mailPreviewDates[tabID] ?? .distantPast) >= Self.mailRefreshInterval
        else { return }
        mailPreviewDates[tabID] = now
        if mailPreviews[tabID] == nil {
            mailPreviews[tabID] = .loading
        }
        fetcher.fetch(feedURLString: feed) { [weak self] preview in
            self?.applyMailPreview(preview, forTabID: tabID)
        }
    }

    func applyMailPreview(_ preview: BrowserMailPreview, forTabID tabID: String) {
        mailPreviews[tabID] = preview
        onMailPreviewChanged?()
    }

    func mailPreviewItems(tab: Tab) -> [BrowserFolderPreviewItem] {
        let home = tab.pinnedURLString ?? tab.urlString
        func item(_ title: String, url: String) -> BrowserFolderPreviewItem {
            BrowserFolderPreviewItem(
                id: Self.recentPagesPreviewPrefix + tab.id + "|" + url,
                title: title,
                urlString: url,
                faviconURL: tab.faviconURL,
            )
        }
        switch mailPreviews[tab.id] ?? .loading {
        case .loading:
            return [item(BrowserStrings.mailPreviewLoading, url: home)]
        case .signedOut:
            return [item(BrowserStrings.mailPreviewSignIn, url: home)]
        case .unread(_, let messages) where messages.isEmpty:
            return [item(BrowserStrings.mailPreviewEmpty, url: home)]
        case .unread(_, let messages):
            return messages.map { message in
                item(message.sender.isEmpty ? message.title : "\(message.title) · \(message.sender)", url: message.url)
            }
        }
    }
}
