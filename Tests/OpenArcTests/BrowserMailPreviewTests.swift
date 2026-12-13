// BrowserMailPreviewTests.swift

import Foundation
import Testing

@Test func eachGmailAccountHasItsFeed() {
    #expect(BrowserMailFeed.feedURLString(forTabURLString: "https://mail.google.com/mail/u/2/#inbox")
        == "https://mail.google.com/mail/u/2/feed/atom")
    #expect(BrowserMailFeed.feedURLString(forTabURLString: "https://mail.google.com/")
        == "https://mail.google.com/mail/u/0/feed/atom")
    #expect(BrowserMailFeed.feedURLString(forTabURLString: "https://gmail.example/mail/u/0/") == nil)
    #expect(BrowserMailFeed.feedURLString(forTabURLString: "https://mail.google.com.evil.example/") == nil)
}

private let feedText = #"""
<?xml version="1.0" encoding="UTF-8"?>
<feed version="0.3" xmlns="http://purl.org/atom/ns#">
<title>Gmail - Inbox</title><fullcount>12</fullcount>
<entry><title>Hello &amp; welcome</title><summary>not shown</summary>
<link rel="alternate" href="https://mail.google.com/mail/u/0/?message_id=1&amp;view=conv" type="text/html"/>
<author><name>Test Person</name><email>t@example.invalid</email></author></entry>
<entry><title>Trap</title><link href="https://evil.example/"/><author><name>X</name></author></entry>
<entry><title>Trap 2</title><link href="javascript:alert(1)"/><author><name>X</name></author></entry>
</feed>
"""#

@Test func theFeedIsRead() {
    #expect(BrowserMailFeed.preview(forFeedText: nil) == .signedOut, "Refused: no session")
    #expect(BrowserMailFeed.preview(forFeedText: "<html>Sign in</html>") == .signedOut)
    #expect(BrowserMailFeed.preview(forFeedText: "not xml") == .signedOut)
    #expect(BrowserMailFeed.preview(forFeedText: feedText) == .unread(count: 12, messages: [
        BrowserUnreadMail(
            title: "Hello & welcome",
            sender: "Test Person",
            url: "https://mail.google.com/mail/u/0/?message_id=1&view=conv",
        ),
    ]), "A click only ever opens Gmail")
}

@Test @MainActor func mailPreviewsAreOffUntilAskedFor() throws {
    let f = SidebarDragFixture(apps: ["gmail"])
    let id = f.id("gmail")
    #expect(f.model.setPinnedURLString("https://mail.google.com/mail/u/0/", forTabID: id))
    let tab = try #require(f.model.tabs.first { $0.id == id })
    #expect(!f.model.userPreferencesStore.mailPreviewsEnabled)
    #expect(!f.model.isMailPreviewTab(tab))
    f.model.applyMailPreview(.unread(count: 3, messages: []), forTabID: id)
    #expect(f.model.unreadMailCount(forTabID: id) == 0, "Nothing shows while it's off")

    f.model.userPreferencesStore.mailPreviewsEnabled = true
    #expect(f.model.isMailPreviewTab(tab))
    #expect(f.model.unreadMailCount(forTabID: id) == 3)
    #expect(f.model.recentPagesPreviewID(forTab: tab) != nil)
}

@Test @MainActor func aGmailTabListsItsMailOrSaysWhy() throws {
    let f = SidebarDragFixture(apps: ["gmail"])
    let id = f.id("gmail")
    f.model.userPreferencesStore.mailPreviewsEnabled = true
    #expect(f.model.setPinnedURLString("https://mail.google.com/mail/u/0/", forTabID: id))
    let tab = try #require(f.model.tabs.first { $0.id == id })
    let previewID = try #require(f.model.recentPagesPreviewID(forTab: tab))
    func titles() -> [String] { f.model.recentPagesPreviewItems(previewID: previewID).map(\.title) }

    #expect(titles() == [BrowserStrings.mailPreviewLoading])
    f.model.applyMailPreview(.signedOut, forTabID: id)
    #expect(titles() == [BrowserStrings.mailPreviewSignIn])
    f.model.applyMailPreview(.unread(count: 0, messages: []), forTabID: id)
    #expect(titles() == [BrowserStrings.mailPreviewEmpty])
    let url = "https://mail.google.com/mail/u/0/?message_id=1"
    f.model.applyMailPreview(
        .unread(count: 1, messages: [BrowserUnreadMail(title: "Hi", sender: "A", url: url)]),
        forTabID: id,
    )
    #expect(titles() == ["Hi · A"])
    let item = try #require(f.model.recentPagesPreviewItems(previewID: previewID).first)
    #expect(f.model.openRecentPagePreviewItem(id: item.id))
    #expect(f.model.selectedTabID == id)
}

@Test @MainActor func previewChoiceOnlyChangesThePinnedTabThatMadeIt() throws {
    let f = SidebarDragFixture(apps: ["personal", "work"])
    let personal = f.id("personal")
    let work = f.id("work")
    #expect(f.model.setPinnedURLString("https://mail.google.com/mail/u/0/", forTabID: personal))
    #expect(f.model.setPinnedURLString("https://mail.google.com/mail/u/1/", forTabID: work))
    let first = try #require(f.model.tabs.first { $0.id == personal })
    let second = try #require(f.model.tabs.first { $0.id == work })
    f.model.setShowsSidebarPreview(true, forTabID: personal)
    #expect(f.model.isMailPreviewTab(first))
    #expect(!f.model.isMailPreviewTab(second))
    f.model.applyMailPreview(.unread(count: 2, messages: []), forTabID: personal)
    #expect(f.model.unreadMailCount(forTabID: personal) == 2)
    f.model.setShowsSidebarPreview(false, forTabID: personal)
    #expect(f.model.unreadMailCount(forTabID: personal) == 0)
}

@Test @MainActor func aTemporaryGmailTabHasNoPreview() throws {
    let f = SidebarDragFixture(temporary: ["x"])
    f.model.userPreferencesStore.mailPreviewsEnabled = true
    f.driver.emitUpdate(id: f.id("x"), title: "Inbox", urlString: "https://mail.google.com/mail/u/0/")
    let tab = try #require(f.model.tabs.first { $0.id == f.id("x") })
    #expect(!f.model.isMailPreviewTab(tab))
}

// MARK: - FakeMailBrowser

@MainActor private final class FakeMailBrowser: BrowserMailFeedBrowsing {
    var answer = "READY"
    var feed: String?
    private(set) var opened = [String]()
    private(set) var closed = [String]()
    private(set) var fetched = [String]()

    func openPage(urlString: String) -> String {
        opened.append(urlString)
        return "page"
    }

    func closePage(id: String) {
        closed.append(id)
    }

    func evaluate(_: String, inPageWithID _: String, completion: @escaping @MainActor (String?) -> Void) {
        completion(answer)
    }

    func fetchText(
        urlString: String,
        firstPartyURLString _: String,
        inPageWithID _: String,
        completion: @escaping @MainActor (String?) -> Void,
    ) {
        fetched.append(urlString)
        completion(feed)
    }
}

@MainActor private func fetch(_ fetcher: BrowserMailPreviewFetcher) async -> BrowserMailPreview {
    await withCheckedContinuation { continuation in
        fetcher.fetch(feedURLString: "feed") { continuation.resume(returning: $0) }
    }
}

@Test @MainActor func aRefusedFeedMeansSignedOutAndNoPageIsLeft() async {
    let browser = FakeMailBrowser()
    let preview = await fetch(BrowserMailPreviewFetcher(browser: browser, pollInterval: 0.001))
    #expect(preview == .signedOut)
    #expect(browser.opened == ["about:blank"], "The feed never opens as a page: it would ask for a password")
    #expect(browser.fetched == ["feed"])
    #expect(browser.closed == ["page"])
}

@Test @MainActor func anAnsweredFeedIsShown() async {
    let browser = FakeMailBrowser()
    browser.feed = feedText
    let preview = await fetch(BrowserMailPreviewFetcher(browser: browser, pollInterval: 0.001))
    guard case .unread(let count, let messages) = preview else {
        Issue.record("Not read")
        return
    }
    #expect(count == 12 && messages.count == 1)
    #expect(browser.closed == ["page"])
}

@Test @MainActor func twoGmailTabsAreReadInTurn() async {
    let browser = FakeMailBrowser()
    browser.feed = feedText
    let fetcher = BrowserMailPreviewFetcher(browser: browser, pollInterval: 0.001)
    let answers: [BrowserMailPreview] = await withCheckedContinuation { continuation in
        var collected = [BrowserMailPreview]()
        for feed in ["one", "two"] {
            fetcher.fetch(feedURLString: feed) { preview in
                collected.append(preview)
                if collected.count == 2 {
                    continuation.resume(returning: collected)
                }
            }
        }
    }
    #expect(answers.count == 2)
    #expect(browser.fetched == ["one", "two"])
    #expect(browser.closed.count == 2)
}

@Test @MainActor func mailPreviewsUseThePinnedTabsSpaceProfile() throws {
    let fixture = SidebarDragFixture(pinned: [("inbox", nil)])
    let model = fixture.model
    model.profileDirectories = BrowserSpaceProfileDirectories(
        windowProfile: "Default",
        profiles: { [] },
        cachePath: { "/profiles/\($0)" },
    )
    let space = try #require(model.selectedSpaceID)
    let syncID = try #require(model.tabs.first { $0.id == fixture.id("inbox") }?.syncID)
    #expect(model.setProfile("Work", forSpaceID: space))
    fixture.driver.flushPendingCreateEvents()
    let id = try #require(model.tabs.first { $0.syncID == syncID }?.id)
    let windowBrowser = FakeMailBrowser()
    model.outlookMailFetcher = BrowserOutlookMailFetcher(browser: windowBrowser)
    model.mailPreviewFetcher = BrowserMailPreviewFetcher(browser: windowBrowser)
    model.userPreferencesStore.mailPreviewsEnabled = true
    #expect(model.setPinnedURLString("https://outlook.live.com/mail/0/", forTabID: id))
    model.refreshMailPreview(forTabID: id)
    #expect(windowBrowser.opened.isEmpty)
    #expect(model.mailSources[id] == nil)

    var paths = [String]()
    model.makeProfileMailBrowser = { path in
        paths.append(path)
        return FakeMailBrowser()
    }
    model.refreshMailPreview(forTabID: id)
    #expect(model.profileOutlookFetchers["Work"] != nil)
    #expect(model.setPinnedURLString("https://mail.google.com/mail/u/0/", forTabID: id))
    model.refreshMailPreview(forTabID: id)
    #expect(model.profileMailFetchers["Work"] != nil)
    #expect(paths == ["/profiles/Work", "/profiles/Work"])
    #expect(windowBrowser.opened.isEmpty)
}

@Test @MainActor func outlookPreviewsFollowThePinnedAccount() throws {
    let fixture = SidebarDragFixture(apps: ["mail"])
    let model = fixture.model
    let id = fixture.id("mail")
    model.userPreferencesStore.mailPreviewsEnabled = true
    #expect(model.setPinnedURLString("https://outlook.live.com/mail/0/", forTabID: id))
    model.applyMailPreview(.unread(count: 2, messages: []), forTabID: id)
    #expect(model.unreadMailCount(forTabID: id) == 2)
    #expect(model.setPinnedURLString("https://outlook.live.com/mail/1/", forTabID: id))
    #expect(model.unreadMailCount(forTabID: id) == 0)
    let tab = try #require(model.tabs.first { $0.id == id })
    #expect(model.mailPreviewItems(tab: tab).first?.title == BrowserStrings.mailPreviewLoading)
    model.applyMailPreview(.signedOut, forTabID: id)
    #expect(model.mailPreviewItems(tab: tab).first?.title == BrowserStrings.mailPreviewSignInOutlook)
}

@Test @MainActor func outlookPreviewHonorsTheTabChoiceAndRejectsStaleClicks() throws {
    let fixture = SidebarDragFixture(apps: ["mail"])
    let model = fixture.model
    let id = fixture.id("mail")
    let inbox = "https://outlook.live.com/mail/0/"
    try #require(model.setPinnedURLString(inbox, forTabID: id))
    let tab = try #require(model.tabs.first { $0.id == id })
    model.userPreferencesStore.mailPreviewsEnabled = false
    model.setShowsSidebarPreview(true, forTabID: id)
    let previewID = try #require(model.recentPagesPreviewID(forTab: tab))
    let message = BrowserUnreadMail(title: "Test", sender: "A", url: inbox + "inbox/id/a")
    model.applyMailPreview(.unread(count: 1, messages: [message]), forTabID: id)
    let item = try #require(model.recentPagesPreviewItems(previewID: previewID).first)
    #expect(item.urlString == message.url)
    model.setShowsSidebarPreview(false, forTabID: id)
    #expect(model.recentPagesPreviewItems(previewID: previewID).isEmpty)
    model.setShowsSidebarPreview(true, forTabID: id)
    try #require(model.setPinnedURLString("https://outlook.live.com/mail/1/", forTabID: id))
    model.selectTab(id: fixture.id("x"))
    #expect(model.openRecentPagePreviewItem(id: item.id))
    #expect(model.selectedTabID == fixture.id("x"))
    #expect(!fixture.driver.activeTabNavigationURLStrings.contains(message.url))
}

@Test @MainActor func outlookReadsTwoInboxesInOrderAndClosesBoth() async {
    let browser = FakeMailBrowser()
    browser.answer = #"{"messages":[]}"#
    let fetcher = BrowserOutlookMailFetcher(browser: browser, pollInterval: 0.001)
    let answers: [BrowserMailPreview?] = await withCheckedContinuation { continuation in
        var results = [BrowserMailPreview?]()
        for inbox in ["one", "two"] {
            fetcher.fetch(inboxURLString: inbox) { preview in
                results.append(preview)
                if results.count == 2 { continuation.resume(returning: results) }
            }
        }
    }
    #expect(answers == [.unread(count: 0, messages: []), .unread(count: 0, messages: [])])
    #expect(browser.opened == ["one", "two"])
    #expect(browser.closed.count == 2)
}
