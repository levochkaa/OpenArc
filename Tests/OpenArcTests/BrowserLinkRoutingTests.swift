// BrowserLinkRoutingTests.swift

import Foundation
import Testing

// MARK: - BrowserLinkRoutingTests

@MainActor struct BrowserLinkRoutingTests {
    @Test func aSiteRuleMatchesTheSiteItsSubdomainsAndItsPath() throws {
        let site = BrowserLinkRoute(match: .site, pattern: " https://www.GitHub.com/org/ ", destination: .littleWindow)
        for match in ["https://github.com/org", "https://docs.github.com/org/repo", "http://www.github.com/ORG/a"] {
            #expect(try site.matches(#require(URL(string: match))), "\(match)")
        }
        for miss in ["https://github.com/organization", "https://github.com/", "https://notgithub.com/org"] {
            #expect(try !site.matches(#require(URL(string: miss))), "\(miss)")
        }

        let host = BrowserLinkRoute(match: .site, pattern: "localhost:3000", destination: .littleWindow)
        #expect(try host.matches(#require(URL(string: "http://localhost:3000/a"))))
        #expect(try !host.matches(#require(URL(string: "http://localhost:4000/a"))))
        let defaultPort = BrowserLinkRoute(match: .site, pattern: "example.com:443", destination: .littleWindow)
        #expect(try defaultPort.matches(#require(URL(string: "https://example.com/"))))
        #expect(try site.matches(#require(URL(string: "https://github.com./org/x"))), "A trailing dot is the same host")
        let decoded = BrowserLinkRoute(match: .contains, pattern: "café", destination: .littleWindow)
        #expect(try decoded.matches(#require(URL(string: "https://example.com/caf%C3%A9"))))
        #expect(try !BrowserLinkRoute(match: .site, pattern: "  ", destination: .littleWindow)
            .matches(#require(URL(string: "https://example.com"))))
    }

    @Test func theFirstMatchingRuleWinsForWebLinksOnly() throws {
        let contains = BrowserLinkRoute(match: .contains, pattern: "Meet", destination: .littleWindow)
        let space = BrowserLinkRoute(
            match: .site,
            pattern: "google.com",
            destination: .space(profileID: "Default", spaceID: "work"),
        )
        let routes = [contains, space]
        #expect(try BrowserLinkRouter
            .route(for: #require(URL(string: "https://meet.google.com/x")), in: routes) == contains)
        #expect(try BrowserLinkRouter.route(for: #require(URL(string: "https://mail.google.com")), in: routes) == space)
        #expect(try BrowserLinkRouter.route(for: #require(URL(string: "https://example.com")), in: routes) == nil)
        #expect(try BrowserLinkRouter.route(for: #require(URL(string: "mailto:meet@google.com")), in: routes) == nil)
    }

    @Test func rulesPersistInTheirOrder() throws {
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserLinkRoutingTests")))
        let routes = [
            BrowserLinkRoute(
                pattern: "figma.com",
                destination: .space(profileID: "Work", spaceID: "s"),
                spaceTitle: "Design",
            ),
            BrowserLinkRoute(match: .contains, pattern: "zoom", destination: .littleWindow),
        ]
        BrowserUserPreferencesStore(userDefaults: defaults).linkRoutes = routes
        #expect(BrowserUserPreferencesStore(userDefaults: defaults).linkRoutes == routes)
    }

    @Test func aRoutedLinkOpensAsATabOfItsSpace() throws {
        let f = SidebarDragFixture(temporary: ["x"])
        #expect(f.model.selectedSpaceID == "s")
        f.model.userPreferencesStore.littleArcEnabled = false
        #expect(f.model.canOpenLittleWindow && !f.model.opensExternalLinksInLittleWindow)

        let url = try #require(URL(string: "https://figma.com/file"))
        #expect(f.model.openURL(url, inSpaceWithID: "t"))
        #expect(f.model.selectedSpaceID == "t")
        #expect(f.driver.createdTabRequests.last?.urlString == url.absoluteString)
        #expect(f.model.tabs.first { $0.id == f.model.selectedTabID }?.spaceID == "t")

        let created = f.driver.createdTabRequests.count
        #expect(!f.model.openURL(url, inSpaceWithID: "deleted"), "A deleted Space lets the link open as usual")
        #expect(f.driver.createdTabRequests.count == created && f.model.selectedSpaceID == "t")
    }
}

// MARK: - BrowserPeekOtherSitesTests

@MainActor struct BrowserPeekOtherSitesTests {
    @Test func sitesCompareByRegistrableDomain() throws {
        let pairs: [(String, String, Bool)] = [
            ("https://mail.google.com", "https://docs.google.com/a", true),
            ("https://github.com", "https://gist.github.com", true),
            ("https://news.bbc.co.uk", "https://www.bbc.co.uk", true),
            ("https://example.co.uk", "https://other.co.uk", false),
            ("https://example.com", "https://example.org", false),
            ("http://127.0.0.1:3000", "http://127.0.0.2:3000", false),
        ]
        for (first, second, same) in pairs {
            #expect(
                try BrowserSite.isSameSite(#require(URL(string: first)), #require(URL(string: second))) == same,
                "\(first) \(second)",
            )
        }
    }

    @Test func onlyPinnedTabsAndFavoritesPeekLinksToOtherSitesWhenTurnedOn() {
        let f = SidebarDragFixture(pinned: [("a", nil)], temporary: ["x"], apps: ["m"])
        let pinned = f.id("a")
        #expect(!f.model.peeksNavigation(fromTabWithID: pinned, toURLString: "https://other.com"), "Off by default")

        f.model.userPreferencesStore.peeksLinksToOtherSites = true
        #expect(f.model.peeksNavigation(fromTabWithID: pinned, toURLString: "https://other.com/page"))
        #expect(f.model.peeksNavigation(fromTabWithID: f.id("m"), toURLString: "https://other.com"))
        #expect(!f.model.peeksNavigation(fromTabWithID: pinned, toURLString: "https://www.a.example/inbox"))
        #expect(!f.model.peeksNavigation(fromTabWithID: f.id("x"), toURLString: "https://other.com"))
        #expect(!f.model.peeksNavigation(fromTabWithID: pinned, toURLString: "mailto:me@other.com"))
        #expect(f.driver.shouldPeekNavigation?(pinned, "https://other.com") == true)

        f.model.selectTab(id: pinned)
        let loaded = f.id("a")
        f.driver.emitUpdate(id: loaded, urlString: "https://other.com/page")
        #expect(
            !f.model.peeksNavigation(fromTabWithID: loaded, toURLString: "https://a.example/home"),
            "Back home stays",
        )
        #expect(!f.model.peeksNavigation(fromTabWithID: loaded, toURLString: "https://other.com/next"))
        #expect(f.model.peeksNavigation(fromTabWithID: loaded, toURLString: "https://third.com"))
    }
}

// MARK: - BrowserMeetLinkTests

@MainActor struct BrowserMeetLinkTests {
    @Test func aMeetLinkOpensInTheCurrentSpaceAndFindsItsMeeting() throws {
        let f = SidebarDragFixture(temporary: ["x"])
        let link = try #require(URL(string: "https://meet.google.com/abc-defg-hij?authuser=0"))
        #expect(try !f.model.openMeetLinkInCurrentSpace(#require(URL(string: "https://example.com/"))))

        let created = f.driver.createdTabRequests.count
        #expect(f.model.openMeetLinkInCurrentSpace(link))
        #expect(f.driver.createdTabRequests.count == created + 1, "No Meet tab yet: a new tab of the Space")
        let meeting = try #require(f.model.selectedTabID)
        #expect(f.model.tabs.first { $0.id == meeting }?.spaceID == "s")

        f.model.selectTab(id: f.id("x"))
        #expect(try f.model.openMeetLinkInCurrentSpace(#require(URL(string: "https://meet.google.com/abc-defg-hij"))))
        #expect(f.driver.createdTabRequests.count == created + 1, "The same meeting's tab is selected as it is")
        #expect(f.model.selectedTabID == meeting)

        f.model.handleCaptureChange(tabID: meeting, capturing: true)
        #expect(try f.model.openMeetLinkInCurrentSpace(#require(URL(string: "https://meet.google.com/xyz-abcd-efg"))))
        #expect(f.driver.createdTabRequests.count == created + 2, "A tab in a call keeps its meeting")

        f.model.handleCaptureChange(tabID: meeting, capturing: false)
        let other = try #require(f.model.selectedTabID)
        f.model.handleCaptureChange(tabID: other, capturing: true)
        let navigations = f.driver.targetedNavigationRequests.count + f.driver.activeTabNavigationURLStrings.count
        #expect(try f.model.openMeetLinkInCurrentSpace(#require(URL(string: "https://meet.google.com/new"))))
        #expect(f.driver.createdTabRequests.count == created + 2, "A Meet tab in no call takes the link")
        #expect(f.model.selectedTabID == meeting)
        #expect(f.driver.targetedNavigationRequests.count + f.driver.activeTabNavigationURLStrings.count > navigations)
    }
}

// MARK: - BrowserShareTabInsteadTests

@MainActor struct BrowserShareTabInsteadTests {
    @Test func whileATabIsSharedTheOtherWebPagesOfferToBeSharedInstead() {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        #expect(f.model.shareTabInsteadTabIDs.isEmpty, "Nothing is shared: no row offers it")
        f.model.shareTabInstead(tabID: f.id("z"))
        #expect(f.driver.tabShareRequests.isEmpty)

        f.model.handleTabShareChange(capturerTabID: f.id("x"), sharedTabID: f.id("y"))
        #expect(
            f.model.shareTabInsteadTabIDs == [f.id("a"), f.id("b"), f.id("z")],
            "Every web page but the call and the shared tab",
        )
        #expect(f.model.sidebarSnapshot.shareTabInsteadTabIDs == [f.id("a"), f.id("b"), f.id("z")])

        f.model.shareTabInstead(tabID: f.id("z"))
        #expect(f.driver.tabShareRequests.map(\.tabID) == [f.id("z")])
        #expect(f.driver.tabShareRequests.map(\.capturerTabID) == [f.id("x")])
        f.model.shareTabInstead(tabID: f.id("y"))
        #expect(f.driver.tabShareRequests.count == 1, "The shared tab offers nothing")

        f.model.handleTabShareChange(capturerTabID: f.id("x"), sharedTabID: f.id("z"))
        #expect(f.model.shareTabInsteadTabIDs == [f.id("a"), f.id("b"), f.id("y")])
        f.model.handleTabShareChange(capturerTabID: f.id("x"), sharedTabID: nil)
        #expect(f.model.shareTabInsteadTabIDs.isEmpty, "The share ended")
    }

    @Test func aShareWithoutAMicrophoneBlocksIdleUpdatesAndMeetReuse() throws {
        let f = SidebarDragFixture(temporary: ["x", "y"])
        let meeting = try #require(URL(string: "https://meet.google.com/abc-defg-hij"))
        #expect(f.model.openMeetLinkInCurrentSpace(meeting))
        let call = try #require(f.model.selectedTabID)
        f.driver.onTabShareChanged?(call, f.id("y"))
        #expect(f.model.hasActiveMedia)
        let other = try #require(URL(string: "https://meet.google.com/xyz-abcd-efg"))
        #expect(f.model.openMeetLinkInCurrentSpace(other))
        #expect(f.model.selectedTabID != call)
        f.driver.onRenderProcessTerminated?(call, 1)
        #expect(!f.model.hasActiveMedia)
        #expect(f.model.shareTabInsteadTabIDs.isEmpty)
    }

    @Test func tabSleepKeepsTheCallAndItsCurrentSourceAwake() {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        let call = f.id("x")
        let first = f.id("y")
        let next = f.id("z")
        f.driver.onTabShareChanged?(call, first)
        #expect(f.model.mediaKeepsTabAwake(call))
        #expect(f.model.mediaKeepsTabAwake(first))
        #expect(!f.model.mediaKeepsTabAwake(next))
        f.driver.onTabShareChanged?(call, next)
        #expect(!f.model.mediaKeepsTabAwake(first))
        #expect(f.model.mediaKeepsTabAwake(next))
        f.driver.onTabShareChanged?(call, nil)
        #expect(!f.model.mediaKeepsTabAwake(call))
        #expect(!f.model.mediaKeepsTabAwake(next))
    }

    @Test func onlyOneCallAndCompatiblePagesCanSwitch() {
        let f = SidebarDragFixture(temporary: ["x", "y", "z", "w"])
        let first = f.id("x")
        let second = f.id("z")
        f.driver.unshareableTabIDs.insert(f.id("w"))
        f.driver.onTabShareChanged?(first, f.id("y"))
        #expect(!f.model.shareTabInsteadTabIDs.contains(f.id("w")))
        f.driver.onTabShareChanged?(second, f.id("w"))
        #expect(f.model.shareTabInsteadTabIDs.isEmpty)
        f.model.shareTabInstead(tabID: f.id("a"))
        #expect(f.driver.tabShareRequests.isEmpty)
        f.driver.onTabShareChanged?(second, nil)
        #expect(f.model.shareTabInsteadTabIDs.contains(second))
        f.driver.emitClose(id: first)
        #expect(!f.model.hasActiveMedia)
        #expect(f.model.shareTabInsteadTabIDs.isEmpty)
    }

    @Test func mediaBlocksIdleInstallUntilPausedOrClosed() {
        let f = SidebarDragFixture()
        let tab = f.id("x")
        var state = BrowserTabMediaState(
            isPlaying: true, audible: false, video: true, hasPreviousTrack: false, hasNextTrack: false, title: "",
        )
        f.driver.onMediaStateChanged?(tab, state)
        #expect(f.model.hasActiveMedia)
        state.isPlaying = false
        f.driver.onMediaStateChanged?(tab, state)
        #expect(!f.model.hasActiveMedia)
        state.inPictureInPicture = true
        f.driver.onMediaStateChanged?(tab, state)
        #expect(f.model.hasActiveMedia)
        f.driver.onMediaStateChanged?(tab, nil)
        f.driver.onCaptureChanged?(tab, true)
        #expect(f.model.hasActiveMedia)
        f.driver.emitClose(id: tab)
        #expect(!f.model.hasActiveMedia)
    }
}
