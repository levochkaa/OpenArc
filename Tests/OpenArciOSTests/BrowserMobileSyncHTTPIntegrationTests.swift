// BrowserMobileSyncHTTPIntegrationTests.swift

import Foundation
import GRDB
import Testing
import UIKit
import WebKit

// MARK: - BrowserMobileSyncHTTPIntegrationTests

@Suite(
    .serialized,
    .enabled(if: MobileHTTPFixture.isConfigured, "Run ./script/test_mobile_sync.sh for localhost integration"),
)
@MainActor struct BrowserMobileSyncHTTPIntegrationTests {
    @Test func mobileV4SpaceTreeRoundTripsWhileTheWindowsPageStaysLoaded() async throws {
        let fixture = try await MobileHTTPFixture.load()
        let account = try fixture.account("mobile-v4-roundtrip")
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        var activityDate = Date(timeIntervalSince1970: 1_800_000_000)
        let first = try MobileHTTPProfile(
            fixture: fixture,
            device: account.devices[0],
            directory: directory,
            initial: mobileHTTPSeed(includeUnsupportedURL: true),
            dateProvider: { activityDate },
        )
        let second = try MobileHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        defer { first.cleanup()
            second.cleanup()
        }
        try await first.start()
        // Space tabs have no page on a phone; the window shows its own tab.
        #expect(!first.workspace.tabs.contains { $0.id == "unsupported" || $0.id == "browsing" })
        #expect(first.document.snapshot.tabs.first { $0.id == "unsupported" }?.urlString == "openarc://settings")
        let page = BrowserMobilePhoneViewController(workspace: first.workspace, contentView: first.engine.hostView)
        page.loadViewIfNeeded()
        let url = fixture.baseURL.appendingPathComponent("mobile-test-page")
        first.workspace.submit(url.absoluteString)
        try #require(await mobileHTTPEventually {
            first.workspace.selectedTab?.title == "Mobile sync fixture"
                && first.workspace.selectedTab?.state.isLoading == false
        })
        let windowTabID = try #require(first.workspace.selectedTabID)
        let runtimeID = try #require(first.workspace.selectedTab?.runtimeID)
        let live = try #require(first.engine.webView(for: runtimeID))
        let secondURL = fixture.baseURL.appendingPathComponent("mobile-test-second")
        _ = try await live.evaluateJavaScript("document.getElementById('next').click()")
        try #require(await mobileHTTPEventually {
            first.workspace.selectedTab?.title == "Mobile sync second"
                && first.workspace.selectedTab?.state.isLoading == false
        })
        first.workspace.goBack()
        try #require(await mobileHTTPEventually {
            first.workspace.selectedTab?.title == "Mobile sync fixture"
                && first.workspace.selectedTab?.state.isLoading == false
        })
        first.workspace.goForward()
        try #require(await mobileHTTPEventually {
            first.workspace.selectedTab?.title == "Mobile sync second"
                && first.workspace.selectedTab?.state.isLoading == false
        })
        let history = live.backForwardList.backList.map(\.url)
        try #require(history.contains(url))
        try #require(first.document.renameTab(id: "browsing", title: "Shared named tab"))
        try #require(first.document.setTabPinned(id: "browsing", isPinned: true))
        let folder = try #require(first.document.createFolder(spaceID: "source", title: "Mobile folder"))
        let nested = try #require(first.document.createFolder(
            spaceID: "source",
            parentFolderID: folder,
            title: "Nested",
        ))
        let dragSource = try #require(BrowserMobileSidebarDrop.source(
            item: .init(entityType: .tab, entityID: "browsing"), in: first.document.snapshot,
        ))
        let dropTarget = try #require(BrowserMobileSidebarDrop.target(
            relativeTo: .init(entityType: .folder, entityID: nested), position: .inside,
            in: first.document.snapshot,
        ))
        let drop = try #require(BrowserMobileSidebarDrop.plan(
            source: dragSource, target: dropTarget, in: first.document.snapshot,
        ))
        try #require(first.document.move(
            items: drop.items, destination: drop.destination, before: drop.before, after: drop.after,
        ))
        try #require(first.document.createFolder(spaceID: "source", title: "Empty") != nil)
        try #require(try first.store.pendingSyncQueue(for: first.owner).allSatisfy { $0.protocolVersion == 4 })
        try await first.drain()
        #expect(first.workspace.selectedTab?.runtimeID == runtimeID && first.engine.webView(for: runtimeID) === live)

        let otherSceneEngine = BrowserWebKitEngine(dataStore: .nonPersistent())
        let scenePreferencesName = "MobileHTTPSiblingScene." + UUID().uuidString
        let scenePreferences = try #require(UserDefaults(suiteName: scenePreferencesName))
        let sharedDocument = first.document
        let otherScene = BrowserMobileWorkspace(
            engine: otherSceneEngine, sceneID: "second-window", profileLoader: { sharedDocument },
            preferences: scenePreferences,
        )
        defer {
            otherScene.setSyncActive(false)
            otherSceneEngine.shutdown()
            scenePreferences.removePersistentDomain(forName: scenePreferencesName)
        }
        await otherScene.restore()
        otherScene.setSyncActive(true)
        try #require(otherScene.profileDocument === first.document)
        otherScene.selectTab(id: windowTabID)
        try #require(await mobileHTTPEventually {
            otherScene.selectedTab?.title == "Mobile sync second" && otherScene.selectedTab?.state.isLoading == false
        })
        let otherRuntime = try #require(otherScene.selectedTab?.runtimeID)
        let otherLive = try #require(otherSceneEngine.webView(for: otherRuntime))
        #expect(otherRuntime != runtimeID && otherLive !== live)
        try await second.start()
        #expect(second.document.snapshot.tabs == first.document.snapshot.tabs)
        #expect(second.document.snapshot.pinnedTabFolders == first.document.snapshot.pinnedTabFolders)

        try #require(second.document.move(
            items: [.init(entityType: .folder, entityID: folder)],
            destination: .tabs(spaceID: "target", placement: .spacePinned, pinnedFolderID: nil),
        ))
        try #require(second.document.renameFolder(id: nested, title: "Renamed on second device"))
        try await second.drain()
        try await first.pull()
        #expect(first.workspace.selectedTabID == windowTabID && first.workspace.selectedTab?.runtimeID == runtimeID)
        #expect(first.engine.webView(for: runtimeID) === live)
        #expect(live.url == secondURL && live.backForwardList.backList.map(\.url) == history)
        #expect(otherSceneEngine.webView(for: otherRuntime) === otherLive)
        #expect(first.workspace.spaceTabs.first { $0.id == "browsing" }?.spaceID == "target")
        #expect(first.workspace.spaceTabs.first { $0.id == "browsing" }?.userTitleOverride == "Shared named tab")
        #expect(first.document.snapshot.tabs == second.document.snapshot.tabs)
        #expect(first.document.snapshot.pinnedTabFolders == second.document.snapshot.pinnedTabFolders)
        let server = try await fixture.inspect(account)
        #expect(server.tabs.first { $0.id == "browsing" }?.pinnedFolderID == nested)
        #expect(server.folders.first { $0.id == folder }?.spaceID == "target")
        #expect(server.folders.first { $0.id == nested }?.title == "Renamed on second device")

        // Space tab activity crosses the real v4 transport and leaves the
        // window's page alone. This is local monotonic capture, not a claim
        // about global ordering of offline timestamps.
        let activitySentinel = UUID().uuidString
        _ = try await live.evaluateJavaScript("window.__activitySentinel = '\(activitySentinel)'")
        let activityTimestamp: TimeInterval = 1_900_000_000
        activityDate = Date(timeIntervalSince1970: activityTimestamp + 0.875)
        try #require(first.document.recordActivity(tabIDs: ["browsing"]))
        let activityQueue = try first.store.pendingSyncQueue(for: first.owner)
        try #require(activityQueue.count == 1)
        guard case .folders(let activityMutation) = activityQueue[0] else {
            Issue.record("Activity must use one production v4 mutation")
            return
        }
        #expect(activityMutation.operations == [.patchTab(
            id: "browsing", fields: .init(lastActivityAt: .set(
                ISO8601DateFormatter().string(from: Date(timeIntervalSince1970: activityTimestamp)),
            )),
        )])
        try await first.drain()
        try await second.pull()
        #expect(second.document
            .snapshot
            .tabs
            .first { $0.id == "browsing" }?
            .lastActivityTimestamp == activityTimestamp)
        #expect(first.engine.webView(for: runtimeID) === live)
        #expect(live.url == secondURL && live.backForwardList.backList.map(\.url) == history)
        #expect(try await live.evaluateJavaScript("window.__activitySentinel") as? String == activitySentinel)
        let activityServer = try await fixture.inspect(account)
        #expect(activityServer.attempts.contains {
            $0.mutationID == activityMutation.id && $0.protocolVersion == 4 && $0.status == 201
        })
        let activityReopen = try BrowserSQLiteSessionStore(databaseURL: second.databaseURL)
        #expect(try activityReopen.loadSnapshotStrict()?
            .tabs
            .first { $0.id == "browsing" }?
            .lastActivityTimestamp == activityTimestamp)
        #expect(try second.store.pendingSyncQueue(for: second.owner).isEmpty)

        try #require(second.document.delete(entity: .init(entityType: .folder, entityID: folder)))
        try await second.drain()
        try await first.pull()
        #expect(first.engine.webView(for: runtimeID) === live, "Deleting Space tabs leaves the window's page open")
        #expect(otherSceneEngine.webView(for: otherRuntime) === otherLive)
        #expect(Set(first.document.snapshot.tabs.compactMap(\.id)) == ["retained", "unsupported"])
        #expect(first.document.snapshot.pinnedTabFolders?.contains { $0.id == folder || $0.id == nested } == false)
        #expect(first.document.snapshot.tabs.first { $0.id == "unsupported" }?.urlString == "openarc://settings")
        let afterDeletion = try await fixture.inspect(account)
        #expect(afterDeletion.tabs.first { $0.id == "browsing" }?.tombstoned == true)
        #expect(afterDeletion.tabs.first { $0.id == "unsupported" }?.deleted == false)
        let afterDeletionQueue = try first.outboxBytes()
        #expect(!first.document.recordActivity(tabIDs: ["browsing"]))
        #expect(try first.outboxBytes() == afterDeletionQueue)
        // Archive remains profile-local. Archiving a Space tab deletes it over
        // the v4 wire; restoring it on a phone opens a mobile tab, so nothing
        // resurrects the permanent tombstone.
        try #require(first.document.updateURL(tabID: "retained", urlString: secondURL.absoluteString))
        try #require(first.document.renameTab(id: "retained", title: "Archived over HTTP"))
        try await first.drain()
        try await second.pull()
        try #require(first.document.archiveTab(id: "retained"))
        let archived = try #require(try first.store.loadArchivePage().entries.first)
        #expect(archived.tab.id == "retained" && archived.tab.urlString == secondURL.absoluteString)
        try await first.drain()
        try await second.pull()
        let afterArchive = try await fixture.inspect(account)
        #expect(afterArchive.tabs.first { $0.id == "retained" }?.tombstoned == true)
        #expect(!second.document.snapshot.tabs.contains { $0.id == "retained" })
        #expect(try second.store.loadArchivePage().entries.isEmpty)
        let restoredID = try #require(first.workspace.restoreArchivedTab(id: archived.id))
        #expect(restoredID != "retained" && first.document.mobileTab(id: restoredID) != nil)
        try #require(await mobileHTTPEventually {
            first.workspace.selectedTabID == restoredID && first.workspace.selectedTab?.title == "Mobile sync second" &&
                first.workspace.selectedTab?.state.isLoading == false
        })
        try await first.drain()
        try await second.pull()
        #expect(!second.document.snapshot.tabs.contains { $0.id == restoredID || $0.id == "retained" })
        let afterRestore = try await fixture.inspect(account)
        #expect(afterRestore.tabs.first { $0.id == "retained" }?.tombstoned == true)
        #expect(try first.store.loadArchivePage().entries.isEmpty && second.store.loadArchivePage().entries.isEmpty)
        #expect(first.workspace.restoreArchivedTab(id: archived.id) == nil)
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        let saved = first.document.snapshot
        let savedMobileTabs = first.document.mobileTabs
        try #require(await otherScene.shutdown())
        try await first.stop()
        let reopened = try MobileHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        defer { reopened.cleanup() }
        #expect(reopened.document.snapshot == saved && reopened.document.mobileTabs == savedMobileTabs)
        try await reopened.start()
        #expect(reopened.workspace.tabs.map(\.id) == savedMobileTabs.map(\.id))
        #expect(reopened.document.snapshot.pinnedTabFolders == saved.pinnedTabFolders)
        #expect(try reopened.store.loadArchivePage().entries.isEmpty)
        try await reopened.stop()
        try await second.stop()
        try await fixture.complete(account)
    }

    @Test func mobileV7PublishesBothPhonesButEachKeepsItsOwnTabs() async throws {
        let fixture = try await MobileHTTPFixture.load()
        let account = try fixture.account("mobile-v7-tabs")
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try MobileHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        let second = try MobileHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        defer { first.cleanup()
            second.cleanup()
        }
        let page = fixture.baseURL.appendingPathComponent("mobile-test-page").absoluteString
        let other = fixture.baseURL.appendingPathComponent("mobile-test-second").absoluteString
        // A tab opened before sign-in joins the account's list when mobile tab sync starts.
        let early = try #require(first.document.createMobileTab(urlString: page, title: "Mobile sync fixture"))
        try await first.start(expectedPullProtocolVersion: 7)
        try await second.start(expectedPullProtocolVersion: 7)
        #expect(second.document.mobileTab(id: early) == nil)
        #expect(!second.workspace.tabs.contains { $0.id == early })
        let firstID = try #require(first.document.localSyncMobileTabs().first?.id)
        #expect(try second.store.loadSyncMobileTabState()?.live[firstID]?.urlString == page)

        let later = try #require(second.document.createMobileTab(urlString: other))
        second.document.flushMobileTabSync()
        try await second.pull()
        try await first.pull()
        #expect(first.document.mobileTab(id: later) == nil)
        #expect(!first.workspace.tabs.contains { $0.id == later })
        let secondID = try #require(second.document.localSyncMobileTabs().first?.id)
        let both = try #require(try first.store.loadSyncMobileTabState())
        #expect(both.live[firstID] != nil && both.live[secondID]?.urlString == other)
        #expect(coreMobileTabGroups(tabs: coreMobileTabFeed(state: both.core)).count == 2)

        // Closing removes just this phone's publication.
        #expect(first.workspace.closeTab(id: early) != nil)
        try await first.pull()
        try await second.pull()
        #expect(second.document.mobileTab(id: early) == nil)
        #expect(!second.workspace.tabs.contains { $0.id == early })
        let remaining = try #require(try second.store.loadSyncMobileTabState())
        #expect(remaining.deleted.contains(firstID) && remaining.live[secondID] != nil)
        #expect(second.document.mobileTab(id: later)?.record.urlString == other)
        #expect(try first.store.loadArchivePage().entries.map(\.tab.urlString) == [page])
        #expect(try second.store.loadArchivePage().entries.isEmpty)
        #expect(first.document.snapshot.tabs.isEmpty && second.document.snapshot.tabs.isEmpty, "No Space was touched")

        // A reopened phone keeps its own list.
        let saved = second.document.mobileTabs
        try await second.stop()
        let reopened = try MobileHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        defer { reopened.cleanup() }
        #expect(reopened.document.mobileTabs == saved)
        try await reopened.start(expectedPullProtocolVersion: 7)
        #expect(reopened.document.mobileTab(id: later) != nil && reopened.document.mobileTab(id: early) == nil)
        try await reopened.stop()
        try await first.stop()
        try await fixture.complete(account)
    }

    @Test func mobileV4GroupMovePreservesRemoteRenameAndLostACKReplayCannotUndoNewerChanges() async throws {
        let fixture = try await MobileHTTPFixture.load()
        let account = try fixture.account("mobile-v4-group-replay")
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try MobileHTTPProfile(
            fixture: fixture, device: account.devices[0], directory: directory, initial: mobileHTTPGroupSeed(),
        )
        let second = try MobileHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        defer { first.cleanup()
            second.cleanup()
        }
        try await first.start()
        try await second.start()
        first.workspace.setSyncActive(false)

        let roots: [BrowserSyncEntityReference] = [
            .init(entityType: .folder, entityID: "group"),
            .init(entityType: .tab, entityID: "browsing"),
        ]
        let source = try #require(BrowserMobileSidebarDrop.source(items: roots, in: first.document.snapshot))
        let target = try #require(BrowserMobileSidebarDrop.target(
            relativeTo: .init(entityType: .folder, entityID: "destination"), position: .inside,
            in: first.document.snapshot,
        ))
        let plan = try #require(BrowserMobileSidebarDrop.plan(
            source: source,
            target: target,
            in: first.document.snapshot,
        ))
        #expect(plan.items == roots)
        try #require(first.document.move(
            items: plan.items, destination: plan.destination, before: plan.before, after: plan.after,
        ))
        let pending = try first.store.pendingSyncQueue(for: first.owner)
        try #require(pending.count == 1)
        guard case .folders(let mutation) = pending[0] else {
            Issue.record("Group move must use the production v4 outbox")
            return
        }
        #expect(mutation.operations == [.move(
            items: roots, destination: .tabs(spaceID: "source", placement: .spacePinned, pinnedFolderID: "destination"),
            before: nil, after: nil,
        )])
        let bytes = try first.outboxBytes()
        try #require(second.document.renameTab(id: "browsing", title: "Concurrent remote title"))
        try #require(second.document.renameFolder(id: "group", title: "Concurrent folder title"))
        try await second.drain()
        try await fixture.command("drop", deviceID: account.devices[0].deviceID)
        first.workspace.setSyncActive(true)
        await first.service.waitForPendingOperations()
        #expect(first.runtime.lastSyncError != nil)
        #expect(try first.store.pendingSyncQueue(for: first.owner) == pending)
        #expect(try first.outboxBytes() == bytes)
        let committed = try await fixture.inspect(account)
        let original = try #require(committed.attempts.last { $0.mutationID == mutation.id })
        try #require(original.status == 201 && original.protocolVersion == 4)
        try await first.stop()

        try await second.pull()
        #expect(second.document
            .snapshot
            .tabs
            .first { $0.id == "browsing" }?
            .userTitleOverride == "Concurrent remote title")
        #expect(second.document.snapshot.tabs.first { $0.id == "browsing" }?.pinnedFolderID == "destination")
        #expect(second.document.snapshot.tabs.first { $0.id == "child" }?.pinnedFolderID == "group")
        #expect(second.document.snapshot.pinnedTabFolders?.first { $0.id == "group" }?.parentFolderID == "destination")
        #expect(second.document
            .snapshot
            .pinnedTabFolders?
            .first { $0.id == "group" }?
            .title == "Concurrent folder title")
        let siblings = BrowserSyncFolderProjection.canonicalChanges(second.document.snapshot)
            .filter {
                $0.folderData?.parentFolderID == "destination" || $0.tabData?.pinnedFolderID == "destination"
            }
            .sorted { ($0.folderData?.rank ?? $0.tabData?.rank ?? 0) < ($1.folderData?.rank ?? $1.tabData?.rank ?? 0) }
        #expect(siblings.map { BrowserSyncEntityReference(entityType: $0.entityType, entityID: $0.entityID) } == roots)

        try #require(second.document.move(
            items: [.init(entityType: .tab, entityID: "browsing")],
            destination: .tabs(spaceID: "target", placement: .spacePinned, pinnedFolderID: nil),
        ))
        try #require(second.document.delete(entity: .init(entityType: .folder, entityID: "group")))
        try await second.drain()
        let beforeReplay = try await fixture.inspect(account)
        try await fixture.command("release", deviceID: account.devices[0].deviceID)
        let reopened = try MobileHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        defer { reopened.cleanup() }
        #expect(try reopened.store.pendingSyncQueue(for: reopened.owner) == pending)
        #expect(try reopened.outboxBytes() == bytes)
        try await reopened.start()
        try await second.pull()
        let afterReplay = try await fixture.inspect(account)
        let attempts = afterReplay.attempts.filter { $0.mutationID == mutation.id }
        #expect(attempts.count > beforeReplay.attempts.count(where: { $0.mutationID == mutation.id }))
        #expect(Set(attempts.map(\.digest)) == [original.digest])
        #expect(attempts.allSatisfy { $0.protocolVersion == 4 && $0.status == 201 })
        #expect(afterReplay.eventCount == beforeReplay.eventCount && afterReplay.receiptCount == beforeReplay
            .receiptCount)
        #expect(reopened.document.snapshot.tabs == second.document.snapshot.tabs)
        #expect(reopened.document.snapshot.pinnedTabFolders == second.document.snapshot.pinnedTabFolders)
        #expect(reopened.document.snapshot.tabs.first { $0.id == "browsing" }?.spaceID == "target")
        #expect(reopened.document
            .snapshot
            .tabs
            .first { $0.id == "browsing" }?
            .userTitleOverride == "Concurrent remote title")
        #expect(!reopened.document.snapshot.tabs.contains { $0.id == "child" })
        #expect(reopened.document.snapshot.pinnedTabFolders?.contains { $0.id == "group" } == false)
        #expect(afterReplay.tabs.first { $0.id == "child" }?.tombstoned == true)
        try await reopened.stop()
        try await second.stop()
        try await fixture.complete(account)
    }

    @Test func mobileV4CrossSpaceGroupUsesCurrentSubtreeAndSurvivesSourceSpaceDeletion() async throws {
        let fixture = try await MobileHTTPFixture.load()
        let account = try fixture.account("mobile-v4-cross-space")
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try MobileHTTPProfile(
            fixture: fixture, device: account.devices[0], directory: directory,
            initial: mobileHTTPCrossSpaceSeed(pageURL: fixture.baseURL.appendingPathComponent("mobile-test-page")),
        )
        let second = try MobileHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        defer { first.cleanup()
            second.cleanup()
        }
        try await first.start()
        // A Space tab opens as the phone's own tab; moving Spaces never touches it.
        try #require(first.workspace.openSpaceTab(id: "browsing") != nil)
        try #require(await mobileHTTPEventually {
            first.workspace.selectedTab?.title == "Mobile sync fixture"
                && first.workspace.selectedTab?.state.isLoading == false
        })
        try await first.drain()
        try await second.start()
        try #require(second.workspace.openSpaceTab(id: "browsing") != nil)
        try #require(await mobileHTTPEventually {
            second.workspace.selectedTab?.title == "Mobile sync fixture"
                && second.workspace.selectedTab?.state.isLoading == false
        })
        try await second.drain()
        let firstRuntime = try #require(first.workspace.selectedTab?.runtimeID)
        let secondRuntime = try #require(second.workspace.selectedTab?.runtimeID)
        let firstPage = try #require(first.engine.webView(for: firstRuntime))
        let secondPage = try #require(second.engine.webView(for: secondRuntime))
        let roots: [BrowserSyncEntityReference] = [
            .init(entityType: .folder, entityID: "group"), .init(entityType: .tab, entityID: "browsing"),
        ]
        first.workspace.setSyncActive(false)
        let source = try #require(BrowserMobileSidebarDrop.source(items: roots, in: first.document.snapshot))

        // The source token outlives a real remote membership change. Descendants
        // leaving the folder stay behind; children joining it travel with it.
        try #require(second.document.move(
            items: [.init(entityType: .tab, entityID: "escaped")],
            destination: .tabs(spaceID: "source", placement: .spacePinned, pinnedFolderID: nil),
        ))
        try #require(second.document.move(
            items: [.init(entityType: .tab, entityID: "joining")],
            destination: .tabs(spaceID: "source", placement: .spacePinned, pinnedFolderID: "nested"),
        ))
        try #require(second.document.renameFolder(id: "group", title: "Remote group title"))
        try #require(second.document.renameTab(id: "joining", title: "Joined remotely"))
        try await second.drain()
        first.workspace.setSyncActive(true)
        try await first.pull()
        #expect(first.document.snapshot.tabs.first { $0.id == "escaped" }?.pinnedFolderID == nil)
        #expect(first.document.snapshot.tabs.first { $0.id == "joining" }?.pinnedFolderID == "nested")
        first.workspace.setSyncActive(false)
        let plan = try #require(BrowserMobileSidebarDrop.plan(
            source: source,
            target: BrowserMobileSidebarDrop.rootTarget(spaceID: "target", placement: .spacePinned),
            in: first.document.snapshot,
        ))
        #expect(plan.items == roots && plan.before == nil && plan.after == nil)
        try #require(first.document.move(
            items: plan.items, destination: plan.destination, before: plan.before, after: plan.after,
        ))
        let pending = try first.store.pendingSyncQueue(for: first.owner)
        try #require(pending.count == 1)
        guard case .folders(let mutation) = pending[0] else {
            Issue.record("Cross-Space group must use the production v4 outbox")
            return
        }
        #expect(mutation.operations == [.move(
            items: roots, destination: .tabs(spaceID: "target", placement: .spacePinned, pinnedFolderID: nil),
        )])
        #expect(first.document.snapshot.tabs.first { $0.id == "escaped" }?.spaceID == "source")
        for id in ["browsing", "deep", "joining"] {
            #expect(first.document.snapshot.tabs.first { $0.id == id }?.spaceID == "target")
        }
        #expect(first.workspace.selectedTab?.runtimeID == firstRuntime)
        first.workspace.setSyncActive(true)
        try await first.drain()
        try await second.pull()
        #expect(first.document.snapshot == second.document.snapshot)
        let targetRoots = BrowserSyncFolderProjection.canonicalChanges(first.document.snapshot)
            .filter {
                ($0.folderData?.spaceID == "target" && $0.folderData?.parentFolderID == nil)
                    || ($0.tabData?.spaceID == "target" && $0.tabData?.placement == .spacePinned
                        && $0.tabData?.pinnedFolderID == nil)
            }
            .sorted { ($0.folderData?.rank ?? $0.tabData?.rank ?? 0) < ($1.folderData?.rank ?? $1.tabData?.rank ?? 0) }
        #expect(targetRoots
            .map { BrowserSyncEntityReference(entityType: $0.entityType, entityID: $0.entityID) } == roots)
        let moved = try await fixture.inspect(account)
        #expect(moved.tabs.first { $0.id == "escaped" }?.spaceID == "source")
        #expect(moved.tabs.first { $0.id == "joining" }?.spaceID == "target")
        #expect(moved.tabs.first { $0.id == "joining" }?.pinnedFolderID == "nested")
        #expect(moved.folders.first { $0.id == "group" }?.spaceID == "target")
        #expect(moved.folders.first { $0.id == "nested" }?.parentFolderID == "group")
        #expect(moved.folders.first { $0.id == "group" }?.title == "Remote group title")

        second.workspace.setSyncActive(false)
        try #require(second.document.delete(entity: .init(entityType: .space, entityID: "source")))
        let deletion = try second.store.pendingSyncQueue(for: second.owner)
        try #require(deletion.count == 1)
        guard case .folders(let deletionMutation) = deletion[0] else {
            Issue.record("Source-Space deletion must use the production v4 outbox")
            return
        }
        #expect(deletionMutation.operations == [.deleteSpace(id: "source")])
        second.workspace.setSyncActive(true)
        try await second.drain()
        try await first.pull()
        #expect(first.document.snapshot == second.document.snapshot)
        #expect(first.document.snapshot.spaces?.map(\.id) == ["target"])
        #expect(Set(first.document.snapshot.tabs.compactMap(\.id)) == ["browsing", "deep", "joining"])
        #expect(Set(first.document.snapshot.pinnedTabFolders?.map(\.id) ?? []) == ["group", "nested"])
        #expect(first.document.snapshot.tabs.first { $0.id == "joining" }?.userTitleOverride == "Joined remotely")
        #expect(first.document.snapshot.tabs.first { $0.id == "deep" }?.pinnedFolderID == "nested")
        #expect(first.workspace.selectedTab?.runtimeID == firstRuntime)
        #expect(second.workspace.selectedTab?.runtimeID == secondRuntime)
        #expect(first.engine.webView(for: firstRuntime) === firstPage)
        #expect(second.engine.webView(for: secondRuntime) === secondPage)
        #expect(firstPage.url == secondPage.url && firstPage.url?.lastPathComponent == "mobile-test-page")
        let deleted = try await fixture.inspect(account)
        for id in ["escaped", "source-only"] {
            #expect(deleted.tabs.first { $0.id == id }?.deleted == true)
            #expect(deleted.tabs.first { $0.id == id }?.tombstoned == true)
        }
        for id in ["browsing", "deep", "joining"] {
            #expect(deleted.tabs.first { $0.id == id }?.spaceID == "target")
            #expect(deleted.tabs.first { $0.id == id }?.deleted == false)
            #expect(deleted.tabs.first { $0.id == id }?.tombstoned == false)
        }
        #expect(deleted.folders.filter { !$0.deleted }.allSatisfy { $0.spaceID == "target" })
        let saved = first.document.snapshot
        try await first.stop()
        try await second.stop()
        let reopened = try MobileHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        defer { reopened.cleanup() }
        #expect(reopened.document.snapshot == saved)
        try await reopened.start()
        #expect(reopened.document.snapshot == saved)
        #expect(reopened.workspace.spaceTabs.map(\.id) == saved.tabs.compactMap(\.id))
        let afterReopen = try await fixture.inspect(account)
        #expect(afterReopen.eventCount == deleted.eventCount && afterReopen.receiptCount == deleted.receiptCount)
        try await reopened.stop()
        try await fixture.complete(account)
    }

    @Test func mobileV4LostAcknowledgementReopensImmutableQueueAndDeletionDefeatsStaleEdits() async throws {
        let fixture = try await MobileHTTPFixture.load()
        let account = try fixture.account("mobile-v4-recovery")
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try MobileHTTPProfile(
            fixture: fixture,
            device: account.devices[0],
            directory: directory,
            initial: mobileHTTPSeed(),
        )
        let second = try MobileHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        defer { first.cleanup()
            second.cleanup()
        }
        try await first.start()
        try await second.start()
        try await fixture.command("drop", deviceID: account.devices[0].deviceID)
        try #require(first.document.renameTab(id: "browsing", title: String(repeating: "lost-mobile-ack-", count: 200)))
        let pending = try first.store.pendingSyncQueue(for: first.owner)
        try #require(pending.count == 1 && pending[0].protocolVersion == 4)
        let bytes = try first.outboxBytes()
        await first.service.waitForPendingOperations()
        #expect(first.runtime.lastSyncError != nil)
        #expect(try first.store.pendingSyncQueue(for: first.owner) == pending)
        #expect(try first.outboxBytes() == bytes)
        let committed = try await fixture.inspect(account)
        let original = try #require(committed.attempts.last { $0.mutationID == pending[0].id })
        try #require(original.status == 201 && original.protocolVersion == 4 && original.compressed)
        try await first.stop()

        try await second.pull()
        let folder = try #require(second.document.createFolder(spaceID: "target", title: "Remote destination"))
        try #require(second.document.renameTab(id: "browsing", title: "Newer remote title"))
        try #require(second.document.setPlacement(
            tabID: "browsing",
            placement: .spacePinned,
            spaceID: "target",
            pinnedFolderID: folder,
        ))
        try await second.drain()
        let beforeReplay = try await fixture.inspect(account)
        try await fixture.command("release", deviceID: account.devices[0].deviceID)
        let reopened = try MobileHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        defer { reopened.cleanup() }
        #expect(try reopened.store.pendingSyncQueue(for: reopened.owner) == pending)
        #expect(try reopened.outboxBytes() == bytes)
        try await reopened.start()
        try await second.pull()
        let afterReplay = try await fixture.inspect(account)
        let attempts = afterReplay.attempts.filter { $0.mutationID == original.mutationID }
        #expect(attempts.count > beforeReplay.attempts.count(where: { $0.mutationID == original.mutationID }))
        #expect(Set(attempts.map(\.digest)) == [original.digest])
        #expect(attempts.allSatisfy { $0.protocolVersion == 4 && $0.status == 201 })
        #expect(afterReplay.eventCount == beforeReplay.eventCount && afterReplay.receiptCount == beforeReplay
            .receiptCount)
        #expect(reopened.document
            .snapshot
            .tabs
            .first { $0.id == "browsing" }?
            .userTitleOverride == "Newer remote title")
        #expect(reopened.document.snapshot.tabs == second.document.snapshot.tabs)

        second.workspace.setSyncActive(false)
        try #require(second.document.renameTab(id: "browsing", title: "Stale offline rename"))
        try #require(second.document.setPlacement(tabID: "browsing", placement: .temporary, spaceID: "source"))
        let stale = try second.store.pendingSyncQueue(for: second.owner)
        try #require(stale.count == 2 && stale.allSatisfy { $0.protocolVersion == 4 })
        try #require(reopened.document.removeTab(id: "browsing"))
        try await reopened.drain()
        second.workspace.setSyncActive(true)
        try await second.drain()
        try await reopened.pull()
        let deleted = try await fixture.inspect(account)
        let tab = try #require(deleted.tabs.first { $0.id == "browsing" })
        #expect(tab.deleted && tab.tombstoned)
        #expect(!second.document.snapshot.tabs.contains { $0.id == "browsing" })
        #expect(!reopened.document.snapshot.tabs.contains { $0.id == "browsing" })
        #expect(second.document.snapshot.tabs.map(\.id) == ["retained"])
        #expect(stale.allSatisfy { mutation in
            deleted.attempts.contains { $0.mutationID == mutation.id && $0.status == 201 }
        })
        try await reopened.stop()
        try await second.stop()
        try await fixture.complete(account)
    }
}

// MARK: - MobileHTTPFixture

struct MobileHTTPFixture: Decodable {
    // MARK: Internal

    struct Device: Decodable { let deviceID: String
        let userID: String
        let accessToken: String
    }

    struct Account: Decodable { let scenario: String
        let userID: String
        let devices: [Device]
    }

    struct Inspection: Decodable {
        struct Tab: Decodable {
            let id: String
            let spaceID: String
            let pinnedFolderID: String?
            let deleted: Bool
            let tombstoned: Bool
        }

        struct Folder: Decodable { let id: String
            let spaceID: String
            let parentFolderID: String?
            let title: String
            let deleted: Bool
        }

        struct Attempt: Decodable {
            let mutationID: String
            let digest: String
            let compressed: Bool
            let protocolVersion: Int
            let status: Int
        }

        let eventCount: Int
        let receiptCount: Int
        let tabs: [Tab]
        let folders: [Folder]
        let attempts: [Attempt]
    }

    static var isConfigured: Bool { controlAddress != nil && controlCredential != nil }

    // MARK: Private

    private static var controlAddress: String? {
        ProcessInfo.processInfo.environment["OPENARC_MOBILE_SYNC_CONTROL_URL"]
            ?? ProcessInfo.processInfo.environment["TEST_RUNNER_OPENARC_MOBILE_SYNC_CONTROL_URL"]
    }

    private static var controlCredential: String? {
        ProcessInfo.processInfo.environment["OPENARC_MOBILE_SYNC_CONTROL_TOKEN"]
            ?? ProcessInfo.processInfo.environment["TEST_RUNNER_OPENARC_MOBILE_SYNC_CONTROL_TOKEN"]
    }

    let baseURL: URL
    let controlURL: URL
    let controlToken: String
    let accounts: [Account]

    static func load() async throws -> Self {
        let address = try #require(controlAddress)
        let url = try #require(URL(string: address))
        let token = try #require(controlCredential)
        try #require(url.scheme == "http" && url.host == "127.0.0.1")
        let data = try await send(["action": "fixture"], to: url, token: token)
        let fixture = try JSONDecoder().decode(Self.self, from: data)
        try #require(fixture.baseURL.scheme == "http" && fixture.baseURL.host == "127.0.0.1")
        try #require(fixture.controlURL == url)
        return fixture
    }

    private static func send(_ command: [String: String], to url: URL, token: String) async throws -> Data {
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.httpMethod = "POST"
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONEncoder().encode(command)
        let (data, response) = try await URLSession.shared.data(for: request)
        try #require((response as? HTTPURLResponse)?.statusCode == 200)
        return data
    }

    func account(_ scenario: String) throws -> Account {
        let account = try #require(accounts.first { $0.scenario == scenario })
        try #require(account.devices.count == 2)
        return account
    }

    func inspect(_ account: Account) async throws -> Inspection {
        try await JSONDecoder().decode(Inspection.self, from: Self.send(
            ["action": "inspect", "userID": account.userID], to: controlURL, token: controlToken,
        ))
    }

    func command(_ action: String, deviceID: String) async throws {
        _ = try await Self.send(["action": action, "deviceID": deviceID], to: controlURL, token: controlToken)
    }

    func complete(_ account: Account) async throws {
        _ = try await Self.send(
            ["action": "complete", "scenario": account.scenario],
            to: controlURL,
            token: controlToken,
        )
    }
}

// MARK: - MobileHTTPProfile

@MainActor final class MobileHTTPProfile {
    // MARK: Internal

    let databaseURL: URL
    let store: BrowserSQLiteSessionStore
    let owner: BrowserSyncOwner
    let document: BrowserMobileProfileDocument
    let runtime: BrowserMobileSyncSession
    let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
    let workspace: BrowserMobileWorkspace

    // MARK: Private

    private let session: URLSession
    private let preferences: UserDefaults
    private let preferencesName: String

    var service: BrowserSyncService { runtime.syncService! }

    init(
        fixture: MobileHTTPFixture,
        device: MobileHTTPFixture.Device,
        directory: URL,
        initial: BrowserTabSessionSnapshot? = nil,
        dateProvider: @escaping @MainActor () -> Date = Date.init,
        pollInterval: BrowserDelay? = nil,
        expirySweepInterval: TimeInterval = 60,
        expiryActivityRefreshInterval: TimeInterval = 300,
        automaticArchivalCheckInterval: BrowserDelay? = .seconds(60),
    ) throws {
        self.databaseURL = directory.appendingPathComponent(device.deviceID + ".sqlite")
        let store = try BrowserSQLiteSessionStore(databaseURL: databaseURL)
        self.store = store
        if try store.loadSnapshotStrict() == nil, let initial {
            try store.writeSessionBatch([.init(snapshot: initial, origin: .local(syncMove: nil))])
        }
        let document = try BrowserMobileProfileDocument(
            store: store, initialSnapshot: store.loadSnapshotStrict(), dateProvider: dateProvider,
            automaticArchivalCheckInterval: automaticArchivalCheckInterval,
            mobileTabDevice: .init(id: device.deviceID, model: "iPhone19,4"),
        )
        self.document = document
        self.owner = BrowserSyncOwner(baseURL: fixture.baseURL, userID: device.userID)
        self.preferencesName = "MobileHTTPProfile." + UUID().uuidString
        self.preferences = try #require(UserDefaults(suiteName: preferencesName))
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 10
        configuration.timeoutIntervalForResource = 15
        let session = URLSession(configuration: configuration)
        self.session = session
        let credentials = BrowserAuthSession(
            accessToken: device.accessToken, userID: device.userID, userEmail: nil,
            deviceID: device.deviceID, serverURL: fixture.baseURL,
        )
        self.runtime = BrowserMobileSyncSession(
            store: store, document: document, preferences: preferences,
            authSessionStore: MobileHTTPAuthStore(), identityProvider: MobileHTTPIdentity(),
            environment: ["OPENARC_SYNC_BASE_URL": fixture.baseURL.absoluteString], packagedServerURL: nil,
            clientFactory: { configuration in
                MobileHTTPRemote(
                    client: BrowserRemoteSyncClient(configuration: configuration, session: session),
                    credentials: credentials,
                )
            },
            pushDebounce: .zero, pollInterval: pollInterval, retryDelay: nil,
            expirySweepInterval: expirySweepInterval, expiryActivityRefreshInterval: expiryActivityRefreshInterval,
            dateProvider: dateProvider,
        )
        self.workspace = BrowserMobileWorkspace(
            engine: engine,
            sceneID: "http-scene",
            profileLoader: { document },
            preferences: preferences,
        )
    }

    func start(expectedPullProtocolVersion: Int = 4) async throws {
        await workspace.restore()
        try #require(workspace.isReady)
        workspace.setSyncActive(true)
        await runtime.account.signInWithApple()
        try #require(runtime.account.isAuthenticated)
        if runtime.account.bindingState == .needsConsent {
            runtime.enableSync()
        }
        try await drain()
        try #require(try store.syncPullProtocolVersion(for: owner) == expectedPullProtocolVersion)
    }

    func drain() async throws {
        await service.waitForPendingOperations()
        try #require(try store.pendingSyncQueue(for: owner).isEmpty)
        try #require(runtime.lastSyncError == nil)
    }

    func pull() async throws { runtime.retrySync()
        try await drain()
    }

    func stop() async throws {
        workspace.setSyncActive(false)
        await service.waitForPendingOperations()
        try #require(await workspace.shutdown())
        session.invalidateAndCancel()
    }

    func outboxBytes() throws -> [Data] {
        try DatabaseQueue(path: databaseURL.path).read { db in
            try Data.fetchAll(db, sql: "SELECT payload FROM browser_sync_outbox ORDER BY position")
        }
    }

    func cleanup() {
        workspace.setSyncActive(false)
        engine.shutdown()
        session.invalidateAndCancel()
        preferences.removePersistentDomain(forName: preferencesName)
    }
}

// MARK: - MobileHTTPAuthStore

@MainActor private final class MobileHTTPAuthStore: BrowserSyncAuthSessionStoring {
    // MARK: Private

    private var session: BrowserAuthSession?

    // MARK: Internal

    func loadSession() -> BrowserAuthSession? { session }
    func saveSession(_ session: BrowserAuthSession) { self.session = session }
    func clearSession() { session = nil }
}

// MARK: - MobileHTTPIdentity

@MainActor private final class MobileHTTPIdentity: BrowserAppleIdentityProviding {
    func requestIdentityToken() -> String { "fixture-identity" }
}

// MARK: - MobileHTTPRemote

/// Apple authentication alone uses pre-provisioned localhost fixture credentials.
/// Every push/pull uses the production URLSession/OpenAPI transport and backend.
@MainActor private final class MobileHTTPRemote: BrowserMobileSyncRemoteServing {
    // MARK: Internal

    let client: BrowserRemoteSyncClient
    let credentials: BrowserAuthSession

    var baseURL: URL { client.baseURL }

    init(client: BrowserRemoteSyncClient, credentials: BrowserAuthSession) { self.client = client
        self.credentials = credentials
    }

    func authenticateWithApple(
        identityToken _: String,
        deviceName _: String,
        devicePlatform _: String,
    ) -> BrowserAuthSession { credentials }
    func pull(cursor: Int, authSession: BrowserAuthSession) async throws -> BrowserSyncPullResponse {
        try await client.pull(cursor: cursor, authSession: authSession)
    }

    func pull(
        cursor: Int,
        protocolVersion: Int,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncPullResponse {
        try await client.pull(cursor: cursor, protocolVersion: protocolVersion, authSession: authSession)
    }

    func push(mutation: BrowserSyncMutation, authSession: BrowserAuthSession) async throws -> BrowserSyncPushResponse {
        try await client.push(mutation: mutation, authSession: authSession)
    }

    func push(
        mutation: BrowserSyncSemanticMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncSemanticPushResponse {
        try await client.push(mutation: mutation, authSession: authSession)
    }

    func push(
        mutation: BrowserSyncFolderMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncFolderPushResponse {
        try await client.push(mutation: mutation, authSession: authSession)
    }

    func push(
        mutation: BrowserSyncExpiryMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncExpiryPushResponse {
        try await client.push(mutation: mutation, authSession: authSession)
    }

    func push(
        mutation: BrowserSyncBoostMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncBoostPushResponse {
        try await client.push(mutation: mutation, authSession: authSession)
    }

    func push(
        mutation: BrowserSyncMobileTabMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncMobileTabPushResponse {
        try await client.push(mutation: mutation, authSession: authSession)
    }
}

private func mobileHTTPGroupSeed() -> BrowserTabSessionSnapshot {
    .init(spaces: [
        .init(id: "source", title: "Source", systemImageName: "globe"),
        .init(id: "target", title: "Target", systemImageName: "folder"),
    ], pinnedTabFolders: [
        .init(id: "group", spaceID: "source", title: "Group", pinnedSiblingRank: 0),
        .init(id: "destination", spaceID: "source", title: "Destination", pinnedSiblingRank: 2),
    ], tabs: [
        .init(
            id: "child",
            urlString: "about:blank",
            placement: .spacePinned,
            spaceID: "source",
            pinnedFolderID: "group",
            pinnedSiblingRank: 0,
        ),
        .init(
            id: "browsing",
            urlString: "about:blank",
            placement: .spacePinned,
            spaceID: "source",
            pinnedSiblingRank: 1,
        ),
        .init(
            id: "retained",
            urlString: "about:blank",
            placement: .spacePinned,
            spaceID: "source",
            pinnedSiblingRank: 3,
        ),
    ])
}

private func mobileHTTPCrossSpaceSeed(pageURL: URL) -> BrowserTabSessionSnapshot {
    .init(spaces: [
        .init(id: "source", title: "Source", systemImageName: "globe"),
        .init(id: "target", title: "Target", systemImageName: "folder"),
    ], pinnedTabFolders: [
        .init(id: "group", spaceID: "source", title: "Group", pinnedSiblingRank: 0),
        .init(id: "nested", spaceID: "source", parentFolderID: "group", title: "Nested", pinnedSiblingRank: 1),
    ], tabs: [
        .init(
            id: "escaped", urlString: "about:blank", placement: .spacePinned, spaceID: "source",
            pinnedFolderID: "group", pinnedSiblingRank: 0,
        ),
        .init(
            id: "deep", urlString: "about:blank", placement: .spacePinned, spaceID: "source",
            pinnedFolderID: "nested", pinnedSiblingRank: 0,
        ),
        .init(
            id: "browsing", urlString: pageURL.absoluteString, placement: .spacePinned,
            spaceID: "source", pinnedSiblingRank: 1,
        ),
        .init(
            id: "joining", urlString: "about:blank", placement: .spacePinned,
            spaceID: "source", pinnedSiblingRank: 2,
        ),
        .init(id: "source-only", urlString: "about:blank", spaceID: "source"),
    ])
}

private func mobileHTTPSeed(includeUnsupportedURL: Bool = false) -> BrowserTabSessionSnapshot {
    var tabs: [BrowserTabSessionSnapshotTab] = [
        .init(id: "browsing", urlString: "about:blank", spaceID: "source"),
        .init(id: "retained", urlString: "about:blank", spaceID: "source"),
    ]
    if includeUnsupportedURL {
        tabs.append(.init(id: "unsupported", urlString: "openarc://settings", spaceID: "source"))
    }
    return .init(spaces: [
        .init(id: "source", title: "Source", systemImageName: "globe"),
        .init(id: "target", title: "Target", systemImageName: "folder"),
    ], tabs: tabs)
}

@MainActor func mobileHTTPEventually(timeout: Duration = .seconds(10), _ condition: () -> Bool) async -> Bool {
    let clock = ContinuousClock()
    let deadline = ContinuousClock.now.advanced(by: timeout)
    while clock.now < deadline {
        if condition() {
            return true
        }
        try? await Task.sleep(for: .milliseconds(20))
    }
    return condition()
}
