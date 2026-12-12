// BrowserCalendarTests.swift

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

@MainActor private func makeModel() -> (BrowserChromeModel, FakeBrowserTabDriver, FakeCalendarFeedLoader) {
    let driver = FakeBrowserTabDriver()
    let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("OpenArcCalendarTests"))!
    let model = BrowserChromeModel(
        tabDriver: driver,
        sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(tabs: [
            .init(urlString: "https://calendar.google.com/calendar/u/0/r", placement: .spacePinned),
            .init(urlString: "https://one.example"),
        ])),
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

private func feed(start: Date) -> String {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.timeZone = TimeZone(identifier: "UTC")
    formatter.dateFormat = "yyyyMMdd'T'HHmmss'Z'"
    return """
    BEGIN:VCALENDAR
    BEGIN:VEVENT
    UID:review@example.com
    SUMMARY:Design review
    DTSTART:\(formatter.string(from: start))
    DTEND:\(formatter.string(from: start + 1800))
    X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij
    END:VEVENT
    END:VCALENDAR
    """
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
    model.setCalendarFeed(nil, forTabID: calendar.id)
    #expect(model.meetingToJoin() == nil)
}
