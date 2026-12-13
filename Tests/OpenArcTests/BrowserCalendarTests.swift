// BrowserCalendarTests.swift

import AppKit
import Foundation
import Testing

// MARK: - FakeCalendarFeedLoader

@MainActor private final class FakeCalendarFeedLoader: BrowserCalendarFeedLoading {
    var text: String?
    var requests = [String]()
    var deferred = false
    var pending = [@MainActor (String?) -> Void]()

    func load(urlString: String, completion: @escaping @MainActor (String?) -> Void) {
        requests.append(urlString)
        if deferred { pending.append(completion) } else { completion(text) }
    }
}

@MainActor private func makeModel(
    placement: BrowserTabPlacement = .spacePinned,
    page: String = "https://calendar.google.com/calendar/u/0/r",
    home: String? = nil,
)
-> (BrowserChromeModel, FakeBrowserTabDriver, FakeCalendarFeedLoader) {
    let driver = FakeBrowserTabDriver()
    let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("OpenArcCalendarTests"))!
    let model = BrowserChromeModel(
        tabDriver: driver,
        sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(
            spaces: [
                .init(id: "home", title: "Home", systemImageName: "house"),
                .init(id: "other", title: "Other", systemImageName: "star"),
                .init(id: "work", title: "Work", systemImageName: "briefcase", profileDirectory: "Profile 2"),
            ],
            tabs: [
                .init(
                    id: "calendar",
                    urlString: page,
                    pinnedURLString: home,
                    placement: placement,
                    spaceID: placement == .app ? nil : "home",
                ),
                .init(urlString: "https://one.example", spaceID: "home"),
            ],
        )),
        sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 1),
        commandBarSuggestionProvider: FakeSuggestionProvider(),
        userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
        shortcutStore: BrowserShortcutStore(userDefaults: defaults),
        extensionManager: FakeBrowserExtensionManager(),
        windowTitleHandler: { _ in },
        allTabsClosedHandler: {},
    )
    model.handleContextReady()
    driver.flushPendingCreateEvents()
    for tab in model.tabs {
        driver.emitTabCreationState(id: tab.id, state: .ready)
    }
    let loader = FakeCalendarFeedLoader()
    model.calendarFeedLoader = loader
    model.userPreferencesStore.calendarFeeds = nil
    model.userPreferencesStore.calendarPreviewsEnabled = true
    model.userPreferencesStore.meetingReminder = .oneMinute
    return (model, driver, loader)
}

private func feed(start: Date, overlapping: Bool = false) -> String {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.timeZone = TimeZone(identifier: "UTC")
    formatter.dateFormat = "yyyyMMdd'T'HHmmss'Z'"
    let earlier = overlapping
        ? """
        BEGIN:VEVENT
        UID:earlier@example.com
        SUMMARY:Earlier
        DTSTART:\(formatter.string(from: start - 300))
        DTEND:\(formatter.string(from: start + 1560))
        X-GOOGLE-CONFERENCE:https://meet.google.com/aaa-bbbb-ccc
        END:VEVENT
        """
        : ""
    return """
    BEGIN:VCALENDAR
    \(earlier)
    BEGIN:VEVENT
    UID:review@example.com
    SUMMARY:Design review
    DTSTART:\(formatter.string(from: start))
    DTEND:\(formatter.string(from: start + 1860))
    X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij
    END:VEVENT
    END:VCALENDAR
    """
}

@Test(arguments: [BrowserTabPlacement.app, .spacePinned])
@MainActor func restoredCalendarReadsItsFeedWhileShowingAnotherPage(placement: BrowserTabPlacement) throws {
    let home = "https://outlook.live.com/calendar/team/"
    let away = "https://example.org/away"
    let (model, _, loader) = makeModel(placement: placement, page: away, home: home)
    let tab = try #require(model.tabs.first { $0.syncID == "calendar" })
    #expect(tab.urlString == away)
    #expect(tab.pinnedURLString == home)
    model.userPreferencesStore.calendarFeeds = #"{"calendar":"https://example.org/team.ics"}"#
    model.tickCalendars()
    #expect(loader.requests == ["https://example.org/team.ics"])
}

@Test @MainActor func aPinnedCalendarShowsItsNextMeetingAndJoinsIt() throws {
    let (model, _, loader) = makeModel()
    let calendar = try #require(model.tabs.first { $0.placement == .spacePinned })
    #expect(model.isCalendarTab(calendar))
    #expect(model.calendarPreviewItems(tab: calendar).map(\.title) == [BrowserStrings.calendarNoFeed])
    #expect(!model.setCalendarFeed("not an address", forTabID: calendar.id))

    let now = Date()
    loader.text = feed(start: now + 4 * 60)
    var reminders = [String]()
    let previous = BrowserMeetingReminders.poster
    let reminded = BrowserMeetingReminders.reminded
    defer {
        BrowserMeetingReminders.poster = previous
        BrowserMeetingReminders.reminded = reminded
    }
    BrowserMeetingReminders.reminded = []
    BrowserMeetingReminders.poster = { event, _, url in reminders.append("\(event.title) \(url)") }
    #expect(model.setCalendarFeed("webcal://example.com/basic.ics", forTabID: calendar.id))
    #expect(loader.requests == ["https://example.com/basic.ics"], "a webcal address is read over https")

    let next = try #require(model.calendarNext(forTabID: calendar.id, now: now))
    #expect(next.event.title == "Design review")
    #expect(next.joinable, "a call within five minutes can be joined")
    #expect(BrowserChromeModel.calendarCaption(for: next) == String(format: BrowserStrings.calendarInMinutes, 4))
    #expect(model.calendarPreviewItems(tab: calendar, now: now).count == 1)

    model.tickCalendars(now: now + 3 * 60 + 10)
    #expect(reminders == ["Design review https://meet.google.com/abc-defg-hij"], "one minute before it starts")
    model.tickCalendars(now: now + 3 * 60 + 30)
    #expect(reminders.count == 1, "a meeting reminds once")

    let before = model.tabs.count
    #expect(model.joinMeeting(now: now))
    #expect(model.tabs.count == before + 1)
    #expect(model.currentTab?.urlString == "https://meet.google.com/abc-defg-hij")
    #expect(model.joinMeeting(now: now))
    #expect(model.tabs.count == before + 1, "the call's tab comes forward again")

    model.setCalendarFeed(nil, forTabID: calendar.id)
    #expect(model.calendarNext(forTabID: calendar.id, now: now) == nil)
}

@Test(arguments: [BrowserTabPlacement.app, .spacePinned])
@MainActor func calendarButtonAndShortcutJoinTheSameCall(placement: BrowserTabPlacement) throws {
    let (model, _, loader) = makeModel(placement: placement)
    let calendar = try #require(model.tabs.first { $0.placement == placement })
    model.userPreferencesStore.meetingReminder = .off
    let now = Date()
    loader.text = feed(start: now + 240, overlapping: true)
    try #require(model.setCalendarFeed("https://example.org/calls.ics", forTabID: calendar.id))
    let state = BrowserNativeSidebarState(model: model, snapshot: model.sidebarSnapshot, sidebarWidth: 228)
    let sidebar = BrowserNativeSidebarNSView(state: state, header: NSView(), footer: NSView())
    sidebar.frame = CGRect(x: 0, y: 0, width: 228, height: 600)
    sidebar.refresh()
    sidebar.layoutSubtreeIfNeeded()
    func descendants(_ root: NSView) -> [NSView] { [root] + root.subviews.flatMap(descendants) }
    let button = try #require(descendants(sidebar).first {
        $0.accessibilityIdentifier() == "browser.sidebar.calendar-join.\(calendar.id)"
    } as? BrowserSidebarJoinButton)
    let row = try #require(button.superview as? BrowserNativeSidebarRowNSView)
    #expect(!button.isHidden)
    #expect(!row.captionLabel.isHidden)
    #expect(row.captionLabel.stringValue == String(format: BrowserStrings.calendarInMinutes, 4))
    #expect(row.calendarMeeting?.title == "Design review")
    #expect(row.bounds.contains(button.frame))
    #expect(!button.frame.intersects(row.captionLabel.frame))
    let center = row.convert(CGPoint(x: button.frame.midX, y: button.frame.midY), to: row.superview)
    #expect(row.hitTest(center) === button)
    let call = "https://meet.google.com/abc-defg-hij"
    #expect(button.accessibilityPerformPress())
    #expect(model.currentTab?.urlString == call)
    let opened = model.selectedTabID
    #expect(model.joinMeeting(now: now))
    #expect(model.selectedTabID == opened)
    model.selectSpace(id: "other")
    #expect((model.meetingToJoin(now: now)?.joinUrl == call) == (placement == .app))
    model.selectSpace(id: "work")
    #expect(model.meetingToJoin(now: now) == nil)
    #expect(model.calendarNext(forTabID: calendar.id, now: now) == nil)
    #expect(model.calendarPreviewItems(tab: calendar, now: now).isEmpty)
    let count = model.tabs.count
    model.openCalendarPreviewItem(tab: calendar, urlString: call)
    #expect(!model.joinMeeting(now: now))
    #expect(model.tabs.count == count)

    if placement == .app {
        row.frame.size = CGSize(width: 47, height: 47)
        row.calendarMeeting = .init(
            title: "Later",
            caption: "in 59 min",
            joinable: false,
        )
        row.layoutSubtreeIfNeeded()
        #expect(button.isHidden)
        #expect(row.captionLabel.intrinsicContentSize.width <= row.captionLabel.bounds.width)
    }
}

@Test func outlookTabsReadTheirInboxPage() throws {
    #expect(coreOutlookMailUrl(tabUrlString: "https://outlook.live.com/mail/0/inbox") ==
        "https://outlook.live.com/mail/0/")
    #expect(coreOutlookMailUrl(tabUrlString: "https://outlook.live.com/calendar/0/") == nil)
    #expect(try BrowserMailFeed.preview(#require(coreOutlookMailPreview(answer: "SIGNED_OUT"))) == .signedOut)
}

@Test @MainActor func replacingTheCalendarDiscardsThePreviousAnswer() throws {
    let (model, _, loader) = makeModel()
    let calendar = try #require(model.tabs.first { $0.placement == .spacePinned })
    model.userPreferencesStore.meetingReminder = .off
    loader.deferred = true
    #expect(model.setCalendarFeed("https://example.org/first.ics", forTabID: calendar.id))
    #expect(model.setCalendarFeed("https://example.org/second.ics", forTabID: calendar.id))
    try #require(loader.pending.count == 2)
    loader.pending[1](feed(start: Date() + 120))
    loader.pending[0](nil)
    #expect(model.calendarNext(forTabID: calendar.id)?.event.title == "Design review")
    let old = try #require(model.calendarPreviewItems(tab: calendar).first)
    model.setCalendarFeed(nil, forTabID: calendar.id)
    #expect(model.meetingToJoin() == nil)
    let count = model.tabs.count
    #expect(model.openRecentPagePreviewItem(id: old.id))
    #expect(model.tabs.count == count)
}
