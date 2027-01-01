// BrowserMobileLinkChain.swift

import Foundation

/// What began the page's way to an address: a tap, a link from another app, or
/// neither. The redirects that follow, the server's and a page's own, belong to
/// it, as a link often leads through a page that only counts the click.
struct BrowserMobileLinkChain {
    /// A page left alone for longer goes by itself.
    static let timeout = DispatchTimeInterval.seconds(15)

    /// What another app sent, while that leads the way. The app, or the
    /// person, chose the browser for it.
    private(set) var received: URL?

    private var start: DispatchTime?
    /// The load of `received` is still to come.
    private var awaitsReceived = false
    /// When an app opened.
    private var left: DispatchTime?

    /// The browser loads an address of its own or the person's.
    mutating func load(_ url: URL?, now: DispatchTime = .now()) {
        let isReceived = awaitsReceived && url == received
        awaitsReceived = false
        if !isReceived { received = nil }
        start = isReceived ? now : nil
        left = nil
    }

    /// Another app sent the address. `isLoading`: its load has begun already.
    mutating func receive(_ url: URL, isLoading: Bool, now: DispatchTime = .now()) {
        received = url
        awaitsReceived = !isLoading
        start = now
        left = nil
    }

    /// The page goes somewhere, or its server sends it on.
    mutating func navigate(isUserAction: Bool, isHistory: Bool = false, now: DispatchTime = .now()) {
        if isHistory { return load(nil) }
        // For a second after a tap WebKit takes the page's script for the person, who is in the app by then.
        guard isUserAction, left.map({ now > $0 + .seconds(2) }) ?? true else { return }
        received = nil
        start = now
        left = nil
    }

    /// An app opened. What the page tries next, as its App Store page, is for
    /// a person without that app.
    mutating func leave(now: DispatchTime = .now()) { left = now }

    /// Whether the person's tap or another app's link led here.
    func isByPerson(now: DispatchTime = .now()) -> Bool { left == nil && !isOver(now) }

    /// Whether that has opened an app already.
    func hasJustLeft(now: DispatchTime = .now()) -> Bool { left != nil && !isOver(now) }

    /// Whether the tap or the other app's link may take `url` to its app. Not
    /// back to the site it was sent from: its own app was passed over.
    func mayOpenInApp(_ url: URL?, now: DispatchTime = .now()) -> Bool {
        guard isByPerson(now: now) else { return false }
        return received.map { $0.host?.lowercased() != url?.host?.lowercased() } ?? true
    }

    private func isOver(_ now: DispatchTime) -> Bool {
        start.map { now > $0 + Self.timeout } ?? true
    }
}
