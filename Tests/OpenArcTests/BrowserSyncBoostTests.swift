// BrowserSyncBoostTests.swift

import Foundation
import GRDB
import Testing

// MARK: - Wire format

@Test func boostOperationsEncodeTheWireShapeAndRejectOtherEntities() throws {
    let record = BrowserSyncBoostRecord(
        host: "example.com", isEnabled: false, css: "a {}", javaScript: "run()", zappedSelectors: ["#ad"],
    )
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    let upsert = try String(
        decoding: encoder.encode(BrowserSyncBoostOperation.upsert(id: "b", record: record)),
        as: UTF8.self,
    )
    #expect(upsert ==
        ##"{"data":{"css":"a {}","host":"example.com","isEnabled":false,"javaScript":"run()","zappedSelectors":["#ad"]},"entityID":"b","entityType":"boost","kind":"upsert"}"##)
    let delete = try String(decoding: encoder.encode(BrowserSyncBoostOperation.delete(id: "b")), as: UTF8.self)
    #expect(delete == #"{"entityID":"b","entityType":"boost","kind":"delete"}"#)
    #expect(try JSONDecoder().decode(BrowserSyncBoostOperation.self, from: Data(upsert.utf8)) == .upsert(
        id: "b",
        record: record,
    ))

    let tab = Data(#"{"kind":"delete","entityType":"tab","entityID":"b"}"#.utf8)
    #expect(throws: BrowserSyncBoostError.self) { try JSONDecoder().decode(BrowserSyncBoostOperation.self, from: tab) }
    let patch = Data(#"{"kind":"patch","entityType":"boost","entityID":"b"}"#.utf8)
    #expect(throws: BrowserSyncBoostError.self) { try JSONDecoder().decode(BrowserSyncBoostOperation.self, from: patch)
    }

    var huge = record
    huge.css = String(repeating: "a", count: BrowserSyncBoostRecord.codeLimit + 1)
    #expect(!huge.isSyncable)
    #expect(throws: BrowserSyncBoostError.self) { try encoder.encode(BrowserSyncBoostOperation.upsert(
        id: "b",
        record: huge,
    )) }
    var noHost = record
    noHost.host = ""
    #expect(!noHost.isSyncable)

    let request = try JSONSerialization.jsonObject(with: JSONEncoder().encode(BrowserSyncBoostPushRequest(
        mutationID: "m", deviceID: "d", operations: [.delete(id: "b")],
    ))) as? [String: Any]
    #expect(request?["protocolVersion"] as? Int == 6)
}

@Test func boostEventsDecodeByTheirEnvelope() throws {
    let json = Data(#"""
    [{"serverSeq":4,"deviceID":null,"entityType":"boost","entityID":"b","op":"upsert","createdAt":"2026-11-19T00:00:00Z",
      "data":{"id":"b","host":"example.com","isEnabled":true,"css":"","javaScript":"","zappedSelectors":[]}},
     {"serverSeq":5,"deviceID":null,"entityType":"boost","entityID":"b","op":"delete","createdAt":"2026-11-19T00:00:00Z",
      "data":{"id":"b"}}]
    """#.utf8)
    let events = try JSONDecoder().decode([BrowserSyncEvent].self, from: json)
    guard case .boost(let data) = events[0].data else {
        Issue.record("A boost upsert decodes as a boost")
        return
    }
    #expect(data.record == .init(host: "example.com", isEnabled: true, css: "", javaScript: "", zappedSelectors: []))
    #expect(events[1].data == .deleted(id: "b"))
    // Stored events round-trip through the single-value fallback too.
    let reencoded = try JSONDecoder().decode(BrowserSyncEventData.self, from: JSONEncoder().encode(events[0].data))
    #expect(reencoded == events[0].data)
}

@Test func boostReceiptsMustAnswerTheirOwnMutationWithBoostEvents() throws {
    let mutation = BrowserSyncBoostMutation(id: UUID().uuidString, operations: [.delete(id: "b")])
    let event = BoostSyncServer.event(seq: 3, id: "b", record: nil)
    let valid = BrowserSyncBoostPushResponse(
        protocolVersion: 6, mutationID: mutation.id, cursor: 3, events: [event],
        outcomes: [.init(operationIndex: 0, status: .applied, reason: nil)],
    )
    try valid.validate(for: mutation)
    let other = BrowserSyncBoostPushResponse(
        protocolVersion: 6, mutationID: UUID().uuidString, cursor: 3, events: [event], outcomes: valid.outcomes,
    )
    #expect(throws: BrowserRemoteSyncError.self) { try other.validate(for: mutation) }
    let missingOutcome = BrowserSyncBoostPushResponse(
        protocolVersion: 6, mutationID: mutation.id, cursor: 3, events: [event], outcomes: [],
    )
    #expect(throws: BrowserRemoteSyncError.self) { try missingOutcome.validate(for: mutation) }
    let tabEvent = BrowserSyncEvent(
        serverSeq: 3, deviceID: nil, entityType: "tab", entityID: "b", op: "delete", data: .deleted(id: "b"),
        createdAt: "2026-11-19T00:00:00Z",
    )
    let foreign = BrowserSyncBoostPushResponse(
        protocolVersion: 6, mutationID: mutation.id, cursor: 3, events: [tabEvent], outcomes: valid.outcomes,
    )
    #expect(throws: BrowserRemoteSyncError.self) { try foreign.validate(for: mutation) }
}

// MARK: - Name and styling

private let styledRecord = BrowserSyncBoostRecord(
    host: "example.com", isEnabled: true, css: "", javaScript: "", zappedSelectors: [], title: "Reader",
    style: .init(
        colors: .init(
            tint: .init(hue: 210.5, saturation: 0.4), invertsLightness: true, contrast: 1.2, brightness: 0.9,
            originalSaturation: 0.25,
        ),
        fontFamily: "Georgia", textCase: .uppercase, textZoom: 1.25,
    ),
)

@Test func boostNamesAndStylingTravelInTheRecordAndOlderShapesStillDecode() throws {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    let upsert = try String(
        decoding: encoder.encode(BrowserSyncBoostOperation.upsert(id: "b", record: styledRecord)),
        as: UTF8.self,
    )
    #expect(upsert == #"{"data":{"css":"","host":"example.com","isEnabled":true,"javaScript":"","#
        + #""style":{"colors":{"brightness":0.9,"contrast":1.2,"invertsLightness":true,"originalSaturation":0.25,"#
        + #""tint":{"hue":210.5,"saturation":0.4,"secondaryHueOffset":30}},"fontFamily":"Georgia","#
        + #""textCase":"uppercase","textZoom":1.25},"title":"Reader","zappedSelectors":[]},"#
        + #""entityID":"b","entityType":"boost","kind":"upsert"}"#)
    #expect(try JSONDecoder().decode(BrowserSyncBoostOperation.self, from: Data(upsert.utf8)) == .upsert(
        id: "b",
        record: styledRecord,
    ))

    // Rows queued and baselines stored before records carried a name or style read as plain boosts.
    let plain = Data(#"{"host":"example.com","isEnabled":true,"css":"a {}","javaScript":"","zappedSelectors":[]}"#.utf8)
    let decoded = try JSONDecoder().decode(BrowserSyncBoostRecord.self, from: plain)
    #expect(decoded == BoostSyncServer.record("example.com"))
    #expect(decoded.title == nil && decoded.style == nil)
    let baseline = Data(#"{"entries":{"b":{"serverSeq":3,"record":\#(String(decoding: plain, as: UTF8.self))}}}"#.utf8)
    #expect(try JSONDecoder().decode(BrowserSyncBoostBaseline.self, from: baseline).entries["b"]?.record == decoded)
}

@Test func boostEventsCarryStylingAndDropOnlyTheFieldsTheyCannotRead() throws {
    let json = Data(#"""
    [{"serverSeq":4,"deviceID":null,"entityType":"boost","entityID":"b","op":"upsert","createdAt":"2026-11-19T00:00:00Z",
      "data":{"id":"b","host":"example.com","isEnabled":true,"css":"","javaScript":"","zappedSelectors":[],
              "title":"Reader","style":{"fontFamily":"Georgia","textCase":"smallcaps","textZoom":1.25,"shadow":true}}},
     {"serverSeq":5,"deviceID":null,"entityType":"boost","entityID":"c","op":"upsert","createdAt":"2026-11-19T00:00:00Z",
      "data":{"id":"c","host":"example.org","isEnabled":true,"css":"","javaScript":"","zappedSelectors":[],"style":{}}}]
    """#.utf8)
    let events = try JSONDecoder().decode([BrowserSyncEvent].self, from: json)
    guard case .boost(let styled) = events[0].data, case .boost(let empty) = events[1].data else {
        Issue.record("Boost upserts decode as boosts")
        return
    }
    #expect(styled.record?.title == "Reader")
    #expect(styled.record?.style == .init(fontFamily: "Georgia", textZoom: 1.25), "An unknown case drops alone")
    #expect(empty.record?.style == nil, "An empty style is the site's own look")
    let reencoded = try JSONDecoder().decode(BrowserSyncEventData.self, from: JSONEncoder().encode(events[0].data))
    #expect(reencoded == events[0].data)
}

@Test func aBoostsSyncRecordKeepsItsWholeLookWithinTheBoundsSyncAccepts() throws {
    let styled = BrowserBoost(
        host: "example.com", css: "a {}", title: "Reader", colors: styledRecord.style?.colors,
        fontFamily: "Georgia", textCase: .uppercase, textZoom: 1.25, syncID: "b",
    )
    #expect(styled.syncRecord.title == "Reader")
    #expect(styled.syncRecord.style == styledRecord.style)
    #expect(BrowserBoost(BrowserSyncBoostEntry(id: "b", record: styled.syncRecord)) == styled, "Nothing is lost")

    let plain = BrowserBoost(host: "example.com", title: "  ")
    #expect(plain.syncRecord.title == nil && plain.syncRecord.style == nil)

    var wild = styled
    wild.textZoom = 10
    wild.colors?.contrast = .nan
    wild.colors?.tint?.secondaryHueOffset = 1000
    let bounded = try #require(wild.syncRecord.style)
    #expect(bounded.textZoom == 4)
    #expect(bounded.colors?.contrast == 1)
    #expect(bounded.colors?.tint?.secondaryHueOffset == 360)
    #expect(wild.syncRecord.isSyncable)

    var long = styled
    long.title = String(repeating: "a", count: BrowserSyncBoostRecord.titleLimit + 1)
    #expect(!long.syncRecord.isSyncable, "A boost over a limit stays on this Mac")
    var outside = styledRecord
    outside.style?.textZoom = 9
    #expect(!outside.isSyncable)
    outside.style = .init(fontFamily: "")
    #expect(!outside.isSyncable)
}

// MARK: - Merge and conflict rules

@Test func boostDeletionsArePermanentAndOlderEventsNeverWin() throws {
    let red = BoostSyncServer.record("example.com", css: "red")
    let blue = BoostSyncServer.record("example.com", css: "blue")
    var baseline = BrowserSyncBoostBaseline()
    try baseline.apply([BoostSyncServer.event(seq: 2, id: "b", record: blue)])
    try baseline.apply([BoostSyncServer.event(seq: 1, id: "b", record: red)])
    #expect(baseline.entries["b"]?.record == blue, "A replayed older event does not win")
    try baseline.apply([BoostSyncServer.event(seq: 3, id: "b", record: nil)])
    try baseline.apply([BoostSyncServer.event(seq: 4, id: "b", record: red)])
    #expect(baseline.entries["b"]?.record == nil, "A tombstone is permanent")
    #expect(baseline.tombstones.entries.keys.sorted() == ["b"])
    #expect(throws: BrowserSyncOutboxError.self) {
        try baseline.apply([.init(
            serverSeq: 9, deviceID: nil, entityType: "boost", entityID: "c", op: "upsert",
            data: .boost(.init(id: "c", host: nil, isEnabled: nil, css: nil, javaScript: nil, zappedSelectors: nil)),
            createdAt: "2026-11-19T00:00:00Z",
        )])
    }
}

@Test func everyBoostOfAHostShowsAndQueuedWritesOverlayTheServer() throws {
    var baseline = BrowserSyncBoostBaseline()
    try baseline.apply([
        BoostSyncServer.event(seq: 1, id: "a", record: BoostSyncServer.record("example.com", css: "a")),
        BoostSyncServer.event(seq: 2, id: "b", record: BoostSyncServer.record("example.com", css: "b")),
        BoostSyncServer.event(seq: 3, id: "c", record: BoostSyncServer.record("other.org", css: "c")),
        BoostSyncServer.event(seq: 4, id: "gone", record: nil),
    ])
    let server = BrowserSyncBoostState(baseline: baseline, pending: [])
    #expect(server.entries.map(\.id) == ["a", "b", "c"], "Two boosts for one host both show, by host, then identity")
    #expect(server.liveIDs(forHost: "example.com") == ["a", "b"])

    let queued = BrowserSyncBoostState(baseline: baseline, pending: [
        .boosts(.init(id: UUID().uuidString, operations: [
            .upsert(id: "a", record: BoostSyncServer.record("example.com", css: "edited")),
            .delete(id: "c"),
            .upsert(id: "gone", record: BoostSyncServer.record("gone.org")),
        ])),
    ])
    #expect(queued.entries.map(\.id) == ["a", "b"], "A queued delete leaves the host's other boost")
    #expect(queued.entries.first?.record.css == "edited", "A queued edit is the newest write")
    #expect(queued.deleted == ["c", "gone"], "A queued write never revives a deleted boost")
    #expect(queued.knows("c") && !queued.knows("new"))
}

@Test func enablingSyncUploadsUnknownLocalBoostsBesideTheServersOnes() throws {
    var baseline = BrowserSyncBoostBaseline()
    try baseline.apply([
        BoostSyncServer.event(seq: 1, id: "server", record: BoostSyncServer.record("example.com", css: "server")),
        BoostSyncServer.event(seq: 2, id: "deleted", record: nil),
    ])
    let state = BrowserSyncBoostState(baseline: baseline, pending: [])
    let local = [
        BrowserSyncBoostEntry(id: "mine", record: BoostSyncServer.record("example.com", css: "mine")),
        BrowserSyncBoostEntry(id: "new", record: BoostSyncServer.record("new.org")),
        BrowserSyncBoostEntry(id: "deleted", record: BoostSyncServer.record("deleted.org")),
        BrowserSyncBoostEntry(id: "server", record: BoostSyncServer.record("example.com", css: "server")),
    ]
    // A local boost keeps its own identity beside the server's boost of the same host.
    #expect(state.adoptionOperations(for: local) == [
        .upsert(id: "mine", record: BoostSyncServer.record("example.com", css: "mine")),
        .upsert(id: "new", record: BoostSyncServer.record("new.org")),
    ])
}

// MARK: - The profile store

@Test @MainActor func boostWritesWaitForBoostSyncThenQueueAsVersion6Rows() throws {
    let device = try BoostSyncDevice(server: BoostSyncServer(), name: "a")
    defer { device.close() }
    #expect(try device.store.loadSyncBoostState() == nil)
    #expect(try device.store.enqueueSyncBoosts([.delete(id: "b")]) == false)
    #expect(try device.store.syncPullProtocolVersion(for: device.owner) == 5)

    let local = [BrowserSyncBoostEntry(id: "b", record: BoostSyncServer.record("example.com"))]
    _ = try device.store.completeBoostSyncBootstrap(
        events: device.server.log, cursor: device.server.seq, for: device.owner, localBoosts: local,
    )
    #expect(try device.store.syncPullProtocolVersion(for: device.owner) == 6)
    let queue = try device.store.pendingSyncQueue(for: device.owner)
    #expect(queue.map(\.protocolVersion) == [6])
    guard case .boosts(let adoption) = queue.first else {
        Issue.record("Adoption queues a boost row")
        return
    }
    #expect(adoption.operations == [.upsert(id: "b", record: local[0].record)])
    #expect(try device.store.loadSyncBoostState()?.entries == local, "Queued writes show before the server answers")

    // Rows survive a reopen with their identity and bytes.
    let bytes = try device.outboxBytes()
    let reopened = try BrowserSQLiteSessionStore(databaseURL: device.databaseURL)
    #expect(try reopened.pendingSyncQueue(for: device.owner) == queue)
    #expect(try device.outboxBytes() == bytes)

    // A receipt moves the write into the baseline and drops the row.
    let revision = try reopened.syncBoostRevision(for: device.owner)
    let receipt = BoostSyncServer.event(seq: device.server.seq + 1, id: "b", record: local[0].record)
    _ = try reopened.acknowledgeSyncMutation(
        id: adoption.id, protocolVersion: 6, events: [receipt], for: device.owner,
    )
    #expect(try reopened.pendingSyncQueue(for: device.owner).isEmpty)
    #expect(try reopened.loadSyncBoostState()?.entries == local)
    #expect(try reopened.syncBoostRevision(for: device.owner) > revision)
    #expect(try reopened.loadSnapshotStrict() == device.snapshotBefore, "Boosts never touch Spaces or tabs")
}

@Test @MainActor func aTombstoneSurvivesARebootstrapFromCursorZero() throws {
    let device = try BoostSyncDevice(server: BoostSyncServer(), name: "a")
    defer { device.close() }
    let deletion = BoostSyncServer.event(seq: 10, id: "b", record: nil)
    _ = try device.store.completeBoostSyncBootstrap(
        events: device.server.log + [deletion], cursor: 10, for: device.owner, localBoosts: [],
    )
    // A replacement device replays a history that has not reached this deletion yet.
    let stale = BoostSyncServer.event(seq: 5, id: "b", record: BoostSyncServer.record("example.com"))
    _ = try device.store.completeBoostSyncBootstrap(
        events: device.server.log + [stale], cursor: 10, for: device.owner,
        localBoosts: [.init(id: "b", record: BoostSyncServer.record("example.com"))],
    )
    #expect(try device.store.loadSyncBoostState()?.entries == [])
    #expect(try device.store.pendingSyncQueue(for: device.owner).isEmpty, "A deleted boost is not uploaded again")
}

// MARK: - BoostSyncServer

/// A server that keeps boosts the way the real one does: whole records, the
/// last committed write wins, deletions are permanent, and only v6 readers see boosts.
@MainActor final class BoostSyncServer: BrowserSyncRemoteServing {
    // MARK: Internal

    let baseURL = URL(string: "https://boost-sync.example")!
    private(set) var log = [BrowserSyncEvent]()
    private(set) var seq = 0
    private(set) var live = [String: BrowserSyncBoostRecord]()
    private(set) var deleted = Set<String>()
    private(set) var outcomes = [BrowserSyncBoostOutcome]()
    /// What pulls advertise; dropping 6 acts as a server that stopped carrying boosts.
    var capabilities = [2, 3, 4, 5, 6]

    private var callLog = [(device: String, call: String)]()
    private var boostReaders = Set<String>()

    init() {
        append(.init(
            serverSeq: 0, deviceID: "remote", entityType: "space", entityID: "work", op: "upsert",
            data: .space(.init(
                id: "work", title: "Work", systemImageName: "globe", rank: 0,
                isPinnedSectionCollapsed: false, selectedTabID: nil,
            )), createdAt: "2026-11-19T00:00:00Z",
        ))
    }

    nonisolated static func record(_ host: String, css: String = "a {}") -> BrowserSyncBoostRecord {
        .init(host: host, isEnabled: true, css: css, javaScript: "", zappedSelectors: [])
    }

    nonisolated static func event(seq: Int, id: String, record: BrowserSyncBoostRecord?) -> BrowserSyncEvent {
        let data: BrowserSyncEventData = record.map { .boost(.init(id: id, record: $0)) } ?? .deleted(id: id)
        return .init(
            serverSeq: seq, deviceID: "remote", entityType: "boost", entityID: id,
            op: record == nil ? "delete" : "upsert", data: data, createdAt: "2026-11-19T00:00:00Z",
        )
    }

    func calls(of device: String) -> [String] {
        callLog.filter { $0.device == device }.map(\.call)
    }

    func pull(cursor: Int, authSession: BrowserAuthSession) throws -> BrowserSyncPullResponse {
        try pull(cursor: cursor, protocolVersion: 2, authSession: authSession)
    }

    func pull(cursor: Int, protocolVersion: Int, authSession: BrowserAuthSession) throws -> BrowserSyncPullResponse {
        callLog.append((authSession.deviceID, "pull:\(protocolVersion):\(cursor)"))
        if protocolVersion == 6 {
            guard cursor == 0 || boostReaders.contains(authSession.deviceID) else {
                throw BrowserRemoteSyncError.boostBootstrapRequired
            }
            boostReaders.insert(authSession.deviceID)
        } else {
            boostReaders.remove(authSession.deviceID)
        }
        let events = log.filter { $0.serverSeq > cursor && (protocolVersion == 6 || $0.entityType != "boost") }
        return .init(
            cursor: events.last?.serverSeq ?? cursor, events: events,
            protocolVersion: protocolVersion == 2 ? 2 : protocolVersion, supportedPushVersions: capabilities,
        )
    }

    func push(mutation: BrowserSyncMutation, authSession _: BrowserAuthSession) throws -> BrowserSyncPushResponse {
        Issue.record("Boost tests write no tabs: \(mutation.id)")
        throw BrowserRemoteSyncError.unsupportedSyncProtocol
    }

    func push(
        mutation: BrowserSyncSemanticMutation, authSession _: BrowserAuthSession,
    ) throws -> BrowserSyncSemanticPushResponse {
        Issue.record("Boost tests write no tabs: \(mutation.id)")
        throw BrowserRemoteSyncError.unsupportedSyncProtocol
    }

    func push(
        mutation: BrowserSyncBoostMutation, authSession: BrowserAuthSession,
    ) -> BrowserSyncBoostPushResponse {
        callLog.append((authSession.deviceID, "push:6"))
        var events = [BrowserSyncEvent]()
        var results = [BrowserSyncBoostOutcome]()
        for (index, operation) in mutation.operations.enumerated() {
            let id = operation.entityID
            let tombstone = log.last { $0.entityID == id && $0.op == "delete" }
            switch operation {
            case .upsert(_, let record):
                if let tombstone {
                    events.append(tombstone)
                    results.append(.init(operationIndex: index, status: .rejected, reason: "deleted"))
                } else {
                    live[id] = record
                    events.append(append(Self.event(seq: 0, id: id, record: record)))
                    results.append(.init(operationIndex: index, status: .applied, reason: nil))
                }
            case .delete:
                if let tombstone {
                    events.append(tombstone)
                    results.append(.init(operationIndex: index, status: .deleted, reason: nil))
                } else {
                    live[id] = nil
                    deleted.insert(id)
                    events.append(append(Self.event(seq: 0, id: id, record: nil)))
                    results.append(.init(operationIndex: index, status: .applied, reason: nil))
                }
            }
        }
        outcomes += results
        return .init(protocolVersion: 6, mutationID: mutation.id, cursor: seq, events: events, outcomes: results)
    }

    // MARK: Private

    @discardableResult private func append(_ event: BrowserSyncEvent) -> BrowserSyncEvent {
        seq += 1
        let stored = BrowserSyncEvent(
            serverSeq: seq, deviceID: event.deviceID, entityType: event.entityType, entityID: event.entityID,
            op: event.op, data: event.data, createdAt: event.createdAt,
        )
        log.append(stored)
        return stored
    }
}

// MARK: - BoostSyncDevice

/// One device's profile store, already at protocol 5 for its account.
@MainActor final class BoostSyncDevice {
    let server: BoostSyncServer
    let directory: URL
    let databaseURL: URL
    let store: BrowserSQLiteSessionStore
    let owner: BrowserSyncOwner
    let snapshotBefore: BrowserTabSessionSnapshot?

    init(server: BoostSyncServer, name: String) throws {
        self.server = server
        self.directory = FileManager.default.temporaryDirectory.appendingPathComponent("BoostSync-\(name)-\(UUID())")
        self.databaseURL = directory.appendingPathComponent("Profile.sqlite")
        self.store = try BrowserSQLiteSessionStore(databaseURL: databaseURL)
        self.owner = .init(baseURL: server.baseURL, userID: "owner")
        try store.bindSyncOwner(owner)
        let history = server.log.filter { $0.entityType != "boost" }
        let cursor = history.last?.serverSeq ?? 0
        _ = try store.completeFolderSyncBootstrap(events: history, cursor: cursor, for: owner)
        self.snapshotBefore = try store.completeExpirySyncBootstrap(events: history, cursor: cursor, for: owner)
    }

    func close() {
        try? FileManager.default.removeItem(at: directory)
    }

    func outboxBytes() throws -> [Data] {
        try DatabaseQueue(path: databaseURL.path).read { db in
            try Data.fetchAll(db, sql: "SELECT payload FROM browser_sync_outbox ORDER BY position")
        }
    }
}
