// BrowserSyncOwner.swift

import Foundation

// MARK: - BrowserSyncOwner

/// The durable account that owns a profile's synchronized data. Credentials and
/// device registrations can change without changing this identity.
struct BrowserSyncOwner: Codable, Equatable {
    // MARK: Private

    private enum CodingKeys: String, CodingKey {
        case baseURL
        case userID
    }

    // MARK: Internal

    let baseURL: URL
    let userID: String

    init(baseURL: URL, userID: String) {
        self.baseURL = Self.normalized(baseURL)
        self.userID = userID
    }

    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        try self.init(
            baseURL: values.decode(URL.self, forKey: .baseURL),
            userID: values.decode(String.self, forKey: .userID),
        )
    }

    /// The scheme and host in lower case, without a default port, trailing slashes or a fragment
    /// (`web::owner`).
    private static func normalized(_ url: URL) -> URL {
        coreSyncOwnerBaseUrl(text: url.absoluteURL.absoluteString).flatMap(URL.init(string:)) ?? url.absoluteURL
    }
}

// MARK: - BrowserSyncStoreError

enum BrowserSyncStoreError: Error, Equatable {
    case ownerNotBound
    case ownerMismatch
    case invalidCursor
    case invalidStoredOwner
    case authenticationRequired
    case invalidAuthenticationState
}
