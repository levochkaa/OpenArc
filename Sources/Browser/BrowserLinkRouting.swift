// BrowserLinkRouting.swift

import Foundation

// MARK: - BrowserLinkRoute

/// A rule that sends links from other apps to a Space or to the small
/// window. The first matching rule wins; a link no rule matches, or whose
/// Space's window is closed, opens as before. Each rule has one condition,
/// and more rules cover more.
struct BrowserLinkRoute: Codable, Equatable, Identifiable {
    // MARK: Internal

    enum Match: String, Codable, CaseIterable {
        /// The link is on the site or a subdomain, and under the path when the
        /// pattern has one: `github.com/org` matches `docs.github.com/org/repo`.
        case site
        /// The link's address contains the text, ignoring case.
        case contains
    }

    enum Destination: Codable, Hashable {
        /// A profile's Space. Space IDs repeat across profiles, so both are kept.
        case space(profileID: String, spaceID: String)
        case littleWindow
    }

    var id: UUID
    var match: Match
    var pattern: String
    var destination: Destination
    /// The Space's title when the rule was set, shown while its profile is closed.
    var spaceTitle: String?

    /// What the core's router reads of the rule (`Core/openarc-core/src/link_routing.rs`).
    var core: CoreLinkRouteRule {
        CoreLinkRouteRule(kind: match == .site ? .site : .contains, pattern: pattern)
    }

    init(
        id: UUID = UUID(),
        match: Match = .site,
        pattern: String = "",
        destination: Destination,
        spaceTitle: String? = nil,
    ) {
        self.id = id
        self.match = match
        self.pattern = pattern
        self.destination = destination
        self.spaceTitle = spaceTitle
    }

    func matches(_ url: URL) -> Bool {
        coreLinkRouteMatches(url: url.absoluteString, rule: core)
    }
}

// MARK: - BrowserLinkRouter

enum BrowserLinkRouter {
    /// The first rule for a web link; other schemes keep their usual handling.
    static func route(for url: URL, in routes: [BrowserLinkRoute]) -> BrowserLinkRoute? {
        coreLinkRoute(url: url.absoluteString, rules: routes.map(\.core)).map { routes[Int($0)] }
    }
}

// MARK: - BrowserSite

enum BrowserSite {
    /// Whether two web addresses belong to one site: the same registrable
    /// domain, such as `mail.google.com` and `docs.google.com`. Without the
    /// public suffix list, a two-letter country domain keeps its common
    /// second level (`bbc.co.uk`).
    static func isSameSite(_ first: URL, _ second: URL) -> Bool {
        coreIsSameSite(first: first.absoluteString, second: second.absoluteString)
    }
}
