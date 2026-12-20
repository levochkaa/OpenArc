// BrowserSyncHTTPIntegrationTests.swift

import Foundation
import GRDB
import Testing

// MARK: - BrowserSyncHTTPIntegrationTests

@Suite(
    .serialized,
    .enabled(if: SyncHTTPFixture.environmentPath != nil, "Run ./script/test_swift_sync.sh for localhost integration"),
)
@MainActor struct BrowserSyncHTTPIntegrationTests {
    @Test(arguments: [false, true])
    func semanticRenameAndMoveCommuteAndReplayPreservesLaterState(patchFirst: Bool) async throws {
        let fixture = try SyncHTTPFixture.load()
        let scenario = patchFirst ? "semantic-patch-first" : "semantic-move-first"
        let account = try fixture.account(scenario)
        let configuration = try #require(BrowserSyncConfiguration(baseURL: fixture.baseURL))
        let firstSession = URLSession(configuration: .ephemeral)
        let secondSession = URLSession(configuration: .ephemeral)
        defer {
            firstSession.invalidateAndCancel()
            secondSession.invalidateAndCancel()
        }
        let first = BrowserRemoteSyncClient(configuration: configuration, session: firstSession)
        let second = BrowserRemoteSyncClient(configuration: configuration, session: secondSession)
        func credentials(_ device: SyncHTTPFixture.Device) -> BrowserAuthSession {
            BrowserAuthSession(
                accessToken: device.accessToken, userID: device.userID, userEmail: nil,
                deviceID: device.deviceID, serverURL: fixture.baseURL,
            )
        }
        let firstAuth = credentials(account.devices[0])
        let secondAuth = credentials(account.devices[1])
        let capabilities = try await first.pull(cursor: 0, authSession: firstAuth)
        #expect(capabilities.protocolVersion == 2)
        #expect(capabilities.supportedPushVersions?.contains(3) == true)
        let seed = BrowserSyncSemanticMutation(id: UUID().uuidString, operations: [
            .createSpace(id: "source", data: .init(title: "Source", systemImageName: "globe")),
            .createSpace(id: "target", data: .init(title: "Target", systemImageName: "star")),
            .createTab(
                id: "moving",
                data: .init(spaceID: "source", placement: .temporary, urlString: "https://moving.example"),
            ),
            .createTab(
                id: "source-sentinel",
                data: .init(spaceID: "source", placement: .temporary, urlString: "https://source.example"),
            ),
            .createTab(
                id: "anchor",
                data: .init(spaceID: "target", placement: .temporary, urlString: "https://anchor.example"),
            ),
        ])
        let seeded = try await first.push(mutation: seed, authSession: firstAuth)
        #expect(seeded.protocolVersion == 3 && seeded.mutationID == seed.id)
        // Both devices prepare independent intent from the same starting state.
        // Exercise both delivery orders through the real typed transport.
        let title = String(repeating: "semantic-title-", count: 160)
        let patch = BrowserSyncSemanticMutation(id: UUID().uuidString, operations: [
            .patchTab(id: "moving", fields: .init(userTitleOverride: .set(title))),
        ])
        let move = BrowserSyncSemanticMutation(id: UUID().uuidString, operations: [
            .moveTabs(
                ids: ["moving"],
                destination: .init(spaceID: "target", placement: .temporary),
                beforeID: "anchor",
                afterID: nil,
            ),
        ])
        let moveReceipt: BrowserSyncSemanticPushResponse
        if patchFirst {
            _ = try await first.push(mutation: patch, authSession: firstAuth)
            moveReceipt = try await second.push(mutation: move, authSession: secondAuth)
        } else {
            moveReceipt = try await second.push(mutation: move, authSession: secondAuth)
            _ = try await first.push(mutation: patch, authSession: firstAuth)
        }
        let combined = try await fixture.inspect(account)
        let moving = try #require(combined.tabs.first { $0.id == "moving" })
        #expect(moving.title == title && moving.spaceID == "target" && !moving.deleted)
        #expect(combined.tabs.filter { !$0.deleted && $0.spaceID == "target" }.map(\.id) == ["moving", "anchor"])
        #expect(combined.tabs.filter { !$0.deleted && $0.spaceID == "source" }.map(\.id) == ["source-sentinel"])
        #expect(combined.attempts.contains { $0.mutationID == patch.id && $0.compressed && $0.protocolVersion == 3 })

        let later = BrowserSyncSemanticMutation(id: UUID().uuidString, operations: [
            .patchTab(id: "moving", fields: .init(userTitleOverride: .clear)),
            .moveTabs(
                ids: ["moving"],
                destination: .init(spaceID: "source", placement: .temporary),
                beforeID: "source-sentinel",
                afterID: nil,
            ),
        ])
        _ = try await first.push(mutation: later, authSession: firstAuth)
        let beforeReplay = try await fixture.inspect(account)
        let replay = try await second.push(mutation: move, authSession: secondAuth)
        let afterReplay = try await fixture.inspect(account)
        #expect(replay.mutationID == move.id && replay.events == moveReceipt.events)
        #expect(afterReplay.eventCount == beforeReplay.eventCount)
        #expect(afterReplay.receiptCount == beforeReplay.receiptCount)
        let finalMoving = try #require(afterReplay.tabs.first { $0.id == "moving" })
        #expect(finalMoving.title == nil && finalMoving.spaceID == "source")
        #expect(afterReplay.tabs.filter { !$0.deleted && $0.spaceID == "source" }.map(\.id) == [
            "moving",
            "source-sentinel",
        ])
        let firstPull = try await first.pull(cursor: 0, authSession: firstAuth)
        let secondPull = try await second.pull(cursor: 0, authSession: secondAuth)
        #expect(firstPull.events == secondPull.events && firstPull.cursor == secondPull.cursor)
        try await fixture.complete(account)
    }

    @Test(arguments: [false, true])
    func coordinatorsMergeIndependentSemanticRenameAndCrossSpaceMove(patchFirst: Bool) async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account(patchFirst ? "coordinator-patch-first" : "coordinator-move-first")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        // Discover v3 before local capture; both profiles then prepare intent from
        // the same committed baseline without seeing the other profile's edits.
        await first.activate()
        let initial = syncHTTPSemanticSnapshot()
        await first.saveAndSend(initial)
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        #expect(second.store.loadSnapshot()?.tabs == initial.tabs)
        let title = "independently renamed"
        first.store.saveSnapshot(syncHTTPSemanticSnapshot(title: title))
        second.store.saveSnapshot(syncHTTPSemanticSnapshot(moved: true))
        let firstQueue = try first.store.pendingSyncQueue(for: first.owner)
        let secondQueue = try second.store.pendingSyncQueue(for: second.owner)
        try #require(firstQueue.count == 1 && secondQueue.count == 1)
        let patch = try #require(firstQueue.first)
        let move = try #require(secondQueue.first)
        #expect(patch.protocolVersion == 3 && move.protocolVersion == 3)
        if case .semantic(let mutation) = patch {
            #expect(mutation.operations == [.patchTab(id: "moving", fields: .init(userTitleOverride: .set(title)))])
        } else {
            Issue.record("A negotiated profile must capture a semantic patch")
        }
        if case .semantic(let mutation) = move {
            #expect(mutation.operations.contains { operation in
                if case .moveTabs(let ids, let destination, _, _) = operation {
                    return ids == ["moving"] && destination.spaceID == "target" && destination.placement == .temporary
                }
                return false
            })
            #expect(!mutation.operations.contains { operation in
                if case .patchTab = operation {
                    return true
                }
                return false
            })
        } else {
            Issue.record("A negotiated profile must capture a semantic move")
        }

        if patchFirst {
            try await first.sendSavedChanges()
            try await second.sendSavedChanges()
        } else {
            try await second.sendSavedChanges()
            try await first.sendSavedChanges()
        }
        await first.pull()
        await second.pull()
        let expected = syncHTTPSemanticSnapshot(title: title, moved: true)
        #expect(first.store.loadSnapshot()?.tabs == expected.tabs)
        #expect(second.store.loadSnapshot()?.tabs == expected.tabs)
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        #expect(try second.store.pendingSyncQueue(for: second.owner).isEmpty)
        let state = try await fixture.inspect(account)
        #expect(state.tabs.first { $0.id == "moving" }?.title == title)
        #expect(state.tabs.filter { !$0.deleted && $0.spaceID == "target" }.map(\.id) == ["moving", "anchor"])
        #expect(state.tabs.filter { !$0.deleted && $0.spaceID == "source" }.map(\.id) == ["source-sentinel"])
        let delivered = state.attempts.filter { $0.mutationID == patch.id || $0.mutationID == move.id }
        #expect(delivered.map(\.mutationID) == (patchFirst ? [patch.id, move.id] : [move.id, patch.id]))
        #expect(delivered.allSatisfy { $0.protocolVersion == 3 && $0.status == 201 })
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func semanticCoordinatorReopensLostAcknowledgementWithoutRollingBackLaterRemoteState() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("coordinator-lost-ack")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        var first: SyncHTTPProfile? = try SyncHTTPProfile(
            fixture: fixture, device: account.devices[0], directory: directory,
        )
        let owner = try #require(first?.owner)
        await first?.activate()
        await first?.saveAndSend(syncHTTPSemanticSnapshot())
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        let oldEdit = syncHTTPSemanticSnapshot(title: String(repeating: "semantic-lost-ack-", count: 160))
        first?.store.saveSnapshot(oldEdit)
        let pending = try #require(try first?.store.pendingSyncQueue(for: owner))
        try #require(pending.count == 1 && pending[0].protocolVersion == 3)
        try await fixture.command("drop", deviceID: account.devices[0].deviceID)
        try await first?.sendSavedChanges()
        let afterDrop = try await fixture.inspect(account)
        let committed = try #require(afterDrop.attempts.last { $0.mutationID == pending[0].id })
        #expect(committed.protocolVersion == 3 && committed.status == 201 && committed.compressed)
        #expect(try first?.store.pendingSyncQueue(for: owner) == pending)
        await first?.disconnect()
        first = nil

        await second.pull()
        let newer = syncHTTPSemanticSnapshot(title: "newer title after lost semantic ACK", moved: true)
        await second.saveAndSend(newer)
        let beforeRetry = try await fixture.inspect(account)
        try await fixture.command("release", deviceID: account.devices[0].deviceID)
        first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        #expect(try first?.store.pendingSyncQueue(for: owner) == pending, "Reopen must retain the exact v3 row")
        #expect(first?.store.loadSnapshot()?.tabs == oldEdit.tabs)
        await first?.activate()
        await first?.pull()
        await second.pull()
        let afterRetry = try await fixture.inspect(account)
        let retries = afterRetry.attempts.filter { $0.mutationID == committed.mutationID }
        let earlierAttempts = beforeRetry.attempts.count(where: { $0.mutationID == committed.mutationID })
        #expect(retries.count > earlierAttempts, "Reopened coordinator must send the persisted mutation again")
        #expect(Set(retries.map(\.digest)) == [committed.digest])
        #expect(retries.allSatisfy { $0.protocolVersion == 3 && $0.status == 201 })
        #expect(afterRetry.eventCount == beforeRetry.eventCount)
        #expect(afterRetry.receiptCount == beforeRetry.receiptCount)
        #expect(first?.store.loadSnapshot()?.tabs == newer.tabs)
        #expect(second.store.loadSnapshot()?.tabs == newer.tabs)
        #expect(try first?.store.pendingSyncQueue(for: owner).isEmpty == true)
        #expect(try second.store.pendingSyncQueue(for: second.owner).isEmpty)
        #expect(afterRetry.tabs.first { $0.id == "moving" }?.title == "newer title after lost semantic ACK")
        #expect(afterRetry.tabs.filter { !$0.deleted && $0.spaceID == "target" }.map(\.id) == ["moving", "anchor"])
        await first?.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func semanticCoordinatorDrainsOfflinePatchAndMoveAfterRemoteDeletion() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("coordinator-delete-pending")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        await first.activate()
        await first.saveAndSend(syncHTTPSemanticSnapshot())
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        await second.suspend()
        second.store.saveSnapshot(syncHTTPSemanticSnapshot(title: "offline patch"))
        let optimistic = syncHTTPSemanticSnapshot(title: "offline patch", moved: true)
        second.store.saveSnapshot(optimistic)
        let pending = try second.store.pendingSyncQueue(for: second.owner)
        try #require(pending.count == 2 && pending.allSatisfy { $0.protocolVersion == 3 })
        #expect(second.store.loadSnapshot()?.tabs == optimistic.tabs)
        let expected = syncHTTPSemanticSnapshot(deleted: true)
        await first.saveAndSend(expected)
        let beforeReconnect = try await fixture.inspect(account)
        #expect(beforeReconnect.tabs.first { $0.id == "moving" }?.tombstoned == true)

        await second.activate()
        await first.pull()
        #expect(first.store.loadSnapshot()?.tabs == expected.tabs)
        #expect(second.store.loadSnapshot()?.tabs == expected.tabs)
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        #expect(try second.store.pendingSyncQueue(for: second.owner).isEmpty)
        let finalState = try await fixture.inspect(account)
        let deleted = try #require(finalState.tabs.first { $0.id == "moving" })
        #expect(deleted.deleted && deleted.tombstoned)
        #expect(
            finalState.eventCount == beforeReconnect.eventCount,
            "Stale patch and move must only echo the tombstone",
        )
        for mutation in pending {
            #expect(finalState.attempts.contains {
                $0.mutationID == mutation.id && $0.protocolVersion == 3 && $0.status == 201
            })
        }
        #expect(finalState.tabs.filter { !$0.deleted && $0.spaceID == "source" }.map(\.id) == ["source-sentinel"])
        #expect(finalState.tabs.filter { !$0.deleted && $0.spaceID == "target" }.map(\.id) == ["anchor"])
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func semanticSpaceDeletionPreservesTabMovedAwayBeforeDeleteCommits() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("coordinator-space-delete-move")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        await first.activate()
        let initial = syncHTTPSemanticSnapshot()
        await first.saveAndSend(initial)
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        await first.suspend()
        // The offline UI removes the Space and both children. Only the Space
        // deletion is user intent; its cascade must inspect canonical membership.
        let locallyDeleted = BrowserTabSessionSnapshot(
            spaces: initial.spaces?.filter { $0.id != "source" },
            tabs: initial.tabs.filter { $0.spaceID != "source" },
        )
        first.store.saveSnapshot(locallyDeleted)
        let pending = try first.store.pendingSyncQueue(for: first.owner)
        try #require(pending.count == 1 && pending[0].protocolVersion == 3)
        if case .semantic(let mutation) = pending[0] {
            #expect(mutation.operations == [.deleteSpace(id: "source")])
        } else {
            Issue.record("Space deletion must be captured as semantic intent")
        }
        await second.saveAndSend(syncHTTPSemanticSnapshot(moved: true))
        let beforeReconnect = try await fixture.inspect(account)
        let moved = try #require(beforeReconnect.tabs.first { $0.id == "moving" })
        #expect(moved.spaceID == "target" && !moved.deleted && !moved.tombstoned)
        #expect(!beforeReconnect.attempts.contains { $0.mutationID == pending[0].id })

        await first.activate()
        await second.pull()
        let expected = syncHTTPSemanticSnapshot(moved: true).tabs.filter { $0.spaceID == "target" }
        #expect(first.store.loadSnapshot()?.tabs == expected)
        #expect(second.store.loadSnapshot()?.tabs == expected)
        #expect(first.store.loadSnapshot()?.spaces?.map(\.id) == ["target"])
        #expect(second.store.loadSnapshot()?.spaces?.map(\.id) == ["target"])
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        #expect(try second.store.pendingSyncQueue(for: second.owner).isEmpty)
        let finalState = try await fixture.inspect(account)
        let survivor = try #require(finalState.tabs.first { $0.id == "moving" })
        let deletedChild = try #require(finalState.tabs.first { $0.id == "source-sentinel" })
        #expect(survivor.spaceID == "target" && !survivor.deleted && !survivor.tombstoned)
        #expect(deletedChild.deleted && deletedChild.tombstoned)
        #expect(finalState.tabs.filter { !$0.deleted }.map(\.id) == ["moving", "anchor"])
        #expect(finalState.attempts.contains {
            $0.mutationID == pending[0].id && $0.protocolVersion == 3 && $0.status == 201
        })
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func explicitGroupMoveKeepsFrozenIDsAcrossRemoteDeletesLostACKAndReopen() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("explicit-group-replay")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        var first: SyncHTTPProfile? = try SyncHTTPProfile(
            fixture: fixture, device: account.devices[0], directory: directory,
        )
        let owner = try #require(first?.owner)
        await first?.activate()
        let initial = syncHTTPExplicitSnapshot(source: ["g1", "g2", "g3"], target: ["left", "anchor", "tail"])
        await first?.saveAndSend(initial)
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        await first?.suspend()
        let optimistic = syncHTTPExplicitSnapshot(source: [], target: ["left", "g1", "g2", "g3", "anchor", "tail"])
        first?.store.saveSnapshot(optimistic, syncMove: BrowserSyncMoveIntent(tabIDs: ["g1", "g2", "g3"]))
        let storedQueue = try first?.store.pendingSyncQueue(for: owner)
        let pending = try #require(storedQueue)
        try #require(pending.count == 1)
        let group = try syncHTTPSemanticMutation(pending[0])
        #expect(group.operations == [
            .moveTabs(
                ids: ["g1", "g2", "g3"],
                destination: .init(spaceID: "target", placement: .temporary),
                beforeID: "anchor",
                afterID: "left",
            ),
        ])
        // The canonical member and preferred anchor disappear before replay.
        // The surviving group must use its captured after-anchor and metadata.
        let remoteDeletion = syncHTTPExplicitSnapshot(
            source: ["g1", "g3"], target: ["left", "tail"], titles: ["g3": "remote survivor title"],
        )
        await second.saveAndSend(remoteDeletion)
        try await fixture.command("drop", deviceID: account.devices[0].deviceID)
        await first?.activate()
        let afterDrop = try await fixture.inspect(account)
        let committed = try #require(afterDrop.attempts.last { $0.mutationID == group.id })
        #expect(committed.protocolVersion == 3 && committed.status == 201)
        #expect(afterDrop.tabs.filter { !$0.deleted && $0.spaceID == "target" }.map(\.id) == [
            "left",
            "g1",
            "g3",
            "tail",
        ])
        #expect(afterDrop.tabs.first { $0.id == "g2" }?.tombstoned == true)
        #expect(afterDrop.tabs.first { $0.id == "anchor" }?.tombstoned == true)
        #expect(try first?.store.pendingSyncQueue(for: owner) == pending)
        await first?.disconnect()
        first = nil

        await second.pull()
        // Make an older receipt observably stale: a surviving member moves again.
        let latest = syncHTTPExplicitSnapshot(
            source: ["g3"], target: ["left", "g1", "tail"], titles: ["g3": "newer after committed group"],
        )
        second.store.saveSnapshot(latest, syncMove: BrowserSyncMoveIntent(tabIDs: ["g3"]))
        try await second.sendSavedChanges()
        let beforeRetry = try await fixture.inspect(account)
        try await fixture.command("release", deviceID: account.devices[0].deviceID)
        first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        #expect(
            try first?.store.pendingSyncQueue(for: owner) == pending,
            "Deleted IDs remain frozen in the durable row",
        )
        await first?.activate()
        await first?.pull()
        await second.pull()
        let afterRetry = try await fixture.inspect(account)
        let retries = afterRetry.attempts.filter { $0.mutationID == group.id }
        #expect(retries.count > beforeRetry.attempts.count(where: { $0.mutationID == group.id }))
        #expect(Set(retries.map(\.digest)) == [committed.digest])
        #expect(retries.allSatisfy { $0.protocolVersion == 3 && $0.status == 201 })
        #expect(afterRetry.eventCount == beforeRetry.eventCount && afterRetry.receiptCount == beforeRetry.receiptCount)
        #expect(first?.store.loadSnapshot()?.tabs == latest.tabs)
        #expect(second.store.loadSnapshot()?.tabs == latest.tabs)
        #expect(try first?.store.pendingSyncQueue(for: owner).isEmpty == true)
        #expect(try second.store.pendingSyncQueue(for: second.owner).isEmpty)
        #expect(afterRetry.tabs.first { $0.id == "g2" }?.tombstoned == true)
        #expect(afterRetry.tabs.first { $0.id == "anchor" }?.tombstoned == true)
        #expect(afterRetry.tabs.first { $0.id == "g3" }?.spaceID == "source")
        #expect(afterRetry.tabs.first { $0.id == "g3" }?.title == "newer after committed group")
        await first?.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func offlineDeletionSurvivesSQLiteReopenAndRemoteEdits() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("offline-delete")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        let initial = syncHTTPSnapshot()
        first.store.saveSnapshot(initial)
        await first.activate()
        var second: SyncHTTPProfile? = try SyncHTTPProfile(
            fixture: fixture,
            device: account.devices[1],
            directory: directory,
        )
        await second?.activate()
        #expect(second?.store.loadSnapshot()?.tabs.map(\.id) == initial.tabs.map(\.id))

        await second?.disconnect()
        let deletedID = try #require(initial.tabs.first?.id)
        let survivor = try syncHTTPSnapshot(spaceID: #require(initial.spaces?.first?.id), tabs: [initial.tabs[1]])
        second?.store.saveSnapshot(survivor)
        #expect(second?.store.loadSnapshot()?.tabs.map(\.id) == survivor.tabs.map(\.id))
        second = nil

        // Another device edits the deleted identity while this SQLite profile is offline.
        let stale = try syncHTTPSnapshot(
            spaceID: #require(initial.spaces?.first?.id),
            tabs: [syncHTTPTab(copying: initial.tabs[0], title: "remote edit while offline"), initial.tabs[1]],
        )
        await first.saveAndSend(stale)
        second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        #expect(second?.store.loadSnapshot()?.tabs.map(\.id) == survivor.tabs.map(\.id))
        await second?.activate()
        await first.pull()

        #expect(first.store.loadSnapshot()?.tabs.map(\.id) == survivor.tabs.map(\.id))
        #expect(second?.store.loadSnapshot()?.tabs.map(\.id) == survivor.tabs.map(\.id))
        let state = try await fixture.inspect(account)
        #expect(state.tabs.first { $0.id == deletedID }?.deleted == true)
        #expect(state.tabs.filter { !$0.deleted }.map(\.id) == survivor.tabs.compactMap(\.id))
        await second?.disconnect()
        await first.disconnect()
        try await fixture.complete(account)
    }

    @Test func lostAcknowledgementReplaysExactMutationWithoutRollingBackOtherDevice() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("lost-ack")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        var first: SyncHTTPProfile? = try SyncHTTPProfile(
            fixture: fixture,
            device: account.devices[0],
            directory: directory,
        )
        let initial = syncHTTPSnapshot()
        first?.store.saveSnapshot(initial)
        await first?.activate()
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        let spaceID = try #require(initial.spaces?.first?.id)
        let oldEdit = syncHTTPSnapshot(
            spaceID: spaceID,
            tabs: [
                syncHTTPTab(copying: initial.tabs[0], title: String(repeating: "lost-ack-", count: 200)),
                initial.tabs[1],
            ],
        )
        try await fixture.command("drop", deviceID: account.devices[0].deviceID)
        await first?.saveAndSend(oldEdit)
        let afterDrop = try await fixture.inspect(account)
        let lostAttempt = try #require(afterDrop.attempts.last { $0.deviceID == account.devices[0].deviceID })
        #expect(lostAttempt.status == 201)
        #expect(lostAttempt.compressed, "Exercise the production gzip request path")
        await first?.disconnect()
        first = nil

        await second.pull()
        let newer = syncHTTPSnapshot(
            spaceID: spaceID,
            tabs: [initial.tabs[1], syncHTTPTab(copying: initial.tabs[0], title: "newer remote title")],
        )
        await second.saveAndSend(newer)
        let beforeRetry = try await fixture.inspect(account)
        try await fixture.command("release", deviceID: account.devices[0].deviceID)
        first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        await first?.activate()
        await first?.pull()
        await second.pull()
        let afterRetry = try await fixture.inspect(account)
        let retries = afterRetry.attempts.filter { $0.mutationID == lostAttempt.mutationID }
        let attemptsBeforeReopen = beforeRetry.attempts.count(where: { $0.mutationID == lostAttempt.mutationID })

        #expect(retries.count > attemptsBeforeReopen, "Reopened SQLite outbox must retry the committed mutation")
        #expect(Set(retries.map(\.digest)) == [lostAttempt.digest])
        #expect(afterRetry.eventCount == beforeRetry.eventCount, "Receipt replay must append no event")
        #expect(afterRetry.receiptCount == beforeRetry.receiptCount)
        #expect(first?.store.loadSnapshot()?.tabs == newer.tabs)
        #expect(second.store.loadSnapshot()?.tabs == newer.tabs)
        #expect(afterRetry.tabs.filter { !$0.deleted }.map(\.id) == newer.tabs.compactMap(\.id))
        #expect(afterRetry.tabs.first { $0.id == initial.tabs[0].id }?.title == "newer remote title")
        await first?.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func localEditWhileAcknowledgementIsHeldRemainsQueuedAndConverges() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("edit-during-ack")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        let initial = syncHTTPSnapshot()
        first.store.saveSnapshot(initial)
        await first.activate()
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        let spaceID = try #require(initial.spaces?.first?.id)
        let intermediate = syncHTTPSnapshot(
            spaceID: spaceID, tabs: [syncHTTPTab(copying: initial.tabs[0], title: "in flight"), initial.tabs[1]],
        )
        let latest = syncHTTPSnapshot(
            spaceID: spaceID, tabs: [
                initial.tabs[1],
                syncHTTPTab(copying: initial.tabs[0], title: "edited while ACK held"),
            ],
        )
        try await fixture.command("hold", deviceID: account.devices[0].deviceID)
        first.store.saveSnapshot(intermediate)
        first.service.schedulePush(snapshot: intermediate)
        do {
            try await fixture.waitForHeldAcknowledgement(account, deviceID: account.devices[0].deviceID)
            first.store.saveSnapshot(latest)
            first.service.schedulePush(snapshot: latest)
            #expect(first.store.loadSnapshot()?.tabs == latest.tabs)
            try await fixture.command("release", deviceID: account.devices[0].deviceID)
        } catch {
            try? await fixture.command("release", deviceID: account.devices[0].deviceID)
            throw error
        }
        await first.service.waitForPendingOperations()
        await second.pull()
        #expect(first.store.loadSnapshot()?.tabs == latest.tabs)
        #expect(second.store.loadSnapshot()?.tabs == latest.tabs)
        let state = try await fixture.inspect(account)
        #expect(state.tabs.filter { !$0.deleted }.map(\.id) == latest.tabs.compactMap(\.id))
        #expect(state.tabs.first { $0.id == initial.tabs[0].id }?.title == "edited while ACK held")
        #expect(Set(state.attempts.filter { $0.deviceID == account.devices[0].deviceID }.map(\.mutationID)).count == 3)
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func globalFavoriteSurvivesHistoricalSpaceDeletionUntilExplicitTabDeletion() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("global-favorite")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        let historicalSpace = BrowserSpaceSessionSnapshot(
            id: UUID().uuidString,
            title: "Historical",
            systemImageName: "clock",
        )
        let remainingSpace = BrowserSpaceSessionSnapshot(
            id: UUID().uuidString,
            title: "Remaining",
            systemImageName: "globe",
        )
        let favorite = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://favorite.example", userTitleOverride: "Favorite",
            placement: .app, spaceID: historicalSpace.id,
        )
        let ordinaryChild = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://ordinary.example", spaceID: historicalSpace.id,
        )
        let survivor = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://survivor.example", spaceID: remainingSpace.id,
        )
        let initial = BrowserTabSessionSnapshot(
            spaces: [historicalSpace, remainingSpace], tabs: [favorite, ordinaryChild, survivor],
        )
        first.store.saveSnapshot(initial)
        await first.activate()
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        #expect(second.store.loadSnapshot()?.tabs == initial.tabs)

        let afterSpaceDeletion = BrowserTabSessionSnapshot(spaces: [remainingSpace], tabs: [favorite, survivor])
        await first.saveAndSend(afterSpaceDeletion)
        await second.pull()
        #expect(first.store.loadSnapshot()?.tabs == afterSpaceDeletion.tabs)
        #expect(second.store.loadSnapshot()?.tabs == afterSpaceDeletion.tabs)
        #expect(second.store.loadSnapshot()?.spaces?.map(\.id) == [remainingSpace.id])
        let stateAfterSpaceDeletion = try await fixture.inspect(account)
        let favoriteRow = try #require(stateAfterSpaceDeletion.tabs.first { $0.id == favorite.id })
        #expect(!favoriteRow.deleted && !favoriteRow.tombstoned)
        #expect(stateAfterSpaceDeletion.tabs.first { $0.id == ordinaryChild.id }?.tombstoned == true)

        let remoteFavorite = try #require(second.store.loadSnapshot()?.tabs.first { $0.id == favorite.id })
        try #require(remoteFavorite.spaceID == historicalSpace.id)
        let renamedFavorite = BrowserTabSessionSnapshotTab(
            id: remoteFavorite.id, urlString: remoteFavorite.urlString, userTitleOverride: "Renamed global Favorite",
            placement: .app, spaceID: remoteFavorite.spaceID,
        )
        let renamed = BrowserTabSessionSnapshot(spaces: [remainingSpace], tabs: [renamedFavorite, survivor])
        await second.saveAndSend(renamed)
        await first.pull()
        #expect(first.store.loadSnapshot()?.tabs == renamed.tabs)
        #expect(second.store.loadSnapshot()?.tabs == renamed.tabs)
        let stateAfterRename = try await fixture.inspect(account)
        #expect(stateAfterRename.tabs.first { $0.id == favorite.id }?.title == "Renamed global Favorite")
        #expect(stateAfterRename.tabs.filter { !$0.deleted }.map(\.id) == renamed.tabs.compactMap(\.id))

        let afterExplicitDeletion = BrowserTabSessionSnapshot(spaces: [remainingSpace], tabs: [survivor])
        await first.saveAndSend(afterExplicitDeletion)
        await second.pull()
        #expect(first.store.loadSnapshot()?.tabs == [survivor])
        #expect(second.store.loadSnapshot()?.tabs == [survivor])
        let finalState = try await fixture.inspect(account)
        let deletedFavorite = try #require(finalState.tabs.first { $0.id == favorite.id })
        #expect(deletedFavorite.deleted && deletedFavorite.tombstoned)
        #expect(finalState.tabs.filter { !$0.deleted }.map(\.id) == [survivor.id].compactMap(\.self))
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func folderOpenedOrClosedOnOneDeviceIsTheSameOnTheOther() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("folder-state")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let space = BrowserSpaceSessionSnapshot(id: UUID().uuidString, title: "Folders", systemImageName: "folder")
        func folder(_ title: String, isExpanded: Bool) -> BrowserPinnedTabFolderSessionSnapshot {
            .init(id: UUID().uuidString, spaceID: space.id, title: title, isExpanded: isExpanded)
        }
        func states(_ profile: SyncHTTPProfile) -> [String: Bool] {
            Dictionary(
                (profile.store.loadSnapshot()?.pinnedTabFolders ?? []).map { ($0.title, $0.isExpanded) },
                uniquingKeysWith: { first, _ in first },
            )
        }
        // The profile's session with one folder opened, closed or renamed, as its window saves it.
        func session(
            _ profile: SyncHTTPProfile, folder id: String, isExpanded: Bool? = nil, title: String? = nil,
        ) throws -> BrowserTabSessionSnapshot {
            let stored = try #require(profile.store.loadSnapshot())
            return BrowserTabSessionSnapshot(
                spaces: stored.spaces,
                pinnedTabFolders: stored.pinnedTabFolders?.map {
                    $0.id == id
                        ? .init(
                            id: $0.id, spaceID: $0.spaceID, parentFolderID: $0.parentFolderID, title: title ?? $0.title,
                            systemImageName: $0.systemImageName, isExpanded: isExpanded ?? $0.isExpanded,
                            pinnedSiblingRank: $0.pinnedSiblingRank,
                        )
                        : $0
                },
                tabs: stored.tabs,
            )
        }

        // The first device signs in with one folder open and one closed: both go up with their state.
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        let reading = folder("Reading", isExpanded: true), work = folder("Work", isExpanded: false)
        let pinned = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://pinned.example", pinnedURLString: "https://pinned.example",
            placement: .spacePinned, spaceID: space.id, pinnedFolderID: reading.id,
        )
        first.store.saveSnapshot(BrowserTabSessionSnapshot(
            spaces: [space], pinnedTabFolders: [reading, work], tabs: [pinned],
        ))
        await first.activate()
        var server = try await fixture.inspect(account)
        #expect(server.folders.first { $0.id == reading.id }?.isExpanded == true)
        #expect(server.folders.first { $0.id == work.id }?.isExpanded == false)

        // A new device takes the account's state: neither every folder open nor every folder closed.
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        #expect(states(second) == ["Reading": true, "Work": false])

        // Closed there, closed here.
        try await second.saveAndSend(session(second, folder: reading.id, isExpanded: false))
        await first.pull()
        #expect(states(first) == ["Reading": false, "Work": false])
        #expect(first.store.loadSnapshot()?.tabs.first?.pinnedFolderID == reading.id)

        // One device opens a folder while the other, which has not heard of it yet, renames it:
        // the rename says nothing of the state, and both end with the folder open under its new name.
        try await first.saveAndSend(session(first, folder: work.id, isExpanded: true))
        try await second.saveAndSend(session(second, folder: work.id, title: "Office"))
        await first.pull()
        await second.pull()
        #expect(states(first) == ["Reading": false, "Office": true])
        #expect(states(second) == ["Reading": false, "Office": true])

        // Both toggle the same folder at once: the one the server commits last is the one both show.
        try await first.saveAndSend(session(first, folder: reading.id, isExpanded: true))
        try await second.saveAndSend(session(second, folder: reading.id, isExpanded: true))
        try await second.saveAndSend(session(second, folder: reading.id, isExpanded: false))
        await first.pull()
        await second.pull()
        #expect(states(first) == ["Reading": false, "Office": true])
        #expect(states(second) == ["Reading": false, "Office": true])

        // A row sent again without its state under the same identity: the server knows it applied the row as
        // it was, and the transport tells that answer from any other failure.
        let configuration = try #require(BrowserSyncConfiguration(baseURL: fixture.baseURL))
        let client = BrowserRemoteSyncClient(
            configuration: configuration,
            session: URLSession(configuration: .ephemeral),
        )
        let device = account.devices[0]
        let authSession = BrowserAuthSession(
            accessToken: device.accessToken, userID: device.userID, userEmail: nil, deviceID: device.deviceID,
            serverURL: fixture.baseURL,
        )
        let row = UUID().uuidString
        _ = try await client.push(
            mutation: BrowserSyncFolderMutation(id: row, operations: [
                .patchFolder(id: work.id, fields: .init(title: "Desk", isExpanded: false)),
            ]),
            authSession: authSession,
        )
        try await second.saveAndSend(session(second, folder: work.id, title: "Bureau"))
        await #expect {
            _ = try await client.push(
                mutation: BrowserSyncFolderMutation(id: row, operations: [
                    .patchFolder(id: work.id, fields: .init(title: "Desk")),
                ]),
                authSession: authSession,
            )
        } throws: { error in
            if case BrowserRemoteSyncError.mutationAlreadyUsed = error {
                true
            } else {
                false
            }
        }

        server = try await fixture.inspect(account)
        #expect(server.folders.first { $0.id == reading.id }?.isExpanded == false)
        #expect(server.folders.first { $0.id == work.id }?.isExpanded == false)
        #expect(server.folders.first { $0.id == work.id }?.title == "Bureau")
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }

    @Test func rowAppliedBeforeAServerRollbackRunsOnceAndTheQueueMovesOn() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("folder-state-rollback")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let space = BrowserSpaceSessionSnapshot(id: UUID().uuidString, title: "Folders", systemImageName: "folder")
        let work = BrowserPinnedTabFolderSessionSnapshot(
            id: UUID().uuidString, spaceID: space.id, title: "Work", isExpanded: true,
        )
        func folder(_ profile: SyncHTTPProfile) -> [String: Bool] {
            Dictionary(
                (profile.store.loadSnapshot()?.pinnedTabFolders ?? []).map { ($0.title, $0.isExpanded) },
                uniquingKeysWith: { first, _ in first },
            )
        }
        // The profile's session with its folder renamed, opened or closed, as its window saves it.
        func session(
            _ profile: SyncHTTPProfile, title: String? = nil, isExpanded: Bool? = nil,
        ) throws -> BrowserTabSessionSnapshot {
            let stored = try #require(profile.store.loadSnapshot())
            return BrowserTabSessionSnapshot(
                spaces: stored.spaces,
                pinnedTabFolders: stored.pinnedTabFolders?.map {
                    .init(
                        id: $0.id, spaceID: $0.spaceID, parentFolderID: $0.parentFolderID, title: title ?? $0.title,
                        systemImageName: $0.systemImageName, isExpanded: isExpanded ?? $0.isExpanded,
                        pinnedSiblingRank: $0.pinnedSiblingRank,
                    )
                },
                tabs: stored.tabs,
            )
        }
        func serverFolder() async throws -> SyncHTTPFixture.Inspection.Folder {
            try #require(try await fixture.inspect(account).folders.first { $0.id == work.id })
        }

        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        first.store.saveSnapshot(BrowserTabSessionSnapshot(spaces: [space], pinnedTabFolders: [work], tabs: [
            BrowserTabSessionSnapshotTab(
                id: UUID().uuidString, urlString: "https://pinned.example", pinnedURLString: "https://pinned.example",
                placement: .spacePinned, spaceID: space.id, pinnedFolderID: work.id,
            ),
        ]))
        await first.activate()
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        #expect(folder(second) == ["Work": true])

        // One row renames the folder and closes it. The server applies it and the answer is lost.
        try await fixture.command("drop", deviceID: account.devices[0].deviceID)
        try await first.saveAndSend(session(first, title: "Desk", isExpanded: false))
        try await fixture.command("release", deviceID: account.devices[0].deviceID)
        var server = try await serverFolder()
        #expect(server.title == "Desk" && server.isExpanded == false)
        let row = try #require(try first.store.pendingSyncQueue(for: first.owner).first)
        #expect(try first.store.pendingSyncQueue(for: first.owner).count == 1)

        // The other device gives the folder another name. Then the server is one from before folder state.
        await second.pull()
        try await second.saveAndSend(session(second, title: "Bureau"))
        try await fixture.setFolderState(false, account: account)

        // The device sends its row again as it was, and that server's schema refuses it.
        try await first.sendSavedChanges()
        #expect(try first.store.pendingSyncQueue(for: first.owner) == [row])

        // A pull says the server carries no state. The row goes without it under its own identity; the
        // server has the receipt of the row as it was and refuses to run the rename again. The next pull
        // drops the row. The other device's name stands on the server and here.
        await first.pull()
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        server = try await serverFolder()
        #expect(server.title == "Bureau" && server.isExpanded == false)
        #expect(folder(first) == ["Bureau": false])

        // The queue moves on: a rename reaches the server, and opening the folder waits here.
        try await first.saveAndSend(session(first, isExpanded: true))
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        try await first.saveAndSend(session(first, title: "Table"))
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        server = try await serverFolder()
        #expect(server.title == "Table" && server.isExpanded == false)
        #expect(folder(first) == ["Table": true])

        // The server carries the state again: what the person did meanwhile goes up, and the other device
        // takes it.
        try await fixture.setFolderState(true, account: account)
        await first.pull()
        #expect(try first.store.pendingSyncQueue(for: first.owner).isEmpty)
        server = try await serverFolder()
        #expect(server.title == "Table" && server.isExpanded == true)
        await second.pull()
        #expect(folder(second) == ["Table": true])
        #expect(folder(first) == ["Table": true])
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }
}

// MARK: - SyncHTTPFixture

struct SyncHTTPFixture: Decodable {
    struct Device: Decodable {
        let deviceID: String
        let userID: String
        let accessToken: String
    }

    struct Account: Decodable {
        let scenario: String
        let userID: String
        let devices: [Device]
    }

    struct Inspection: Decodable {
        struct Tab: Decodable {
            let id: String
            let rank: Double
            let spaceID: String
            let placement: String
            let urlString: String
            let title: String?
            let pinnedFolderID: String?
            let lastActivityAt: String?
            let deleted: Bool
            let tombstoned: Bool
        }

        struct Attempt: Decodable {
            let deviceID: String
            let mutationID: String
            let protocolVersion: Int
            let digest: String
            let compressed: Bool
            let status: Int
        }

        struct Folder: Decodable {
            let id: String
            let spaceID: String
            let parentFolderID: String?
            let title: String
            let systemImageName: String?
            let rank: Double
            let deleted: Bool
            let isExpanded: Bool?
        }

        struct Pull: Decodable {
            let deviceID: String
            let protocolVersion: Int
            let cursor: Int
            let status: Int
            let eventCount: Int?
            let responseCursor: Int?
        }

        let eventCount: Int
        let receiptCount: Int
        let tabs: [Tab]
        let folders: [Folder]
        let attempts: [Attempt]
        let heldDeviceIDs: [String]
        let observedPulls: [Pull]
        let heldPullDeviceIDs: [String]
    }

    static var environmentPath: String? {
        ProcessInfo.processInfo.environment["OPENARC_SYNC_HTTP_FIXTURE"]
            ?? ProcessInfo.processInfo.environment["TEST_RUNNER_OPENARC_SYNC_HTTP_FIXTURE"]
    }

    let baseURL: URL
    let controlURL: URL
    let controlToken: String
    let accounts: [Account]

    static func load() throws -> Self {
        let path = try #require(environmentPath)
        let fixture = try JSONDecoder().decode(Self.self, from: Data(contentsOf: URL(fileURLWithPath: path)))
        try #require([fixture.baseURL, fixture.controlURL].allSatisfy { $0.scheme == "http" && $0.host == "127.0.0.1" })
        return fixture
    }

    func account(_ scenario: String) throws -> Account {
        let account = try #require(accounts.first { $0.scenario == scenario })
        try #require(account.devices.count == 2)
        return account
    }

    func inspect(_ account: Account) async throws -> Inspection {
        try await JSONDecoder().decode(Inspection.self, from: send(["action": "inspect", "userID": account.userID]))
    }

    func command(_ action: String, deviceID: String) async throws {
        _ = try await send(["action": action, "deviceID": deviceID])
    }

    func complete(_ account: Account) async throws {
        _ = try await send(["action": "complete", "scenario": account.scenario])
    }

    func holdPull(deviceID: String, cursor: Int) async throws {
        struct Command: Encodable { let action = "holdpull"
            let deviceID: String
            let cursor: Int
        }
        _ = try await send(Command(deviceID: deviceID, cursor: cursor))
    }

    func setCapabilities(_ versions: [Int], account: Account) async throws {
        struct Command: Encodable { let action = "setcapabilities"
            let userID: String
            let versions: [Int]
        }
        _ = try await send(Command(userID: account.userID, versions: versions))
    }

    /// Whether the account's server carries folder state: without it the fixture answers as a server from
    /// before it does.
    func setFolderState(_ enabled: Bool, account: Account) async throws {
        struct Command: Encodable { let action = "setfolderstate"
            let userID: String
            let enabled: Bool
        }
        _ = try await send(Command(userID: account.userID, enabled: enabled))
    }

    func rotateDevice(_ account: Account) async throws -> Device {
        try await JSONDecoder().decode(Device.self, from: send(["action": "rotate", "userID": account.userID]))
    }

    func waitForHeldPull(_ account: Account, deviceID: String) async throws {
        for _ in 0..<100 {
            if try await inspect(account).heldPullDeviceIDs.contains(deviceID) {
                return
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        throw SyncHTTPError.pullWasNotHeld
    }

    func waitForHeldAcknowledgement(_ account: Account, deviceID: String) async throws {
        for _ in 0..<100 {
            if try await inspect(account).heldDeviceIDs.contains(deviceID) {
                return
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        throw SyncHTTPError.acknowledgementWasNotHeld
    }

    func send(_ command: some Encodable) async throws -> Data {
        var request = URLRequest(url: controlURL, timeoutInterval: 10)
        request.httpMethod = "POST"
        request.setValue("Bearer \(controlToken)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONEncoder().encode(command)
        let (data, response) = try await URLSession.shared.data(for: request)
        try #require((response as? HTTPURLResponse)?.statusCode == 200)
        return data
    }
}

// MARK: - SyncHTTPProfile

@MainActor final class SyncHTTPProfile {
    // MARK: Internal

    let store: BrowserSQLiteSessionStore
    let service: BrowserSyncService
    let owner: BrowserSyncOwner

    // MARK: Private

    private let auth: SyncHTTPAuth
    private let urlSession: URLSession

    init(fixture: SyncHTTPFixture, device: SyncHTTPFixture.Device, directory: URL, databaseID: String? = nil) throws {
        let store = try BrowserSQLiteSessionStore(
            databaseURL: directory.appendingPathComponent("\(databaseID ?? device.deviceID).sqlite"),
        )
        let configuration = try #require(BrowserSyncConfiguration(baseURL: fixture.baseURL))
        let urlConfiguration = URLSessionConfiguration.ephemeral
        urlConfiguration.timeoutIntervalForRequest = 15
        urlConfiguration.timeoutIntervalForResource = 20
        let urlSession = URLSession(configuration: urlConfiguration)
        let auth = SyncHTTPAuth(session: BrowserAuthSession(
            accessToken: device.accessToken, userID: device.userID, userEmail: nil,
            deviceID: device.deviceID, serverURL: fixture.baseURL,
        ))
        let owner = BrowserSyncOwner(baseURL: fixture.baseURL, userID: device.userID)
        try store.bindSyncOwner(owner)
        self.owner = owner
        self.store = store
        self.urlSession = urlSession
        self.auth = auth
        self.service = BrowserSyncService(
            localStore: store, remoteClient: BrowserRemoteSyncClient(configuration: configuration, session: urlSession),
            authSessionStore: auth, pushDebounce: .zero, pollInterval: nil, retryDelay: nil,
        )
    }

    static func directory() -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent(
            "BrowserSyncHTTPTests-\(UUID().uuidString)",
            isDirectory: true,
        )
    }

    func activate() async {
        service.accountSessionDidChange(auth.session)
        service.setRuntimeActive(true)
        await service.waitForPendingOperations()
    }

    func saveAndSend(_ snapshot: BrowserTabSessionSnapshot) async {
        store.saveSnapshot(snapshot)
        service.schedulePush(snapshot: snapshot)
        await service.waitForPendingOperations()
    }

    func pull() async {
        service.schedulePull()
        await service.waitForPendingOperations()
    }

    func sendSavedChanges() async throws {
        try service.schedulePush(snapshot: #require(store.loadSnapshot()))
        await service.waitForPendingOperations()
    }

    func suspend() async {
        service.accountSessionDidChange(nil)
        await service.waitForPendingOperations()
    }

    func disconnect() async {
        await suspend()
        urlSession.invalidateAndCancel()
    }
}

// MARK: - SyncHTTPAuth

@MainActor private final class SyncHTTPAuth: BrowserSyncAuthSessionReading {
    // MARK: Internal

    let session: BrowserAuthSession

    init(session: BrowserAuthSession) { self.session = session }

    func loadSession() -> BrowserAuthSession? { session }
}

// MARK: - SyncHTTPError

private enum SyncHTTPError: Error {
    case acknowledgementWasNotHeld
    case expectedSemanticMutation
    case pullWasNotHeld
}

private func syncHTTPSnapshot(
    spaceID: String = UUID().uuidString,
    tabs: [BrowserTabSessionSnapshotTab]? = nil,
) -> BrowserTabSessionSnapshot {
    BrowserTabSessionSnapshot(
        spaces: [BrowserSpaceSessionSnapshot(id: spaceID, title: "HTTP integration", systemImageName: "globe")],
        tabs: tabs ?? [
            BrowserTabSessionSnapshotTab(
                id: UUID().uuidString,
                urlString: "https://example.test/first",
                spaceID: spaceID,
            ),
            BrowserTabSessionSnapshotTab(
                id: UUID().uuidString,
                urlString: "https://example.test/second",
                spaceID: spaceID,
            ),
        ],
    )
}

private func syncHTTPTab(copying tab: BrowserTabSessionSnapshotTab, title: String) -> BrowserTabSessionSnapshotTab {
    BrowserTabSessionSnapshotTab(id: tab.id, urlString: tab.urlString, userTitleOverride: title, spaceID: tab.spaceID)
}

private func syncHTTPSemanticSnapshot(
    title: String? = nil,
    moved: Bool = false,
    deleted: Bool = false,
) -> BrowserTabSessionSnapshot {
    let moving = BrowserTabSessionSnapshotTab(
        id: "moving", urlString: "https://moving.example", userTitleOverride: title,
        spaceID: moved ? "target" : "source",
    )
    let sentinel = BrowserTabSessionSnapshotTab(
        id: "source-sentinel", urlString: "https://source.example", spaceID: "source",
    )
    let anchor = BrowserTabSessionSnapshotTab(id: "anchor", urlString: "https://anchor.example", spaceID: "target")
    return BrowserTabSessionSnapshot(
        spaces: [
            BrowserSpaceSessionSnapshot(id: "source", title: "Source", systemImageName: "globe"),
            BrowserSpaceSessionSnapshot(id: "target", title: "Target", systemImageName: "star"),
        ],
        tabs: deleted ? [sentinel, anchor] : (moved ? [sentinel, moving, anchor] : [moving, sentinel, anchor]),
    )
}

private let syncHTTPModelDate = Date(timeIntervalSince1970: 1_800_000_000)

private func syncHTTPExplicitSnapshot(
    source: [String], target: [String], titles: [String: String] = [:],
) -> BrowserTabSessionSnapshot {
    BrowserTabSessionSnapshot(
        spaces: [
            BrowserSpaceSessionSnapshot(
                id: "source",
                title: "Source",
                systemImageName: "globe",
                selectedTabIndex: source.isEmpty
                    ? nil
                    : 0,
            ),
            BrowserSpaceSessionSnapshot(
                id: "target",
                title: "Target",
                systemImageName: "star",
                selectedTabIndex: target.isEmpty
                    ? nil
                    : 0,
            ),
        ],
        tabs: [("source", source), ("target", target)].flatMap { space, ids in
            ids.map { id in BrowserTabSessionSnapshotTab(
                id: id, urlString: "https://\(id).example", userTitleOverride: titles[id], spaceID: space,
                lastActivityTimestamp: syncHTTPModelDate.timeIntervalSince1970,
            ) }
        },
    )
}

private func syncHTTPSemanticMutation(_ queued: BrowserSyncQueuedMutation) throws -> BrowserSyncSemanticMutation {
    guard case .semantic(let mutation) = queued else {
        Issue.record("Expected durable semantic mutation")
        throw SyncHTTPError.expectedSemanticMutation
    }
    return mutation
}

extension BrowserSyncHTTPIntegrationTests {}

private func syncHTTPFolderMutation(_ queued: BrowserSyncQueuedMutation) throws -> BrowserSyncFolderMutation {
    guard case .folders(let mutation) = queued else { throw SyncHTTPError.expectedSemanticMutation }
    return mutation
}

private func syncHTTPFolderRecords(_ snapshot: BrowserTabSessionSnapshot) -> [BrowserSyncChange] {
    BrowserSyncFolderProjection.canonicalChanges(snapshot)
        .filter { $0.entityType != .space }
        .sorted { BrowserSyncOutboxProjection.key($0) < BrowserSyncOutboxProjection.key($1) }
}

extension BrowserSyncHTTPIntegrationTests {
    @Test func olderQueuedActivityKeepsCanonicalMaximumThroughLostACKReopenAndDeletion() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("folder-activity-replay")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        let firstDatabase = try DatabaseQueue(path: directory
            .appendingPathComponent(account.devices[0].deviceID + ".sqlite")
            .path)
        func queueBytes() throws -> [Data] {
            try firstDatabase.read { try Data.fetchAll(
                $0,
                sql: "SELECT payload FROM browser_sync_outbox ORDER BY position",
            ) }
        }
        let initialTime: TimeInterval = 1_800_000_000
        let oldTime = initialTime + 100
        let remoteTime = initialTime + 200
        let newestTime = initialTime + 300
        await first.activate()
        await first.saveAndSend(syncHTTPActivitySnapshot(activity: initialTime))
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        await second.activate()
        await first.suspend()
        first.store.saveSnapshot(syncHTTPActivitySnapshot(activity: oldTime))
        let frozen = try first.store.pendingSyncQueue(for: first.owner)
        try #require(frozen.count == 1)
        let oldMutation = try syncHTTPFolderMutation(frozen[0])
        #expect(oldMutation.operations == [.patchTab(
            id: "moving", fields: .init(lastActivityAt: .set(
                ISO8601DateFormatter().string(from: Date(timeIntervalSince1970: oldTime)),
            )),
        )])
        let frozenBytes = try queueBytes()
        try #require(frozenBytes.count == 1)
        let remote = syncHTTPActivitySnapshot(activity: remoteTime, title: "Remote rename", moved: true)
        await second.saveAndSend(remote)

        // The coordinator pulls the newer canonical row before retrying its
        // older immutable operation. Losing the ACK leaves that operation in
        // the pending overlay, so a passing assertion cannot rely on dequeuing it.
        try await fixture.command("drop", deviceID: account.devices[0].deviceID)
        await first.activate()
        #expect(try first.store.pendingSyncQueue(for: first.owner) == frozen)
        #expect(try queueBytes() == frozenBytes)
        #expect(first.store.loadSnapshot()?.tabs.first { $0.id == "moving" }?.lastActivityTimestamp == remoteTime)
        #expect(first.store.loadSnapshot()?.tabs.first { $0.id == "moving" }?.userTitleOverride == "Remote rename")
        #expect(first.store.loadSnapshot()?.tabs.first { $0.id == "moving" }?.spaceID == "target")
        let committed = try await fixture.inspect(account)
        let originalAttempt = try #require(committed.attempts.last { $0.mutationID == oldMutation.id })
        #expect(originalAttempt.protocolVersion == 4 && originalAttempt.status == 201)
        #expect(committed.tabs.first { $0.id == "moving" }?.lastActivityAt == syncHTTPActivityDate(remoteTime))
        #expect(committed.tabs.first { $0.id == "moving" }?.title == "Remote rename")
        #expect(committed.tabs.first { $0.id == "moving" }?.spaceID == "target")
        await first.disconnect()

        await second.pull()
        #expect(
            second.store.loadSnapshot()?.tabs.first { $0.id == "moving" }?.lastActivityTimestamp == remoteTime,
            "The event for the older committed patch must publish the SQL maximum, not its input",
        )
        let newest = syncHTTPActivitySnapshot(activity: newestTime, title: "After lost ACK", moved: false)
        await second.saveAndSend(newest)
        let beforeRetry = try await fixture.inspect(account)
        try await fixture.command("release", deviceID: account.devices[0].deviceID)
        let reopened = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        #expect(try reopened.store.pendingSyncQueue(for: reopened.owner) == frozen)
        #expect(try queueBytes() == frozenBytes)
        #expect(reopened.store.loadSnapshot()?.tabs.first { $0.id == "moving" }?.lastActivityTimestamp == remoteTime)
        await reopened.activate()
        await second.pull()
        let afterRetry = try await fixture.inspect(account)
        let attempts = afterRetry.attempts.filter { $0.mutationID == oldMutation.id }
        #expect(attempts.count > beforeRetry.attempts.count(where: { $0.mutationID == oldMutation.id }))
        #expect(Set(attempts.map(\.digest)) == [originalAttempt.digest])
        #expect(attempts.allSatisfy { $0.protocolVersion == 4 && $0.status == 201 })
        #expect(afterRetry.eventCount == beforeRetry.eventCount && afterRetry.receiptCount == beforeRetry.receiptCount)
        #expect(afterRetry.tabs.first { $0.id == "moving" }?.lastActivityAt == syncHTTPActivityDate(newestTime))
        #expect(afterRetry.tabs.first { $0.id == "moving" }?.title == "After lost ACK")
        #expect(afterRetry.tabs.first { $0.id == "moving" }?.spaceID == "source")
        for profile in [reopened, second] {
            #expect(profile.store.loadSnapshot()?.tabs.first { $0.id == "moving" }?.lastActivityTimestamp == newestTime)
            #expect(profile.store
                .loadSnapshot()?
                .tabs
                .first { $0.id == "moving" }?
                .userTitleOverride == "After lost ACK")
            #expect(profile.store.loadSnapshot()?.tabs.first { $0.id == "moving" }?.spaceID == "source")
            #expect(try profile.store.pendingSyncQueue(for: profile.owner).isEmpty)
        }
        #expect(try syncHTTPFolderRecords(#require(reopened.store.loadSnapshot())) ==
            syncHTTPFolderRecords(#require(second.store.loadSnapshot())))

        // Even a later activity plus metadata patch cannot defeat a permanent
        // server deletion. It must drain as a terminal receipt, never recreate.
        await reopened.suspend()
        reopened.store.saveSnapshot(syncHTTPActivitySnapshot(activity: newestTime + 100, title: "Stale after delete"))
        let afterDeletePending = try reopened.store.pendingSyncQueue(for: reopened.owner)
        try #require(afterDeletePending.count == 1)
        let afterDeleteMutation = try syncHTTPFolderMutation(afterDeletePending[0])
        #expect(afterDeleteMutation.operations.contains { operation in
            if case .patchTab(let id, let fields) = operation {
                return id == "moving" && fields.lastActivityAt != .unchanged
            }
            return false
        })
        await second.saveAndSend(syncHTTPActivitySnapshot(activity: newestTime, deleted: true))
        let deleted = try await fixture.inspect(account)
        #expect(deleted.tabs.first { $0.id == "moving" }?.tombstoned == true)
        await reopened.activate()
        await second.pull()
        let final = try await fixture.inspect(account)
        #expect(final.tabs.first { $0.id == "moving" }?.tombstoned == true)
        #expect(final.eventCount == deleted.eventCount)
        #expect(final.attempts.contains { $0.mutationID == afterDeleteMutation.id && $0.status == 201 })
        for profile in [reopened, second] {
            #expect(profile.store.loadSnapshot()?.tabs.contains { $0.id == "moving" } == false)
            #expect(try profile.store.pendingSyncQueue(for: profile.owner).isEmpty)
        }
        await reopened.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }
}

private func syncHTTPActivitySnapshot(
    activity: TimeInterval, title: String? = nil, moved: Bool = false, deleted: Bool = false,
) -> BrowserTabSessionSnapshot {
    let snapshot = syncHTTPSemanticSnapshot(title: title, moved: moved, deleted: deleted)
    return BrowserTabSessionSnapshot(spaces: snapshot.spaces, tabs: snapshot.tabs.map { tab in
        guard tab.id == "moving" else { return tab }
        return BrowserTabSessionSnapshotTab(
            id: tab.id, urlString: tab.urlString, userTitleOverride: tab.userTitleOverride,
            placement: tab.placement, spaceID: tab.spaceID, lastActivityTimestamp: activity,
        )
    })
}

private func syncHTTPActivityDate(_ timestamp: TimeInterval) -> String {
    let formatter = ISO8601DateFormatter()
    formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return formatter.string(from: Date(timeIntervalSince1970: timestamp))
}

// MARK: - Joining an account

extension BrowserSyncHTTPIntegrationTests {
    @Test func joiningDeviceKeepsItsDefaultSpaceAfterAnotherDeviceDeletedItsOwn() async throws {
        let fixture = try SyncHTTPFixture.load()
        let account = try fixture.account("join-deleted-space")
        let directory = SyncHTTPProfile.directory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let defaultSpaceID = BrowserSessionDefaults.defaultSpaceID
        func defaultSpace() -> BrowserSpaceSessionSnapshot {
            BrowserSpaceSessionSnapshot(id: defaultSpaceID, title: "Space 1", systemImageName: "square.grid.2x2")
        }

        // The first device syncs the Space every fresh profile starts with, then deletes it.
        let first = try SyncHTTPProfile(fixture: fixture, device: account.devices[0], directory: directory)
        let accountSpace = BrowserSpaceSessionSnapshot(id: UUID().uuidString, title: "Account", systemImageName: "star")
        let oldTab = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://old.example", spaceID: defaultSpaceID,
        )
        let accountTab = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://account.example", spaceID: accountSpace.id,
        )
        first.store.saveSnapshot(BrowserTabSessionSnapshot(
            spaces: [defaultSpace(), accountSpace], tabs: [oldTab, accountTab],
        ))
        await first.activate()
        await first.saveAndSend(BrowserTabSessionSnapshot(spaces: [accountSpace], tabs: [accountTab]))
        let deleted = try await fixture.inspect(account)
        try #require(deleted.tabs.first { $0.id == oldTab.id }?.tombstoned == true)

        // The second device signs in with a default Space of its own in use.
        let second = try SyncHTTPProfile(fixture: fixture, device: account.devices[1], directory: directory)
        let recorder = SyncHTTPProjectionRecorder()
        second.service.setSnapshotApplier(recorder)
        let folder = BrowserPinnedTabFolderSessionSnapshot(
            id: UUID().uuidString,
            spaceID: defaultSpaceID,
            title: "Folder",
        )
        let favorite = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://favorite.example", placement: .app, spaceID: defaultSpaceID,
        )
        let pinned = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://pinned.example", pinnedURLString: "https://pinned.example",
            placement: .spacePinned, spaceID: defaultSpaceID, pinnedFolderID: folder.id,
        )
        let today = BrowserTabSessionSnapshotTab(
            id: UUID().uuidString, urlString: "https://today.example", spaceID: defaultSpaceID,
        )
        let ownIDs = [favorite, pinned, today].compactMap(\.id)
        second.store.saveSnapshot(BrowserTabSessionSnapshot(
            spaces: [defaultSpace()], pinnedTabFolders: [folder], tabs: [favorite, pinned, today],
        ))
        await second.activate()

        let renamed = try #require(recorder.renames[defaultSpaceID])
        #expect(recorder.renames.count == 1 && renamed != defaultSpaceID)
        for profile in [second, first] {
            if profile === first { await first.pull() }
            let stored = try #require(profile.store.loadSnapshot())
            #expect(Set(stored.spaces?.map(\.id) ?? []) == [accountSpace.id, renamed])
            #expect(stored.spaces?.first { $0.id == renamed }?.title == "Space 1")
            #expect(Set(stored.tabs.compactMap(\.id)) == Set(ownIDs + [accountTab.id].compactMap(\.self)))
            #expect(stored.tabs.filter { ownIDs.contains($0.id ?? "") }.allSatisfy { $0.spaceID == renamed })
            #expect(stored.pinnedTabFolders?.map(\.id) == [folder.id])
            #expect(stored.pinnedTabFolders?.first?.spaceID == renamed)
            #expect(stored.tabs.first { $0.id == pinned.id }?.pinnedFolderID == folder.id)
        }

        let state = try await fixture.inspect(account)
        for id in ownIDs {
            let row = try #require(state.tabs.first { $0.id == id })
            #expect(!row.deleted && !row.tombstoned && row.spaceID == renamed)
        }
        #expect(state.tabs.first { $0.id == pinned.id }?.pinnedFolderID == folder.id)
        #expect(state.folders.map(\.id) == [folder.id])
        #expect(state.folders.first?.spaceID == renamed && state.folders.first?.deleted == false)

        // The profile as it was before the join is kept beside its database.
        let restorePoints = try FileManager.default.contentsOfDirectory(
            at: directory.appendingPathComponent("Restore Points"), includingPropertiesForKeys: nil,
        )
        #expect(restorePoints.contains { $0.pathExtension == "sqlite" })

        // Signing in again joins nothing a second time.
        await second.suspend()
        await second.activate()
        #expect(recorder.renames.count == 1)
        #expect(try await fixture.inspect(account).tabs.count == state.tabs.count)
        await first.disconnect()
        await second.disconnect()
        try await fixture.complete(account)
    }
}

// MARK: - SyncHTTPProjectionRecorder

@MainActor private final class SyncHTTPProjectionRecorder: BrowserSyncSnapshotApplying {
    var snapshots = [BrowserTabSessionSnapshot]()
    var renames = [String: String]()

    func applyRemoteSyncSnapshot(_ snapshot: BrowserTabSessionSnapshot) { snapshots.append(snapshot) }
    func syncSpacesDidRename(_ renames: [String: String]) { self.renames.merge(renames) { _, new in new } }
}
