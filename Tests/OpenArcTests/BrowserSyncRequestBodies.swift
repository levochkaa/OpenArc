// BrowserSyncRequestBodies.swift

import Foundation

// The push request bodies of each protocol version, for tests that read what the core writes or feed a fake
// server. The app sends the bodies the Rust core writes (`sync::wire`).

// MARK: - BrowserSyncPushRequest

struct BrowserSyncPushRequest: Encodable {
    let protocolVersion = 2
    let mutationID: String
    let deviceID: String
    let changes: [BrowserSyncChange]
}

// MARK: - BrowserSyncSemanticPushRequest

struct BrowserSyncSemanticPushRequest: Codable, Equatable {
    // MARK: Private

    private enum CodingKeys: String, CodingKey { case protocolVersion, mutationID, deviceID, operations }

    // MARK: Internal

    let protocolVersion: Int
    let mutationID: String
    let deviceID: String
    let operations: [BrowserSyncSemanticOperation]

    init(mutationID: String, deviceID: String, operations: [BrowserSyncSemanticOperation]) {
        self.protocolVersion = 3
        self.mutationID = mutationID
        self.deviceID = deviceID
        self.operations = operations
    }

    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        self.protocolVersion = try values.decode(Int.self, forKey: .protocolVersion)
        guard protocolVersion == 3 else {
            throw DecodingError.dataCorruptedError(
                forKey: .protocolVersion,
                in: values,
                debugDescription: "Expected semantic protocol version 3",
            )
        }
        self.mutationID = try values.decode(String.self, forKey: .mutationID)
        self.deviceID = try values.decode(String.self, forKey: .deviceID)
        self.operations = try values.decode([BrowserSyncSemanticOperation].self, forKey: .operations)
    }
}

// MARK: - BrowserSyncFolderPushRequest

struct BrowserSyncFolderPushRequest: Codable, Equatable {
    // MARK: Private

    private enum CodingKeys: String, CodingKey { case protocolVersion, mutationID, deviceID, operations }

    // MARK: Internal

    let protocolVersion: Int
    let mutationID: String
    let deviceID: String
    let operations: [BrowserSyncFolderOperation]

    init(mutationID: String, deviceID: String, operations: [BrowserSyncFolderOperation]) {
        self.protocolVersion = 4
        self.mutationID = mutationID
        self.deviceID = deviceID
        self.operations = operations
    }

    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        self.protocolVersion = try values.decode(Int.self, forKey: .protocolVersion)
        guard protocolVersion == 4 else {
            throw DecodingError.dataCorruptedError(
                forKey: .protocolVersion,
                in: values,
                debugDescription: "Expected protocol version 4",
            )
        }
        self.mutationID = try values.decode(String.self, forKey: .mutationID)
        self.deviceID = try values.decode(String.self, forKey: .deviceID)
        self.operations = try values.decode([BrowserSyncFolderOperation].self, forKey: .operations)
    }
}

// MARK: - BrowserSyncBoostPushRequest

struct BrowserSyncBoostPushRequest: Encodable {
    let protocolVersion = 6
    let mutationID: String
    let deviceID: String
    let operations: [BrowserSyncBoostOperation]
}

// MARK: - BrowserSyncExpiryPushRequest

struct BrowserSyncExpiryPushRequest: Encodable {
    let protocolVersion = 5
    let mutationID: String
    let deviceID: String
    let operations: [BrowserSyncExpiryOperation]
}
