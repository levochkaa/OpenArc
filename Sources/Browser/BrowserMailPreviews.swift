// BrowserMailPreviews.swift

import Foundation

// MARK: - BrowserUnreadMail

/// One unread message from Gmail's Atom feed or Outlook's page.
struct BrowserUnreadMail: Equatable {
    let title: String
    let sender: String
    let url: String
}

// MARK: - BrowserMailPreview

/// What a Gmail or Outlook tab has to say. It stays in memory: nothing about mail is saved or sent anywhere.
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
        preview(coreMailPreview(feedText: text))
    }

    static func preview(_ core: CoreMailPreview) -> BrowserMailPreview {
        switch core {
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

// MARK: - BrowserOutlookMailFetcher

/// Reads an Outlook tab's unread mail from its inbox page, opened hidden in the profile, one at a time: the page is
/// asked once a second until it answers (`core_outlook_mail_preview`).
@MainActor final class BrowserOutlookMailFetcher {
    // MARK: Private

    private let browser: BrowserLiveFolderBrowsing
    private let pollInterval: TimeInterval
    private var isFetching = false
    private var waiting = [(String, @MainActor (BrowserMailPreview?) -> Void)]()

    // MARK: Internal

    init(browser: BrowserLiveFolderBrowsing, pollInterval: TimeInterval = 1) {
        self.browser = browser
        self.pollInterval = pollInterval
    }

    /// nil through `completion` when the page never answered.
    func fetch(inboxURLString: String, completion: @escaping @MainActor (BrowserMailPreview?) -> Void) {
        guard !isFetching else {
            waiting.append((inboxURLString, completion))
            return
        }
        isFetching = true
        let page = browser.openPage(urlString: inboxURLString)
        poll(id: page, attemptsLeft: 25, completion: completion)
    }

    private func poll(id: String, attemptsLeft: Int, completion: @escaping @MainActor (BrowserMailPreview?) -> Void) {
        DispatchQueue.main.asyncAfter(deadline: .now() + pollInterval) { [weak self] in
            guard let self else { return }
            browser.evaluate(coreOutlookMailExpression(), inPageWithID: id) { [weak self] value in
                guard let self else { return }
                if let preview = coreOutlookMailPreview(answer: value) {
                    finish(id: id, BrowserMailFeed.preview(preview), completion)
                } else if attemptsLeft > 0 {
                    poll(id: id, attemptsLeft: attemptsLeft - 1, completion: completion)
                } else {
                    finish(id: id, nil, completion)
                }
            }
        }
    }

    private func finish(
        id: String,
        _ preview: BrowserMailPreview?,
        _ completion: @MainActor (BrowserMailPreview?) -> Void,
    ) {
        browser.closePage(id: id)
        isFetching = false
        completion(preview)
        if !waiting.isEmpty {
            let (inbox, next) = waiting.removeFirst()
            fetch(inboxURLString: inbox, completion: next)
        }
    }
}

// MARK: - BrowserMailSource

struct BrowserMailSource: Equatable {
    enum Inbox: Equatable {
        case gmail(String)
        case outlook(String)
    }

    let inbox: Inbox
    let profile: String?
}

// MARK: - BrowserChromeModel + mail previews

extension BrowserChromeModel {
    private static let mailRefreshInterval: TimeInterval = 60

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

    private func mailSource(for tab: Tab) -> BrowserMailSource? {
        guard !isIncognito, tab.placement != .temporary else { return nil }
        let address = tab.pinnedURLString ?? tab.urlString
        let profile = tab.placement == .app ? nil : spaceProfilesByID[tab.spaceID]
        if let feed = BrowserMailFeed.feedURLString(forTabURLString: address) {
            return BrowserMailSource(inbox: .gmail(feed), profile: profile)
        }
        if let inbox = coreOutlookMailUrl(tabUrlString: address) {
            return BrowserMailSource(inbox: .outlook(inbox), profile: profile)
        }
        return nil
    }

    func isMailPreviewTab(_ tab: Tab) -> Bool {
        mailSource(for: tab) != nil && showsSidebarPreview(forTab: tab)
    }

    private func mailPreview(for tab: Tab) -> BrowserMailPreview? {
        guard isMailPreviewTab(tab), mailSources[tab.id] == mailSource(for: tab) else { return nil }
        return mailPreviews[tab.id]
    }

    func unreadMailCount(forTabID tabID: String) -> Int {
        guard let tab = tabs.first(where: { $0.id == tabID }),
              case .unread(let count, _)? = mailPreview(for: tab)
        else {
            return 0
        }
        return count
    }

    /// Pinned Gmail and Outlook tabs and Favorites, each no more than once a minute.
    func refreshMailPreviews(now: Date = Date()) {
        for tab in tabs where isMailPreviewTab(tab) {
            refreshMailPreview(forTabID: tab.id, now: now)
        }
    }

    func refreshMailPreview(forTabID tabID: String, now: Date = Date()) {
        guard let tab = tabs.first(where: { $0.id == tabID }), showsSidebarPreview(forTab: tab),
              let source = mailSource(for: tab),
              source != mailSources[tabID] || now.timeIntervalSince(mailPreviewDates[tabID] ?? .distantPast) >= Self
                .mailRefreshInterval
        else { return }
        if let profile = source.profile {
            guard let path = profileDirectories?.cachePath(profile) else { return }
            switch source.inbox {
            case .gmail where profileMailFetchers[profile] == nil:
                guard let browser = makeProfileMailBrowser?(path) else { return }
                profileMailFetchers[profile] = BrowserMailPreviewFetcher(browser: browser)
            case .outlook where profileOutlookFetchers[profile] == nil:
                guard let browser = makeProfileMailBrowser?(path) else { return }
                profileOutlookFetchers[profile] = BrowserOutlookMailFetcher(browser: browser)
            default: break
            }
        }
        let receive: @MainActor (BrowserMailPreview?) -> Void = { [weak self] preview in
            guard let self, let preview, mailPreviewDates[tabID] == now,
                  let current = tabs.first(where: { $0.id == tabID }), isMailPreviewTab(current),
                  mailSource(for: current) == source else { return }
            applyMailPreview(preview, forTabID: tabID)
        }
        if mailSources[tabID] != source {
            mailPreviews[tabID] = .loading
            mailSources[tabID] = source
        }
        mailPreviewDates[tabID] = now
        switch source.inbox {
        case .gmail(let feed):
            let fetcher = source.profile.map { profileMailFetchers[$0] } ?? mailPreviewFetcher
            fetcher?.fetch(feedURLString: feed) { receive($0) }
        case .outlook(let inbox):
            let fetcher = source.profile.map { profileOutlookFetchers[$0] } ?? outlookMailFetcher
            fetcher?.fetch(inboxURLString: inbox, completion: receive)
        }
    }

    func applyMailPreview(_ preview: BrowserMailPreview, forTabID tabID: String) {
        guard let tab = tabs.first(where: { $0.id == tabID }), let source = mailSource(for: tab) else { return }
        mailSources[tabID] = source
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
        switch mailPreview(for: tab) ?? .loading {
        case .loading:
            return [item(BrowserStrings.mailPreviewLoading, url: home)]
        case .signedOut:
            let outlook =
                if case .outlook? = mailSources[tab.id]?.inbox {
                    true
                } else {
                    false
                }
            return [item(
                outlook ? BrowserStrings.mailPreviewSignInOutlook : BrowserStrings.mailPreviewSignIn,
                url: home,
            )]
        case .unread(_, let messages) where messages.isEmpty:
            return [item(BrowserStrings.mailPreviewEmpty, url: home)]
        case .unread(_, let messages):
            return messages.map { message in
                item(message.sender.isEmpty ? message.title : "\(message.title) · \(message.sender)", url: message.url)
            }
        }
    }
}
