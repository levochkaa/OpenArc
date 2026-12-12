// BrowserCalendars.swift

import AppKit
import Foundation
import UserNotifications

// MARK: - BrowserCalendarState

/// What a pinned calendar tab knows of its meetings. It stays in memory.
enum BrowserCalendarState: Equatable {
    case loading
    case failed
    case events([CoreCalendarEvent])
}

// MARK: - BrowserCalendarFeedLoading

/// Fetches a calendar's private address: its text, nil when it could not be read.
@MainActor protocol BrowserCalendarFeedLoading: AnyObject {
    func load(urlString: String, completion: @escaping @MainActor (String?) -> Void)
}

// MARK: - BrowserCalendarFeedLoader

/// A plain request with no cookies or cache: the address itself is the key to the calendar.
@MainActor final class BrowserCalendarFeedLoader: BrowserCalendarFeedLoading {
    private let session: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 20
        configuration.httpCookieStorage = nil
        configuration.urlCache = nil
        return URLSession(configuration: configuration)
    }()

    func load(urlString: String, completion: @escaping @MainActor (String?) -> Void) {
        guard let url = URL(string: urlString) else {
            completion(nil)
            return
        }
        var request = URLRequest(url: url)
        request.setValue("text/calendar", forHTTPHeaderField: "Accept")
        let session = session
        Task { @MainActor in
            let answer = try? await session.data(for: request)
            let status = (answer?.1 as? HTTPURLResponse)?.statusCode ?? 0
            let text = (200..<300).contains(status) ? answer.flatMap { String(bytes: $0.0, encoding: .utf8) } : nil
            completion(text)
        }
    }
}

// MARK: - BrowserMeetingReminders

/// The meetings already reminded of, across windows: one notification per meeting.
@MainActor enum BrowserMeetingReminders {
    static var reminded = Set<String>()

    /// Posts a meeting's reminder; tests put their own here.
    static var poster: @MainActor (CoreCalendarEvent, Int64, String) -> Void = { event, minutes, url in
        BrowserMeetingReminders.post(event: event, minutesUntil: minutes, urlString: url)
    }

    /// A notification whose click opens `urlString`, as Notify Me's do.
    static func post(event: CoreCalendarEvent, minutesUntil: Int64, urlString: String) {
        let title = event.title.isEmpty ? BrowserStrings.calendarUntitled : event.title
        let body = minutesUntil > 0
            ? String(format: BrowserStrings.calendarReminderSoon, Int(minutesUntil))
            : BrowserStrings.calendarReminderNow
        let identifier = "meeting-\(event.key)"
        BrowserNotificationAuthorization.request { outcome in
            guard outcome == .allowed else { return }
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            content.userInfo = [BrowserPageWatchChecker.urlKey: urlString]
            UNUserNotificationCenter.current().add(UNNotificationRequest(
                identifier: identifier,
                content: content,
                trigger: nil,
            ))
        }
    }
}

// MARK: - BrowserChromeModel + calendars

extension BrowserChromeModel {
    /// A calendar is read again at most this often on its own, and on hover after a minute.
    private static let calendarRefreshInterval: TimeInterval = 300
    /// Meetings are read from half a day back to a day and a half ahead.
    private static let calendarWindowBefore: TimeInterval = 12 * 3600
    private static let calendarWindowAfter: TimeInterval = 36 * 3600
    /// The hover list's item that asks for the address.
    static let calendarFeedPromptItem = "calendar-feed:"

    /// A pinned calendar tab or Favorite, with or without an address yet.
    func isCalendarTab(_ tab: Tab) -> Bool {
        !isIncognito && userPreferencesStore.calendarPreviewsEnabled && tab.placement != .temporary
            && coreCalendarSite(urlString: tab.pinnedURLString ?? tab.urlString) != nil
    }

    func calendarFeedURLString(forTab tab: Tab) -> String? {
        guard isCalendarTab(tab) else { return nil }
        return coreCalendarFeed(feeds: userPreferencesStore.calendarFeeds, key: tab.syncID)
    }

    /// Keeps the address pasted for a calendar tab, or forgets it with nil; an address that is not one changes
    /// nothing. False then.
    @discardableResult func setCalendarFeed(_ text: String?, forTabID tabID: String) -> Bool {
        guard let tab = tabs.first(where: { $0.id == tabID }) else { return false }
        let url: String?
        if let text {
            guard let parsed = coreCalendarFeedUrl(text: text) else { return false }
            url = parsed
        } else {
            url = nil
        }
        userPreferencesStore.calendarFeeds = coreSetCalendarFeed(
            feeds: userPreferencesStore.calendarFeeds,
            key: tab.syncID,
            url: url,
        )
        calendarSources.removeValue(forKey: tabID)
        calendarStates.removeValue(forKey: tabID)
        calendarFetchDates.removeValue(forKey: tabID)
        refreshCalendar(forTabID: tabID)
        onMailPreviewChanged?()
        return true
    }

    /// Every calendar tab whose meetings are older than five minutes.
    func refreshCalendars(now: Date = Date()) {
        for tab in tabs where calendarFeedURLString(forTab: tab) != nil {
            refreshCalendar(forTabID: tab.id, now: now)
        }
    }

    func refreshCalendar(forTabID tabID: String, now: Date = Date(), minimumAge: TimeInterval? = nil) {
        guard let tab = tabs.first(where: { $0.id == tabID }),
              let feed = calendarFeedURLString(forTab: tab) else { return }
        if calendarSources[tabID] != feed {
            calendarSources[tabID] = feed
            calendarStates[tabID] = nil
            calendarFetchDates[tabID] = nil
        }
        guard now.timeIntervalSince(calendarFetchDates[tabID] ?? .distantPast)
            >= (minimumAge ?? Self.calendarRefreshInterval)
        else { return }
        calendarFetchDates[tabID] = now
        if calendarStates[tabID] == nil {
            calendarStates[tabID] = .loading
        }
        calendarFeedLoader.load(urlString: feed) { [weak self] text in
            guard let self, calendarFetchDates[tabID] == now, let current = tabs.first(where: { $0.id == tabID }),
                  calendarFeedURLString(forTab: current) == feed else { return }
            let reference = Date()
            let events = text.flatMap {
                coreCalendarEvents(
                    text: $0,
                    from: Int64((reference - Self.calendarWindowBefore).timeIntervalSince1970),
                    to: Int64((reference + Self.calendarWindowAfter).timeIntervalSince1970),
                    localZone: TimeZone.current.identifier,
                )
            }
            calendarStates[tabID] = events.map { .events($0) } ?? .failed
            onMailPreviewChanged?()
            tickCalendars(now: reference)
        }
    }

    /// The meetings a calendar tab has, none while it reads or failed.
    func calendarEvents(forTabID tabID: String) -> [CoreCalendarEvent] {
        guard let tab = tabs.first(where: { $0.id == tabID }), let feed = calendarFeedURLString(forTab: tab),
              calendarSources[tabID] == feed,
              case .events(let events)? = calendarStates[tabID]
        else { return [] }
        return events
    }

    private func calendarInSelectedSpace(_ tab: Tab) -> Bool {
        guard let selectedSpaceID else { return false }
        return coreCalendarInSelectedSpace(
            placement: tab.placement.core,
            sameSpace: tab.spaceID == selectedSpaceID,
            usesWindowProfile: spaceProfilesByID[selectedSpaceID] == nil,
        )
    }

    func calendarNext(forTabID tabID: String, now: Date = Date()) -> CoreCalendarNext? {
        guard calendarStates[tabID] != nil, let tab = tabs.first(where: { $0.id == tabID }),
              calendarInSelectedSpace(tab) else { return nil }
        return coreCalendarNext(events: calendarEvents(forTabID: tabID), now: Int64(now.timeIntervalSince1970))
    }

    /// The row's caption: Now, "in 12 min", or the time it starts.
    static func calendarCaption(for next: CoreCalendarNext) -> String {
        if next.ongoing {
            return BrowserStrings.calendarNow
        }
        if next.minutesUntil <= 60 {
            return String(format: BrowserStrings.calendarInMinutes, Int(next.minutesUntil))
        }
        return shortTime(next.event.start)
    }

    nonisolated static func shortTime(_ seconds: Int64) -> String {
        let formatter = DateFormatter()
        formatter.dateStyle = .none
        formatter.timeStyle = .short
        return formatter.string(from: Date(timeIntervalSince1970: TimeInterval(seconds)))
    }

    /// The hover list: the meetings still to come, or one row saying why there are none.
    func calendarPreviewItems(tab: Tab, now: Date = Date()) -> [BrowserFolderPreviewItem] {
        guard calendarInSelectedSpace(tab) else { return [] }
        let home = tab.pinnedURLString ?? tab.urlString
        func item(_ title: String, url: String) -> BrowserFolderPreviewItem {
            BrowserFolderPreviewItem(
                id: Self.recentPagesPreviewPrefix + tab.id + "|" + url,
                title: title,
                urlString: url,
                faviconURL: tab.faviconURL,
            )
        }
        guard let feed = calendarFeedURLString(forTab: tab) else {
            return [item(BrowserStrings.calendarNoFeed, url: Self.calendarFeedPromptItem)]
        }
        switch calendarSources[tab.id] == feed ? (calendarStates[tab.id] ?? .loading) : .loading {
        case .loading:
            return [item(BrowserStrings.calendarLoading, url: home)]
        case .failed:
            return [item(BrowserStrings.calendarFailed, url: home)]
        case .events(let events):
            let seconds = Int64(now.timeIntervalSince1970)
            let coming = events.filter { !$0.allDay && $0.end > seconds }.prefix(8)
            guard !coming.isEmpty else { return [item(BrowserStrings.calendarEmpty, url: home)] }
            return coming.map { event in
                let time = event.start <= seconds ? BrowserStrings.calendarNow : Self.shortTime(event.start)
                let title = event.title.isEmpty ? BrowserStrings.calendarUntitled : event.title
                return item("\(time)  \(title)", url: event.joinUrl ?? home)
            }
        }
    }

    /// The hover list's item `urlString` of calendar tab `tab`: a call opens in a new tab, the address item asks for
    /// the address through `onAskForCalendarFeed`, the calendar's own page selects the tab.
    func openCalendarPreviewItem(tab: Tab, urlString: String) {
        guard calendarInSelectedSpace(tab) else { return }
        if urlString == Self.calendarFeedPromptItem {
            onAskForCalendarFeed?(tab.id)
        } else if urlString == tab.pinnedURLString ?? tab.urlString {
            selectTab(id: tab.id)
        } else {
            openMeeting(urlString: urlString)
        }
    }

    /// A call opens in a tab of its own, or the tab that already shows it comes forward.
    func openMeeting(urlString: String) {
        if let open = activeSpaceTabs.first(where: { $0.placement != .app && $0.urlString == urlString }) {
            selectTab(id: open.id)
        } else if let url = URL(string: urlString) {
            openURLInNewTab(url)
        }
    }

    /// The meeting ⌃⌘J joins in the selected Space and its profile.
    func meetingToJoin(now: Date = Date()) -> CoreCalendarEvent? {
        let events = tabs.filter { calendarStates[$0.id] != nil && calendarInSelectedSpace($0) }
            .flatMap { calendarEvents(forTabID: $0.id) }
        return coreCalendarJoinTarget(events: events, now: Int64(now.timeIntervalSince1970))
    }

    /// Join Meeting: the call of the meeting on or about to start.
    @discardableResult func joinMeeting(now: Date = Date()) -> Bool {
        guard let url = meetingToJoin(now: now)?.joinUrl else { return false }
        openMeeting(urlString: url)
        return true
    }

    /// Every 20 seconds and after each read: the rows' captions move on, and meetings about to start remind.
    func tickCalendars(now: Date = Date()) {
        let reminder = userPreferencesStore.meetingReminder
        let seconds = Int64(now.timeIntervalSince1970)
        var hasCalendars = false
        for tab in tabs where calendarFeedURLString(forTab: tab) != nil {
            hasCalendars = true
            refreshCalendar(forTabID: tab.id, now: now)
            guard reminder != .off else { continue }
            let due = coreCalendarReminders(
                events: calendarEvents(forTabID: tab.id),
                now: seconds,
                leadSeconds: reminder.seconds,
                reminded: Array(BrowserMeetingReminders.reminded),
            )
            for event in due {
                BrowserMeetingReminders.reminded.insert(event.key)
                let minutes = max((event.start - seconds + 59) / 60, 0)
                BrowserMeetingReminders.poster(event, minutes, event.joinUrl ?? tab.pinnedURLString ?? tab.urlString)
            }
        }
        if hasCalendars {
            onMailPreviewChanged?()
        }
    }
}
