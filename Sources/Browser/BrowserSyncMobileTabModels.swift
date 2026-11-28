// BrowserSyncMobileTabModels.swift

import Foundation

// MARK: - BrowserSyncMobileTabRecord

/// A tab of the account's phones and tablets. Mobile tabs are their own list,
/// apart from Spaces: every mobile device shows the same tabs, and computers
/// only read them. Identity lives beside the record, and a deleted identity
/// never comes back.
struct BrowserSyncMobileTabRecord: Codable, Equatable {
    // MARK: Private

    private enum CodingKeys: String, CodingKey {
        case urlString, title, createdAt, lastActivityAt
    }

    /// Limits in UTF-16 code units, as the server counts them.
    static let urlLimit = 8192
    static let titleLimit = 1024

    var urlString: String
    /// The page's title; nil until the page reports one.
    var title: String?
    var createdAt: Date
    /// The last time a device showed the tab. The server keeps the latest it hears of.
    var lastActivityAt: Date?

    /// A blank tab stays on its device until it opens a page (`sync::mobile_tabs`).
    var isSyncable: Bool { coreSyncMobileTabRecordIsSyncable(record: core) }

    init(urlString: String, title: String? = nil, createdAt: Date, lastActivityAt: Date? = nil) {
        self.urlString = urlString
        self.title = title
        self.createdAt = Self.wholeSecond(createdAt)
        self.lastActivityAt = lastActivityAt.map(Self.wholeSecond)
    }

    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        self.urlString = try values.decode(String.self, forKey: .urlString)
        self.title = try values.decodeIfPresent(String.self, forKey: .title)
        guard let created = try Self.date(values.decode(String.self, forKey: .createdAt)) else {
            throw BrowserSyncMobileTabError.invalidOperation
        }
        self.createdAt = created
        self.lastActivityAt = try values.decodeIfPresent(String.self, forKey: .lastActivityAt).flatMap(Self.date)
    }

    /// Dates go out in whole seconds, UTC.
    static func string(_ date: Date) -> String {
        coreSyncMobileTabDateString(date: date.timeIntervalSinceReferenceDate)
    }

    /// Reads the server's fractional seconds as well as whole seconds, as `ISO8601DateFormatter` reads them
    /// (`sync::mobile_tabs`).
    static func date(_ text: String) -> Date? {
        coreSyncMobileTabDate(text: text).map(Date.init(timeIntervalSinceReferenceDate:))
    }

    static func latest(_ lhs: Date?, _ rhs: Date?) -> Date? {
        switch (lhs, rhs) {
        case (let left?, let right?): max(left, right)
        case (let left?, nil): left
        case (nil, let right): right
        }
    }

    private static func wholeSecond(_ date: Date) -> Date {
        let seconds = date.timeIntervalSince1970
        return seconds.isFinite ? Date(timeIntervalSince1970: seconds.rounded(.down)) : date
    }

    func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        try values.encode(urlString, forKey: .urlString)
        try values.encodeIfPresent(title, forKey: .title)
        try values.encode(Self.string(createdAt), forKey: .createdAt)
        try values.encodeIfPresent(lastActivityAt.map(Self.string), forKey: .lastActivityAt)
    }
}

// MARK: - BrowserSyncMobileTabEntry

struct BrowserSyncMobileTabEntry: Codable, Equatable {
    let id: String
    var record: BrowserSyncMobileTabRecord
}

// MARK: - BrowserSyncMobileTabOperation

/// An upsert replaces the whole tab, except that activity only moves forward.
/// A delete is permanent.
enum BrowserSyncMobileTabOperation: Codable, Equatable {
    case upsert(id: String, record: BrowserSyncMobileTabRecord)
    case delete(id: String)

    // MARK: Private

    private enum CodingKeys: String, CodingKey {
        case kind, entityType, entityID, data
    }

    // MARK: Internal

    static let entityType = "mobileTab"

    var entityID: String {
        switch self {
        case .delete(let id),
             .upsert(let id, _): id
        }
    }

    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        guard try values.decode(String.self, forKey: .entityType) == Self.entityType else {
            throw BrowserSyncMobileTabError.invalidOperation
        }
        let id = try values.decode(String.self, forKey: .entityID)
        switch try values.decode(String.self, forKey: .kind) {
        case "upsert": self = try .upsert(
                id: id, record: values.decode(BrowserSyncMobileTabRecord.self, forKey: .data),
            )
        case "delete": self = .delete(id: id)
        default: throw BrowserSyncMobileTabError.invalidOperation
        }
        try validate()
    }

    func validate() throws {
        guard coreSyncMobileTabOperationIsValid(operation: core) else {
            throw BrowserSyncMobileTabError.invalidOperation
        }
    }

    func encode(to encoder: any Encoder) throws {
        try validate()
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .upsert(let id, let record):
            try values.encode("upsert", forKey: .kind)
            try values.encode(Self.entityType, forKey: .entityType)
            try values.encode(id, forKey: .entityID)
            try values.encode(record, forKey: .data)
        case .delete(let id):
            try values.encode("delete", forKey: .kind)
            try values.encode(Self.entityType, forKey: .entityType)
            try values.encode(id, forKey: .entityID)
        }
    }
}

// MARK: - BrowserSyncMobileTabMutation

struct BrowserSyncMobileTabMutation: Codable, Equatable {
    let id: String
    let operations: [BrowserSyncMobileTabOperation]

    func validate() throws {
        switch coreSyncMobileTabMutationCheck(id: id, operations: operations.map(\.core)) {
        case .valid: return
        case .invalidIdentity: throw BrowserSyncQueueError.invalidMutationIdentity
        case .invalidContent: throw BrowserSyncMobileTabError.invalidOperation
        }
    }
}

// MARK: - BrowserSyncMobileTabError

enum BrowserSyncMobileTabError: Error, Equatable {
    case invalidOperation
}

// MARK: - BrowserSyncMobileTabPushRequest

struct BrowserSyncMobileTabPushRequest: Encodable {
    let protocolVersion = 7
    let mutationID: String
    let deviceID: String
    let operations: [BrowserSyncMobileTabOperation]
}

// MARK: - BrowserSyncMobileTabPushResponse

struct BrowserSyncMobileTabPushResponse: Codable, Equatable {
    let protocolVersion: Int
    let mutationID: String
    let cursor: Int
    let events: [BrowserSyncEvent]
    let outcomes: [BrowserSyncBoostOutcome]

    /// A receipt for another mutation, or one that carries other entities,
    /// must not consume a queue row.
    func validate(for mutation: BrowserSyncMobileTabMutation) throws {
        try mutation.validate()
        guard protocolVersion == 7, mutationID == mutation.id, cursor >= 0,
              outcomes.count == mutation.operations.count,
              Set(outcomes.map(\.operationIndex)) == Set(mutation.operations.indices)
        else { throw BrowserRemoteSyncError.invalidMutationReceipt }
        let requestedIDs = Set(mutation.operations.map(\.entityID))
        for event in events {
            guard event.entityType == BrowserSyncMobileTabOperation.entityType,
                  requestedIDs.contains(event.entityID), event.serverSeq > 0, event.serverSeq <= cursor
            else { throw BrowserRemoteSyncError.invalidMutationReceipt }
        }
    }
}

// MARK: - BrowserSyncEventMobileTabData

struct BrowserSyncEventMobileTabData: Codable, Equatable {
    let id: String
    let urlString: String?
    let title: String?
    let createdAt: String?
    let lastActivityAt: String?

    var record: BrowserSyncMobileTabRecord? {
        coreSyncMobileTabEventRecord(data: .init(
            id: id, urlString: urlString, title: title, createdAt: createdAt, lastActivityAt: lastActivityAt,
        )).map(BrowserSyncMobileTabRecord.init)
    }

    init(id: String, urlString: String?, title: String?, createdAt: String?, lastActivityAt: String?) {
        self.id = id
        self.urlString = urlString
        self.title = title
        self.createdAt = createdAt
        self.lastActivityAt = lastActivityAt
    }

    init(id: String, record: BrowserSyncMobileTabRecord) {
        self.init(
            id: id, urlString: record.urlString, title: record.title,
            createdAt: BrowserSyncMobileTabRecord.string(record.createdAt),
            lastActivityAt: record.lastActivityAt.map(BrowserSyncMobileTabRecord.string),
        )
    }
}

// MARK: - BrowserSyncMobileTabBaseline

/// The server's mobile tabs as this device last read them. Deletions stay forever.
struct BrowserSyncMobileTabBaseline: Codable, Equatable {
    struct Entry: Codable, Equatable {
        let serverSeq: Int
        /// Nil once deleted.
        let record: BrowserSyncMobileTabRecord?
    }

    var entries = [String: Entry]()

    /// Keeps only the deletions, for a rebuild from cursor zero.
    var tombstones: Self {
        Self(entries: entries.filter { $0.value.record == nil })
    }

    /// Applies mobile tab events in sequence order; a tombstone is permanent (`sync::mobile_tabs`).
    mutating func apply(_ events: [BrowserSyncEvent]) throws {
        do {
            self = try .init(coreSyncMobileTabBaselineApply(baseline: core, events: events.map(\.core)))
        } catch is CoreSyncError {
            throw BrowserSyncOutboxError.invalidEvent
        }
    }
}

// MARK: - BrowserSyncMobileTabState

/// The server's mobile tabs with this device's queued writes on top: what the
/// device shows once those writes are accepted.
struct BrowserSyncMobileTabState: Equatable {
    var live = [String: BrowserSyncMobileTabRecord]()
    var deleted = Set<String>()

    /// Live tabs, the oldest first.
    var entries: [BrowserSyncMobileTabEntry] {
        coreSyncMobileTabEntries(state: core).map(BrowserSyncMobileTabEntry.init)
    }

    init(live: [String: BrowserSyncMobileTabRecord], deleted: Set<String>) {
        self.live = live
        self.deleted = deleted
    }

    /// The server's mobile tabs with the queued writes applied in order; activity only moves forward.
    init(baseline: BrowserSyncMobileTabBaseline, pending: [BrowserSyncQueuedMutation]) {
        self.init(coreSyncMobileTabState(baseline: baseline.core, pending: pending.map(\.core)))
    }

    func knows(_ id: String) -> Bool {
        live[id] != nil || deleted.contains(id)
    }

    /// Uploads local tabs the server has not seen, when mobile tab sync starts.
    func adoptionOperations(for local: [BrowserSyncMobileTabEntry]) -> [BrowserSyncMobileTabOperation] {
        coreSyncMobileTabAdoptionOperations(state: core, local: local.map(\.core))
            .map(BrowserSyncMobileTabOperation.init)
    }
}

// MARK: - BrowserSyncMobileTabApplying

/// Shows synced mobile tabs: a phone or tablet keeps them as its tabs, a
/// computer lists them.
@MainActor protocol BrowserSyncMobileTabApplying: AnyObject {
    /// This device's mobile tabs, for the first upload when mobile tab sync starts.
    func localSyncMobileTabs() -> [BrowserSyncMobileTabEntry]
    /// The synced mobile tabs changed.
    func syncMobileTabsDidChange()
}
