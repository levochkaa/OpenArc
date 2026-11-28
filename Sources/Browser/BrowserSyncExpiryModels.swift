// BrowserSyncExpiryModels.swift

import Foundation

// MARK: - BrowserSyncExpiryOperation

/// Conditional intent only. It never carries a client cutoff or archive content.
struct BrowserSyncExpiryOperation: Codable, Equatable {
    // MARK: Private

    private enum CodingKeys: String, CodingKey {
        case kind, entityType, entityID, expectedServerSeq, inactiveForSeconds
    }

    // MARK: Internal

    let entityID: String
    let expectedServerSeq: Int
    let inactiveForSeconds: Int

    init(id: String, expectedServerSeq: Int, inactiveForSeconds: Int) {
        self.entityID = id
        self.expectedServerSeq = expectedServerSeq
        self.inactiveForSeconds = inactiveForSeconds
    }

    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        guard try values.decode(String.self, forKey: .kind) == "expire",
              try values.decode(String.self, forKey: .entityType) == "tab"
        else { throw BrowserSyncExpiryError.invalidOperation }
        self.entityID = try values.decode(String.self, forKey: .entityID)
        self.expectedServerSeq = try values.decode(Int.self, forKey: .expectedServerSeq)
        self.inactiveForSeconds = try values.decode(Int.self, forKey: .inactiveForSeconds)
        try validate()
    }

    func validate() throws {
        guard coreSyncExpiryOperationIsValid(operation: core) else { throw BrowserSyncExpiryError.invalidOperation }
    }

    func encode(to encoder: any Encoder) throws {
        try validate()
        var values = encoder.container(keyedBy: CodingKeys.self)
        try values.encode("expire", forKey: .kind)
        try values.encode("tab", forKey: .entityType)
        try values.encode(entityID, forKey: .entityID)
        try values.encode(expectedServerSeq, forKey: .expectedServerSeq)
        try values.encode(inactiveForSeconds, forKey: .inactiveForSeconds)
    }
}

// MARK: - BrowserSyncExpiryMutation

struct BrowserSyncExpiryMutation: Codable, Equatable {
    let id: String
    let operations: [BrowserSyncExpiryOperation]

    func validate() throws {
        switch coreSyncExpiryMutationCheck(id: id, operations: operations.map(\.core)) {
        case .valid: return
        case .invalidIdentity: throw BrowserSyncQueueError.invalidMutationIdentity
        case .invalidContent: throw BrowserSyncExpiryError.invalidOperation
        }
    }
}

// MARK: - BrowserSyncExpiryError

enum BrowserSyncExpiryError: Error, Equatable {
    case invalidOperation
    case candidatesChanged
}

// MARK: - BrowserSyncExpirySchedulingState

struct BrowserSyncExpirySchedulingState: Equatable {
    let inactiveForSeconds: Int?
    let protectedTabIDs: Set<String>
}

// MARK: - BrowserSyncExpiryScheduling

@MainActor protocol BrowserSyncExpiryScheduling: AnyObject {
    func expirySchedulingState() -> BrowserSyncExpirySchedulingState?
    /// True includes a successful no-op. False blocks this pass on failed storage
    /// or incomplete hydration; any emitted activity must be ACKed before expiry.
    func refreshExpiryActivity() -> Bool
}

// MARK: - BrowserSyncExpiryCandidateBatch

struct BrowserSyncExpiryCandidateBatch {
    let baseline: Data
    let operations: [BrowserSyncExpiryOperation]
}

// MARK: - BrowserAutomaticArchivalSettingsError

enum BrowserAutomaticArchivalSettingsError: Error {
    case invalidValue
}

// MARK: - BrowserSyncExpiryPushRequest

struct BrowserSyncExpiryPushRequest: Encodable {
    let protocolVersion = 5
    let mutationID: String
    let deviceID: String
    let operations: [BrowserSyncExpiryOperation]
}

// MARK: - BrowserSyncExpiryOutcome

struct BrowserSyncExpiryOutcome: Codable, Equatable {
    enum Status: String, Codable { case applied, deleted, rejected }
    enum Reason: String, Codable {
        case missing
        case stateChanged = "state_changed"
        case notTemporary = "not_temporary"
        case activityUnknown = "activity_unknown"
        case notExpired = "not_expired"
        case responseLimit = "response_limit"
    }

    let operationIndex: Int
    let status: Status
    let reason: Reason?
}

// MARK: - BrowserSyncExpiryPushResponse

struct BrowserSyncExpiryPushResponse: Codable, Equatable {
    let protocolVersion: Int
    let mutationID: String
    let cursor: Int
    let events: [BrowserSyncEvent]
    let outcomes: [BrowserSyncExpiryOutcome]

    /// Validate at both transport and coordinator boundaries; injected transports
    /// must not bypass the receipt contract and consume an unrelated queue row.
    func validate(for mutation: BrowserSyncExpiryMutation) throws {
        try mutation.validate()
        try checkSyncReceipt(.expiry(mutation), core)
    }
}
