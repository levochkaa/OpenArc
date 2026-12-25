// BrowserRemoteSyncClient.swift

import CoreGraphics
import Foundation
import HTTPTypes
import OpenAPIRuntime
import OpenAPIURLSession
import OSLog
import Security

// MARK: - BrowserRemoteSyncClient

final class BrowserRemoteSyncClient: @unchecked Sendable {
    // MARK: Private

    private let configuration: BrowserSyncConfiguration
    private let session: URLSession
    private let openAPITransport: URLSessionTransport
    /// Keeps the signed-in device's access token current; set once by its account store.
    private let renewer = BrowserMutex<BrowserAuthSessionRenewer?>(nil)

    // MARK: Internal

    var baseURL: URL { configuration.baseURL }

    init(configuration: BrowserSyncConfiguration, session: URLSession = .shared) {
        self.configuration = configuration
        self.session = session
        self.openAPITransport = URLSessionTransport(configuration: .init(session: session))
    }

    static func changes(
        from previousSnapshot: BrowserTabSessionSnapshot?,
        to snapshot: BrowserTabSessionSnapshot,
    ) -> [BrowserSyncChange] {
        BrowserSyncOutboxProjection.changes(from: previousSnapshot, to: snapshot)
    }

    /// A session response, or the server's error mapped for sign-in.
    private static func authSession(
        _ body: Components.Schemas.AuthSessionResponse,
        serverURL: URL,
    ) -> BrowserAuthSession {
        BrowserAuthSession(
            accessToken: body.accessToken,
            userID: body.user.id,
            userEmail: body.user.email,
            deviceID: body.device.id,
            serverURL: serverURL,
            refreshToken: body.refreshToken,
        )
    }

    private static func isUnauthorized(_ error: Error) -> Bool {
        switch error {
        case BrowserAccountDeletionError.signInRequired,
             BrowserRemoteSyncError.unauthorized,
             BrowserShareError.signedOut: true
        default: false
        }
    }

    private static func signInError(
        statusCode: Int,
        body: Components.Responses._Error.Body,
        rejectedCode: BrowserAccountSignInError,
    ) -> BrowserAccountSignInError {
        switch statusCode {
        case 401: rejectedCode
        case 404,
             501,
             503: .notConfigured
        case 429: .tooManyRequests
        default:
            switch body {
            case .json(let error): .server(statusCode: statusCode, message: error.message)
            }
        }
    }

    /// The core's wire errors as the decoding errors `JSONDecoder` threw.
    private static func decoded<T>(_ body: () throws -> T) throws -> T {
        do {
            return try body()
        } catch let error as CoreSyncWireError {
            throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: error.localizedDescription))
        }
    }

    private static func signInMethods(_ body: Components.Schemas.AccountIdentitiesResponse) -> BrowserSignInMethods {
        BrowserSignInMethods(email: body.email, linked: body.identities.compactMap { identity in
            BrowserAccountProvider(rawValue: identity.provider).map {
                .init(provider: $0, email: identity.email, canUnlink: identity.canUnlink)
            }
        })
    }

    /// `conflict` is what 409 means for the request.
    private static func identityError(
        statusCode: Int,
        body: Components.Responses._Error.Body,
        conflict: BrowserAccountSignInError,
    ) -> Error {
        switch statusCode {
        // `authorized` renews the token once for it.
        case 401: BrowserRemoteSyncError.unauthorized
        case 409: conflict
        case 410: BrowserAccountSignInError.signInExpired
        default: signInError(statusCode: statusCode, body: body, rejectedCode: .signInExpired)
        }
    }

    /// The account store's keychain session renews through this client from now on.
    @MainActor func attachSessionRenewal(
        store: any BrowserSyncAuthSessionStoring,
        didRenew: @escaping @MainActor (BrowserAuthSession) -> Void,
    ) {
        let renewer = BrowserAuthSessionRenewer(store: store, didRenew: didRenew) { [weak self] session in
            guard let self else { throw BrowserSyncAccountError.unavailable }
            return try await refreshSession(session)
        }
        self.renewer.withLock { $0 = renewer }
    }

    /// A new access token and refresh token for the session's device. A session
    /// from before refresh tokens sends its access token, which gets the first one.
    func refreshSession(_ authSession: BrowserAuthSession) async throws -> BrowserAuthSession {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        let request: Components.Schemas.AuthRefreshRequest =
            if let refreshToken = authSession.refreshToken {
                .init(refreshToken: refreshToken)
            } else {
                .init(accessToken: authSession.accessToken, deviceID: authSession.deviceID)
            }
        switch try await openAPIClient(accessToken: nil).refreshSession(.init(body: .json(request))) {
        case .created(let response):
            switch response.body {
            case .json(let body):
                let renewed = Self.authSession(body, serverURL: configuration.baseURL)
                guard renewed.isSameSession(as: authSession)
                else { throw BrowserRemoteSyncError.unexpectedOpenAPIResponse }
                return renewed
            }
        case .default(let statusCode, let response):
            if statusCode == 401 { throw BrowserSyncAccountError.signInRequired }
            switch response.body {
            case .json(let error): throw BrowserAccountSignInError.server(
                    statusCode: statusCode,
                    message: error.message,
                )
            }
        }
    }

    func authenticateWithApple(
        identityToken: String,
        deviceName: String,
        devicePlatform: String,
    ) async throws -> BrowserAuthSession {
        try await authenticateWithApple(
            identityToken: identityToken, authorizationCode: nil, deviceName: deviceName,
            devicePlatform: devicePlatform,
        )
    }

    func authenticateWithApple(
        identityToken: String,
        authorizationCode: String?,
        deviceName: String,
        devicePlatform: String,
    ) async throws -> BrowserAuthSession {
        let output = try await openAPIClient(accessToken: nil).authenticateWithApple(.init(body: .json(.init(
            identityToken: identityToken,
            authorizationCode: authorizationCode,
            deviceName: deviceName,
            devicePlatform: devicePlatform,
            issueRefreshToken: true,
        ))))
        switch output {
        // The server has always answered 201 Created.
        case .created(let response):
            switch response.body {
            case .json(let body): return Self.authSession(body, serverURL: configuration.baseURL)
            }
        case .default(let statusCode, let response):
            throw Self.signInError(statusCode: statusCode, body: response.body, rejectedCode: .signInExpired)
        }
    }

    /// 204 also when the account was already deleted, so a retry after a lost
    /// reply succeeds.
    func deleteAccount(authSession: BrowserAuthSession) async throws {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        try await authorized(authSession) { try await deleteAccount(accessToken: $0.accessToken) }
    }

    /// The ways to sign in to the account; nil from a server without the route.
    func signInMethods(authSession: BrowserAuthSession) async throws -> BrowserSignInMethods? {
        try await identities(authSession) { client in
            switch try await client.listAccountIdentities() {
            case .ok(let response):
                switch response.body {
                case .json(let body): Self.signInMethods(body)
                }
            case .default(404, _): nil
            case .default(let statusCode, let response):
                throw Self.identityError(statusCode: statusCode, body: response.body, conflict: .providerFailed)
            }
        }
    }

    func linkWebSignIn(
        code: String,
        codeVerifier: String,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSignInMethods {
        try await identities(authSession) { client in
            switch try await client.linkAccountIdentity(.init(body: .json(.init(
                code: code, codeVerifier: codeVerifier,
            )))) {
            case .created(let response):
                switch response.body {
                case .json(let body): Self.signInMethods(body)
                }
            case .default(let statusCode, let response):
                throw Self.identityError(statusCode: statusCode, body: response.body, conflict: .methodTaken)
            }
        }
    }

    func linkApple(
        _ credential: BrowserAppleCredential,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSignInMethods {
        try await identities(authSession) { client in
            switch try await client.linkAppleAccountIdentity(.init(body: .json(.init(
                identityToken: credential.identityToken, authorizationCode: credential.authorizationCode,
            )))) {
            case .created(let response):
                switch response.body {
                case .json(let body): Self.signInMethods(body)
                }
            case .default(let statusCode, let response):
                throw Self.identityError(statusCode: statusCode, body: response.body, conflict: .methodTaken)
            }
        }
    }

    func unlink(
        _ provider: BrowserAccountProvider,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSignInMethods {
        guard let path = Operations.unlinkAccountIdentity.Input.Path.providerPayload(rawValue: provider.rawValue)
        else { throw BrowserAccountSignInError.notConfigured }
        return try await identities(authSession) { client in
            switch try await client.unlinkAccountIdentity(.init(path: .init(provider: path))) {
            case .ok(let response):
                switch response.body {
                case .json(let body): Self.signInMethods(body)
                }
            case .default(let statusCode, let response):
                throw Self.identityError(statusCode: statusCode, body: response.body, conflict: .lastMethod)
            }
        }
    }

    /// The sign-in methods the server is configured for, in its order.
    func signInProviders() async throws -> [BrowserAccountProvider] {
        switch try await openAPIClient(accessToken: nil).listAuthProviders() {
        case .ok(let response):
            switch response.body {
            case .json(let body): body.providers.compactMap(BrowserAccountProvider.init(rawValue:))
            }
        case .default(let statusCode, let response):
            throw Self.signInError(statusCode: statusCode, body: response.body, rejectedCode: .signInExpired)
        }
    }

    func exchangeWebSignIn(
        code: String,
        codeVerifier: String,
        deviceName: String,
        devicePlatform: String,
    ) async throws -> BrowserAuthSession {
        let output = try await openAPIClient(accessToken: nil).exchangeWebSignIn(.init(body: .json(.init(
            code: code,
            codeVerifier: codeVerifier,
            deviceName: deviceName,
            devicePlatform: devicePlatform,
            issueRefreshToken: true,
        ))))
        switch output {
        case .created(let response):
            switch response.body {
            case .json(let body): return Self.authSession(body, serverURL: configuration.baseURL)
            }
        case .default(let statusCode, let response):
            throw Self.signInError(statusCode: statusCode, body: response.body, rejectedCode: .signInExpired)
        }
    }

    func startEmailSignIn(email: String) async throws -> BrowserEmailSignInCode {
        switch try await openAPIClient(accessToken: nil).startEmailSignIn(.init(body: .json(.init(email: email)))) {
        case .accepted(let response):
            switch response.body {
            case .json(let body): BrowserEmailSignInCode(expiresIn: body.expiresIn, resendIn: body.resendIn)
            }
        case .default(let statusCode, let response):
            throw Self.signInError(statusCode: statusCode, body: response.body, rejectedCode: .invalidEmail)
        }
    }

    func verifyEmailSignIn(
        email: String,
        code: String,
        deviceName: String,
        devicePlatform: String,
    ) async throws -> BrowserAuthSession {
        let output = try await openAPIClient(accessToken: nil).verifyEmailSignIn(.init(body: .json(.init(
            email: email,
            code: code,
            deviceName: deviceName,
            devicePlatform: devicePlatform,
            issueRefreshToken: true,
        ))))
        switch output {
        case .created(let response):
            switch response.body {
            case .json(let body): return Self.authSession(body, serverURL: configuration.baseURL)
            }
        case .default(let statusCode, let response):
            throw Self.signInError(statusCode: statusCode, body: response.body, rejectedCode: .invalidCode)
        }
    }

    func push(
        mutation: BrowserSyncMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncPushResponse {
        try await .init(push(.legacy(mutation), authSession: authSession))
    }

    func pull(cursor: Int, authSession: BrowserAuthSession) async throws -> BrowserSyncPullResponse {
        try await pull(cursor: cursor, protocolVersion: 2, authSession: authSession)
    }

    func pull(
        cursor: Int,
        protocolVersion: Int,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncPullResponse {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        guard [2, 4, 5, 6, 7].contains(protocolVersion) else { throw BrowserRemoteSyncError.unsupportedSyncProtocol }
        let body = coreSyncPullBody(
            deviceId: authSession.deviceID, cursor: Int64(cursor), limit: 500, protocolVersion: Int64(protocolVersion),
        )
        let data = try await authorized(authSession) {
            try await exchange(path: "/v1/sync/pull", body: body, accessToken: $0.accessToken)
        }
        return try Self.decoded { try BrowserSyncPullResponse(coreSyncDecodePullResponse(body: data)) }
    }

    func push(
        mutation: BrowserSyncSemanticMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncSemanticPushResponse {
        try await .init(push(.semantic(mutation), authSession: authSession))
    }

    func push(
        mutation: BrowserSyncFolderMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncFolderPushResponse {
        try await .init(push(.folders(mutation), authSession: authSession))
    }

    func push(
        mutation: BrowserSyncExpiryMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncExpiryPushResponse {
        try mutation.validate()
        return try await .init(push(.expiry(mutation), authSession: authSession))
    }

    func push(
        mutation: BrowserSyncBoostMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncBoostPushResponse {
        try mutation.validate()
        return try await .init(push(.boosts(mutation), authSession: authSession))
    }

    func push(
        mutation: BrowserSyncMobileTabMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncMobileTabPushResponse {
        try mutation.validate()
        return try await .init(push(.mobileTabs(mutation), authSession: authSession))
    }

    func exchangeSites(_ changes: CoreSiteSearchChanges, auth: BrowserAuthSession) async throws -> [CoreSiteSearch] {
        guard auth.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        let sites = try JSONSerialization.jsonObject(with: coreSiteSearchesWrite(searches: changes.upsert))
        let data = try JSONSerialization.data(withJSONObject: [
            "deviceID": auth.deviceID,
            "upsert": sites,
            "removed": changes.removed,
        ])
        let response = try await authorized(auth) {
            try await exchange(
                path: "/v1/sync/site-searches",
                body: .init(body: data, gzipped: false),
                accessToken: $0.accessToken,
            )
        }
        guard let result = coreSiteSearchesRead(data: response),
              result.allSatisfy({ coreSiteSearchIsUsable(keyword: $0.keyword, urlTemplate: $0.urlTemplate) })
        else { throw BrowserRemoteSyncError.unexpectedResponse(response) }
        return result
    }

    /// A request about the account's sign-in methods with the device's current token.
    private func identities<T>(
        _ authSession: BrowserAuthSession, _ request: (Client) async throws -> T,
    ) async throws -> T {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        do {
            return try await authorized(authSession) { try await request(openAPIClient(accessToken: $0.accessToken)) }
        } catch BrowserRemoteSyncError.unauthorized {
            throw BrowserSyncAccountError.signInRequired
        }
    }

    /// Runs an authenticated request with the device's current access token,
    /// renewed first when it is near its end, and once more with a renewed one
    /// when the server refused it.
    private func authorized<T>(
        _ authSession: BrowserAuthSession,
        _ request: (BrowserAuthSession) async throws -> T,
    ) async throws -> T {
        guard let renewer = renewer.withLock({ $0 }) else { return try await request(authSession) }
        let session = try await renewer.session(for: authSession)
        do {
            return try await request(session)
        } catch where Self.isUnauthorized(error) {
            // A session the server will not renew keeps the refusal as the request's answer.
            guard let renewed = try? await renewer.renewAfterRejection(of: session) else { throw error }
            return try await request(renewed)
        }
    }

    private func deleteAccount(accessToken: String) async throws {
        let output: Operations.deleteAccount.Output
        do {
            output = try await openAPIClient(accessToken: accessToken).deleteAccount()
        } catch let error as ClientError where error.underlyingError is URLError {
            // The request may have reached the server; a retry is safe either way.
            throw BrowserAccountDeletionError.offline
        }
        switch output {
        case .noContent: return
        case .default(let statusCode, let response):
            switch statusCode {
            case 401: throw BrowserAccountDeletionError.signInRequired
            case 429: throw BrowserAccountDeletionError.tooManyRequests
            default:
                switch response.body {
                case .json(let error): throw BrowserAccountDeletionError.server(
                        statusCode: statusCode, message: error.message,
                    )
                }
            }
        }
    }

    /// Sends a queued row with the core's codec (`sync::wire`) and checks the receipt against it.
    private func push(
        _ mutation: BrowserSyncQueuedMutation, authSession: BrowserAuthSession,
    ) async throws -> CoreSyncPushResponse {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        let body = try Self.decoded { try coreSyncPushBody(mutation: mutation.core, deviceId: authSession.deviceID) }
        let data = try await authorized(authSession) {
            try await exchange(path: "/v1/sync/push", body: body, accessToken: $0.accessToken)
        }
        let response = try Self.decoded {
            try coreSyncDecodePushResponse(protocolVersion: Int64(mutation.protocolVersion), body: data)
        }
        // A legacy receipt is checked by the service; it never refused one at the transport.
        if mutation.protocolVersion != 2 {
            try checkSyncReceipt(mutation, response)
        }
        return response
    }

    private func openAPIClient(accessToken: String?) -> Client {
        Client(
            serverURL: configuration.baseURL,
            // The server writes JavaScript timestamps, with milliseconds.
            configuration: Configuration(dateTranscoder: .iso8601WithFractionalSeconds),
            transport: openAPITransport,
            middlewares: [
                BrowserOpenAPIRequestMiddleware(accessToken: accessToken),
            ],
        )
    }

    private func exchange(path: String, body: CoreSyncRequestBody, accessToken: String) async throws -> Data {
        guard let url = URL(string: path, relativeTo: configuration.baseURL)?.absoluteURL else {
            throw BrowserRemoteSyncError.invalidURL
        }

        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("gzip", forHTTPHeaderField: "Accept-Encoding")
        request.setValue("Bearer \(accessToken)", forHTTPHeaderField: "Authorization")
        request.httpBody = body.body
        if body.gzipped {
            request.setValue("gzip", forHTTPHeaderField: "Content-Encoding")
        }

        let (data, response) = try await session.data(for: request)
        guard let httpResponse = response as? HTTPURLResponse, (200..<300).contains(httpResponse.statusCode) else {
            if (response as? HTTPURLResponse)?.statusCode == 401 {
                throw BrowserRemoteSyncError.unauthorized
            }
            if path == "/v1/sync/pull", (response as? HTTPURLResponse)?.statusCode == 409,
               let version = coreSyncBootstrapVersion(body: data),
               let bootstrap = BrowserRemoteSyncError(bootstrapVersion: version)
            {
                throw bootstrap
            }
            if path == "/v1/sync/push", (response as? HTTPURLResponse)?.statusCode == 409,
               coreSyncPushConflict(body: data)
            {
                throw BrowserRemoteSyncError.mutationAlreadyUsed
            }
            throw BrowserRemoteSyncError.unexpectedResponse(data)
        }
        return data
    }
}

// MARK: - BrowserRemoteSyncError

enum BrowserRemoteSyncError: Error {
    case invalidURL
    /// The server refused the access token, and a renewed one too.
    case unauthorized
    case unexpectedResponse(Data)
    /// The server already has a receipt for the pushed row's identity with other content.
    case mutationAlreadyUsed
    case unexpectedOpenAPIResponse
    case invalidPullCursor
    case unsupportedSyncProtocol
    case invalidMutationReceipt
    case folderBootstrapRequired
    case expiryBootstrapRequired
    case boostBootstrapRequired
    case mobileTabBootstrapRequired

    // MARK: Internal

    var isMobileTabBootstrapRequired: Bool {
        if case .mobileTabBootstrapRequired = self {
            return true
        }
        return false
    }

    var isBoostBootstrapRequired: Bool {
        if case .boostBootstrapRequired = self {
            return true
        }
        return false
    }

    var isFolderBootstrapRequired: Bool {
        if case .folderBootstrapRequired = self {
            return true
        }
        return false
    }

    var isExpiryBootstrapRequired: Bool {
        if case .expiryBootstrapRequired = self {
            return true
        }
        return false
    }
}

// MARK: - BrowserOpenAPIRequestMiddleware

private struct BrowserOpenAPIRequestMiddleware: ClientMiddleware {
    let accessToken: String?

    func intercept(
        _ request: HTTPRequest,
        body: HTTPBody?,
        baseURL: URL,
        operationID _: String,
        next: @Sendable (HTTPRequest, HTTPBody?, URL) async throws -> (HTTPResponse, HTTPBody?),
    ) async throws -> (HTTPResponse, HTTPBody?) {
        var request = request
        request.headerFields[.acceptEncoding] = "gzip"
        if let accessToken {
            request.headerFields[.authorization] = "Bearer \(accessToken)"
        }
        return try await next(request, body, baseURL)
    }
}

// MARK: - BrowserAuthSessionStore

final class BrowserAuthSessionStore {
    /// Sessions read from or written to the keychain, by service and account; a missing
    /// key has not been read yet, and `.some(nil)` is a known absent session.
    private static let sessionCache = BrowserMutex([String: BrowserAuthSession?]())

    // MARK: Private

    private let service: String
    private let sessionAccount: String
    /// `OPENARC_PARITY_ACCOUNT_DIR`: the session is a file in that folder instead of a keychain item. The parity
    /// check's copies (docs/gpui-parity.md) keep it there, so they never write to the person's keychain and start
    /// signed out once the run clears the folder.
    private let sessionFile: URL?

    private var cacheKey: String { "\(service)\u{1F}\(sessionAccount)" }

    init(
        service: String = Bundle.main.bundleIdentifier ?? "com.levochkaa.OpenArc",
        namespace: BrowserAuthSessionNamespace = .defaultProfile,
        environment: [String: String] = ProcessInfo.processInfo.environment,
    ) {
        let name = "\(service).sync.\(namespace.keychainAccount).json"
        self.service = "\(service).sync"
        self.sessionAccount = namespace.keychainAccount
        self.sessionFile = environment["OPENARC_PARITY_ACCOUNT_DIR"].flatMap { folder in
            folder.isEmpty ? nil : URL(fileURLWithPath: folder, isDirectory: true).appendingPathComponent(name)
        }
    }

    // MARK: Internal

    /// The stored session. Sync checks it before and after every request, so it is read
    /// from the keychain once and then served from memory; saving and clearing through any
    /// store in this process update that copy.
    func loadSession() -> BrowserAuthSession? {
        let key = cacheKey
        if let cached = Self.sessionCache.withLock({ $0[key] }) {
            return cached
        }
        let session = keychainData(account: sessionAccount)
            .flatMap { try? JSONDecoder().decode(BrowserAuthSession.self, from: $0) }
        Self.sessionCache.withLock { $0[key] = .some(session) }
        return session
    }

    func saveSession(_ session: BrowserAuthSession) throws {
        let data = try JSONEncoder().encode(session)
        let key = cacheKey
        Self.sessionCache.withLock { $0[key] = nil }
        try setKeychainData(data, account: sessionAccount)
        Self.sessionCache.withLock { $0[key] = .some(session) }
    }

    func clearSession() throws {
        let key = cacheKey
        Self.sessionCache.withLock { $0[key] = nil }
        if let sessionFile {
            do {
                try FileManager.default.removeItem(at: sessionFile)
            } catch CocoaError.fileNoSuchFile {}
            Self.sessionCache.withLock { $0[key] = .some(nil) }
            return
        }
        let status = SecItemDelete(keychainQuery(account: sessionAccount) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw BrowserAuthSessionStoreError.keychain(status)
        }
        Self.sessionCache.withLock { $0[key] = .some(nil) }
    }

    private func keychainData(account: String) -> Data? {
        if let sessionFile {
            return try? Data(contentsOf: sessionFile)
        }
        var query = keychainQuery(account: account)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status == errSecSuccess else {
            return nil
        }

        return result as? Data
    }

    private func setKeychainData(_ data: Data, account: String) throws {
        if let sessionFile {
            try FileManager.default.createDirectory(
                at: sessionFile.deletingLastPathComponent(), withIntermediateDirectories: true,
            )
            try data.write(to: sessionFile, options: .atomic)
            return
        }
        let query = keychainQuery(account: account)
        let attributes = [kSecValueData as String: data]
        let updateStatus = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        if updateStatus == errSecSuccess {
            return
        }

        var insertQuery = query
        insertQuery[kSecValueData as String] = data
        let addStatus = SecItemAdd(insertQuery as CFDictionary, nil)
        guard addStatus == errSecSuccess else {
            throw BrowserAuthSessionStoreError.keychain(addStatus)
        }
    }

    private func keychainQuery(account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }
}

// MARK: - BrowserAuthSessionStoreError

enum BrowserAuthSessionStoreError: Error {
    case keychain(OSStatus)
}

// MARK: - BrowserSyncRemoteServing

@MainActor protocol BrowserSyncRemoteServing: AnyObject {
    var baseURL: URL { get }
    func push(
        mutation: BrowserSyncMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncPushResponse

    func push(
        mutation: BrowserSyncSemanticMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncSemanticPushResponse

    func pull(cursor: Int, authSession: BrowserAuthSession) async throws -> BrowserSyncPullResponse
    func pull(cursor: Int, protocolVersion: Int, authSession: BrowserAuthSession) async throws
        -> BrowserSyncPullResponse
    func push(
        mutation: BrowserSyncFolderMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncFolderPushResponse

    func push(
        mutation: BrowserSyncExpiryMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncExpiryPushResponse

    func push(
        mutation: BrowserSyncBoostMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncBoostPushResponse

    func push(
        mutation: BrowserSyncMobileTabMutation,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncMobileTabPushResponse
}

extension BrowserSyncRemoteServing {
    func push(
        mutation _: BrowserSyncMobileTabMutation,
        authSession _: BrowserAuthSession,
    ) throws -> BrowserSyncMobileTabPushResponse {
        throw BrowserRemoteSyncError.unsupportedSyncProtocol
    }

    func push(
        mutation _: BrowserSyncBoostMutation,
        authSession _: BrowserAuthSession,
    ) throws -> BrowserSyncBoostPushResponse {
        throw BrowserRemoteSyncError.unsupportedSyncProtocol
    }

    func push(
        mutation _: BrowserSyncExpiryMutation,
        authSession _: BrowserAuthSession,
    ) throws -> BrowserSyncExpiryPushResponse {
        throw BrowserRemoteSyncError.unsupportedSyncProtocol
    }

    func pull(
        cursor: Int,
        protocolVersion: Int,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSyncPullResponse {
        guard protocolVersion == 2 else { throw BrowserRemoteSyncError.unsupportedSyncProtocol }
        return try await pull(cursor: cursor, authSession: authSession)
    }

    func push(
        mutation _: BrowserSyncFolderMutation,
        authSession _: BrowserAuthSession,
    ) throws -> BrowserSyncFolderPushResponse {
        throw BrowserRemoteSyncError.unsupportedSyncProtocol
    }

    func push(
        mutation _: BrowserSyncSemanticMutation,
        authSession _: BrowserAuthSession,
    ) throws -> BrowserSyncSemanticPushResponse {
        throw BrowserRemoteSyncError.unsupportedSyncProtocol
    }
}

// MARK: - BrowserRemoteSyncClient + BrowserSyncRemoteServing

extension BrowserRemoteSyncClient: BrowserSyncRemoteServing {}

// MARK: - BrowserSyncAuthSessionReading

@MainActor protocol BrowserSyncAuthSessionReading: AnyObject {
    func loadSession() -> BrowserAuthSession?
}

// MARK: - BrowserAuthSessionStore + BrowserSyncAuthSessionReading

extension BrowserAuthSessionStore: BrowserSyncAuthSessionReading {}

// MARK: - BrowserSyncAuthSessionStoring

@MainActor protocol BrowserSyncAuthSessionStoring: BrowserSyncAuthSessionReading {
    func saveSession(_ session: BrowserAuthSession) throws
    func clearSession() throws
}

// MARK: - BrowserAuthSessionStore + BrowserSyncAuthSessionStoring

extension BrowserAuthSessionStore: BrowserSyncAuthSessionStoring {}

// MARK: - BrowserSyncBindingState

enum BrowserSyncBindingState: Equatable {
    case needsConsent, enabled, paused, differentAccount
}

// MARK: - BrowserSyncAccountError

enum BrowserSyncAccountError: LocalizedError, Equatable {
    case serverChanged, differentAccount, unavailable, signInRequired, localPersistenceBlocked

    // MARK: Internal

    var errorDescription: String? {
        switch self {
        case .serverChanged: BrowserStrings.syncAccountSignInAgain
        case .differentAccount: BrowserStrings.syncAccountDifferentOwner
        case .unavailable: BrowserStrings.syncAccountUnavailable
        case .signInRequired: BrowserStrings.syncAccountSignInAgain
        case .localPersistenceBlocked: BrowserStrings.sessionRecoveryRetryMessage
        }
    }
}

// MARK: - BrowserAccountSyncControlling

@MainActor protocol BrowserAccountSyncControlling: AnyObject {
    func requiresSignIn() throws -> Bool
    func bindingState(for session: BrowserAuthSession) throws -> BrowserSyncBindingState
    func completeAuthentication(for session: BrowserAuthSession) throws
    func enableSync(for session: BrowserAuthSession) throws
    func resumeSync(for session: BrowserAuthSession) throws
    func suspendSync() throws
    func signOut() throws
    /// After the server deleted the account: stops sync, unbinds the profile
    /// and removes its credentials. Local Spaces, tabs and Boosts stay.
    func forgetAccount(removingCredentials: () throws -> Void) throws
    func accountSessionDidChange(_ session: BrowserAuthSession?)
}

// MARK: - BrowserSyncService

/// The sync service. The Rust core (`sync::service`) holds its state and runs each pull and push; this
/// class gives it the transport, the appliers and the keychain session, and keeps the timers and the
/// worker that runs one step at a time.
@MainActor final class BrowserSyncService: BrowserSyncCoordinating, BrowserAccountSyncControlling {
    typealias SiteSearchStorage = (read: () -> [CoreSiteSearch]?, write: ([CoreSiteSearch]) -> Void)

    // MARK: Private

    /// What the core asks of the app, answered on the main actor the core calls from.
    private final class Host: CoreSyncHost, @unchecked Sendable {
        weak var service: BrowserSyncService?

        func baseUrl() -> String {
            MainActor.assumeIsolated { service?.remoteClient.baseURL.absoluteString ?? "" }
        }

        func loadSession() -> CoreAuthSession? {
            MainActor.assumeIsolated { service?.authSessionStore.loadSession()?.core }
        }

        func now() -> Double {
            MainActor.assumeIsolated { service?.dateProvider().timeIntervalSince1970 ?? .nan }
        }

        func applySnapshot(snapshot: CoreSessionSnapshot) {
            MainActor.assumeIsolated { service?.snapshotApplier?.applyRemoteSyncSnapshot(.init(snapshot)) }
        }

        func spacesDidRename(renames: [CoreSyncSpaceRename]) {
            let renames = Dictionary(renames.map { ($0.from, $0.to) }, uniquingKeysWith: { first, _ in first })
            MainActor.assumeIsolated { service?.snapshotApplier?.syncSpacesDidRename(renames) }
        }

        func archiveDidChange() {
            MainActor.assumeIsolated { service?.snapshotApplier?.syncArchiveDidChange() }
        }

        func boostsDidChange() {
            MainActor.assumeIsolated { service?.boostApplier?.syncBoostsDidChange() }
        }

        func mobileTabsDidChange() {
            MainActor.assumeIsolated { service?.mobileTabApplier?.syncMobileTabsDidChange() }
        }

        func localBoosts() -> [CoreSyncBoostEntry] {
            MainActor.assumeIsolated { service?.boostApplier?.localSyncBoosts().map(\.core) ?? [] }
        }

        func localMobileTabs() -> [CoreSyncMobileTabEntry] {
            MainActor.assumeIsolated { service?.mobileTabApplier?.localSyncMobileTabs().map(\.core) ?? [] }
        }

        func expirySchedulingState() -> CoreSyncExpirySchedulingState? {
            MainActor.assumeIsolated { service?.expiryScheduler?.expirySchedulingState()?.core }
        }

        func refreshExpiryActivity() -> Bool {
            MainActor.assumeIsolated { service?.expiryScheduler?.refreshExpiryActivity() ?? false }
        }

        func operationDidSucceed(phase: CoreSyncPhase) {
            MainActor.assumeIsolated { service?.operationDidSucceed(.init(phase)) }
        }

        func reportFailure(phase: CoreSyncPhase, failure: CoreSyncFailure) {
            MainActor.assumeIsolated { service?.report(failure, phase: .init(phase)) }
        }

        func scheduleRetry(context: CoreSyncContext) {
            MainActor.assumeIsolated { service?.scheduleRetry(context: context) }
        }

        func clearRetry() {
            MainActor.assumeIsolated { service?.clearRetry() }
        }
    }

    private static let logger = Logger(
        subsystem: Bundle.main.bundleIdentifier ?? "com.levochkaa.OpenArc", category: "Sync",
    )

    var siteSearchStorage: SiteSearchStorage?

    private let localStore: BrowserSQLiteSessionStore
    private let remoteClient: any BrowserSyncRemoteServing
    private let authSessionStore: any BrowserSyncAuthSessionReading
    private let pushDebounce: BrowserDelay
    private let pollInterval: BrowserDelay?
    private let retryDelay: BrowserDelay?
    private let dateProvider: @MainActor () -> Date
    private weak var expiryScheduler: (any BrowserSyncExpiryScheduling)?
    private let errorReporter: BrowserSyncErrorReporter
    private let operationDidSucceed: @MainActor (BrowserSyncFailurePhase) -> Void
    private var pendingPushTask: Task<Void, Never>?
    private var processingTask: Task<Void, Never>?
    private var pollTask: Task<Void, Never>?
    private var retryTask: Task<Void, Never>?
    private var retryAttempt = 0
    /// The last transport error of the running step, for its report.
    private var transportError: Error?
    /// Server answers are stored and shown once input pauses: storing one takes the main
    /// thread for up to 25 ms, which would hold a click, a scroll or a typed letter.
    private let waitForInputPause: @MainActor () async -> Void
    private weak var snapshotApplier: (any BrowserSyncSnapshotApplying)?
    private weak var boostApplier: (any BrowserSyncBoostApplying)?
    private weak var mobileTabApplier: (any BrowserSyncMobileTabApplying)?
    private let host = Host()
    private let core: CoreSyncService

    private var siteSearchTask: Task<Void, Never>?

    init(
        localStore: BrowserSQLiteSessionStore,
        remoteClient: any BrowserSyncRemoteServing,
        authSessionStore: any BrowserSyncAuthSessionReading,
        pushDebounce: BrowserDelay = .milliseconds(750),
        pollInterval: BrowserDelay? = .seconds(15),
        retryDelay: BrowserDelay? = .seconds(2),
        runtimeActive: Bool = true,
        expirySweepInterval: TimeInterval = 60,
        expiryActivityRefreshInterval: TimeInterval = 300,
        dateProvider: @escaping @MainActor () -> Date = Date.init,
        errorReporter: @escaping BrowserSyncErrorReporter = { _, _ in },
        operationDidSucceed: @escaping @MainActor (BrowserSyncFailurePhase) -> Void = { _ in },
        waitForInputPause: @escaping @MainActor () async -> Void = BrowserSyncService.waitForInputPause,
    ) {
        self.waitForInputPause = waitForInputPause
        self.localStore = localStore
        self.remoteClient = remoteClient
        self.authSessionStore = authSessionStore
        self.pushDebounce = pushDebounce
        self.pollInterval = pollInterval
        self.retryDelay = retryDelay
        self.dateProvider = dateProvider
        self.errorReporter = errorReporter
        self.operationDidSucceed = operationDidSucceed
        self.core = CoreSyncService(
            store: localStore.core, host: host, runtimeActive: runtimeActive, expirySweepInterval: expirySweepInterval,
            expiryActivityRefreshInterval: expiryActivityRefreshInterval,
        )
        host.service = self
    }

    deinit {
        pendingPushTask?.cancel()
        processingTask?.cancel()
        pollTask?.cancel()
        retryTask?.cancel()
    }

    /// Waits until no key, click, scroll or pointer move came for 0.3 s, at most 2 s.
    /// iOS has no session-wide input clock, so it stores at once there.
    static func waitForInputPause() async {
        #if os(macOS)
            let anyInput = CGEventType(rawValue: ~0)!
            let deadline = ContinuousClock.now + .seconds(2)
            while CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: anyInput) < 0.3,
                  ContinuousClock.now < deadline
            {
                try? await Task.browserSleep(for: .milliseconds(50))
            }
        #endif
    }

    /// The app's error for a service one.
    private static func mapped(_ error: Error) -> Error {
        guard let error = error as? CoreSyncServiceError else { return BrowserSQLiteSessionStore.mapped(error) }
        switch error {
        case .ServerChanged: return BrowserSyncAccountError.serverChanged
        case .DifferentAccount: return BrowserSyncAccountError.differentAccount
        case .Unavailable: return BrowserSyncAccountError.unavailable
        case .SignInRequired: return BrowserSyncAccountError.signInRequired
        case .LocalPersistenceBlocked: return BrowserSyncAccountError.localPersistenceBlocked
        case .UnsupportedSyncProtocol: return BrowserRemoteSyncError.unsupportedSyncProtocol
        case .Store(let error): return BrowserSQLiteSessionStore.mapped(error)
        }
    }

    private static func call<T>(_ body: () throws -> T) throws -> T {
        do {
            return try body()
        } catch {
            throw mapped(error)
        }
    }

    // MARK: Internal

    func requiresSignIn() throws -> Bool { try Self.call { try core.requiresSignIn() } }

    func bindingState(for session: BrowserAuthSession) throws -> BrowserSyncBindingState {
        try Self.call { try .init(core.bindingState(session: session.core)) }
    }

    func enableSync(for session: BrowserAuthSession) throws {
        try Self.call { try core.enableSync(session: session.core) }
    }

    func resumeSync(for session: BrowserAuthSession) throws {
        try Self.call { try core.resumeSync(session: session.core) }
    }

    func completeAuthentication(for session: BrowserAuthSession) throws {
        try Self.call { try core.completeAuthentication(session: session.core) }
    }

    func suspendSync() throws {
        accountSessionDidChange(nil)
        try localStore.pauseSync()
    }

    func signOut() throws {
        accountSessionDidChange(nil)
        try localStore.requireSyncSignIn()
    }

    func forgetAccount(removingCredentials: () throws -> Void) throws {
        accountSessionDidChange(nil)
        // Sign-in stays required until the credentials are gone, so a failed
        // Keychain removal cannot sign back in at launch.
        try localStore.forgetSyncAccount()
        try removingCredentials()
        try localStore.allowSyncSignIn()
    }

    func accountSessionDidChange(_ session: BrowserAuthSession?) {
        core.accountSessionDidChange(session: session?.core)
        cancelPendingWork()
        if session != nil {
            schedulePull()
            startPolling()
        }
    }

    /// Foreground activity controls transport only. Credentials, owner, durable
    /// Pause, and the immutable queue survive the last scene becoming inactive.
    func setRuntimeActive(_ active: Bool) {
        guard core.setRuntimeActive(active: active) else { return }
        cancelPendingWork()
        if active {
            schedulePull()
            startPolling()
        }
    }

    func setLocalPersistenceBlocked(_ blocked: Bool) {
        guard core.setLocalPersistenceBlocked(blocked: blocked) else { return }
        // A response from before a failed write stays stale even if the write
        // recovers before that response arrives. The durable queue is untouched.
        cancelPendingWork()
        if !blocked {
            schedulePull()
            startPolling()
        }
    }

    /// Local persistence has already committed the snapshot and immutable outbox
    /// in one transaction. Debounce only wakes the sender; it owns no user data.
    func schedulePush(snapshot _: BrowserTabSessionSnapshot) {
        guard core.hasSupportedPushVersions() else {
            schedulePull()
            return
        }
        pendingPushTask?.cancel()
        pendingPushTask = nil
        guard let context = core.currentContext() else { return }
        let debounce = pushDebounce
        pendingPushTask = Task { [weak self] in
            do {
                try await Task.browserSleep(for: debounce)
                try Task.checkCancellation()
            } catch {
                return
            }
            guard let self else { return }
            pendingPushTask = nil
            guard core.isCurrent(context: context) else { return }
            core.requestPush(context: context)
            startProcessing()
        }
    }

    func schedulePull() {
        guard let context = core.currentContext() else { return }
        core.requestPull(context: context)
        startProcessing()
    }

    /// A future profile scheduler supplies captured canonical sequences. This
    /// entry point persists only conditional intent; live tabs remain untouched.
    /// Capabilities are learned from the current session's completed pull and
    /// cleared during every pull, sign-out, pause and runtime generation change.
    @discardableResult func enqueueExpiry(operations: [BrowserSyncExpiryOperation]) throws -> String? {
        let id = try Self.call { try core.enqueueExpiry(operations: operations.map(\.core)) }
        if id != nil {
            startProcessing()
        }
        return id
    }

    func setExpiryScheduler(_ scheduler: (any BrowserSyncExpiryScheduling)?) {
        expiryScheduler = scheduler
        core.resetExpirySchedule()
    }

    /// Explicit settings or lifecycle wake. Periodic polling does not reset the
    /// cadence, so a terminal rejection cannot cause an immediate expiry loop.
    func requestExpirySweep() {
        core.requestExpirySweep()
        schedulePull()
    }

    func setSnapshotApplier(_ snapshotApplier: (any BrowserSyncSnapshotApplying)?) {
        self.snapshotApplier = snapshotApplier
    }

    /// The app-wide boosts follow the profile whose service has this applier.
    func setBoostApplier(_ boostApplier: (any BrowserSyncBoostApplying)?) {
        self.boostApplier = boostApplier
    }

    /// Mobile tabs follow the profile whose service has this applier.
    func setMobileTabApplier(_ mobileTabApplier: (any BrowserSyncMobileTabApplying)?) {
        self.mobileTabApplier = mobileTabApplier
    }

    /// Wakes the sender for writes queued outside a snapshot save, such as boosts.
    func scheduleQueuedPush() {
        schedulePush(snapshot: BrowserTabSessionSnapshot(tabs: []))
    }

    /// Future polling/backoff timers are deliberately excluded from this drain.
    func waitForPendingOperations() async {
        while pendingPushTask != nil || processingTask != nil {
            await pendingPushTask?.value
            await processingTask?.value
        }
    }

    /// A server without shortcut sync must not delay or break tab sync.
    private func syncSites(_ auth: BrowserAuthSession) {
        guard siteSearchTask == nil, let storage = siteSearchStorage,
              let client = remoteClient as? BrowserRemoteSyncClient,
              let context = core.currentContext(), context.session.userId == auth.userID,
              context.session.deviceId == auth.deviceID, let current = storage.read() else { return }
        let defaults = UserDefaults.standard
        let key = "BrowserSiteSearch.sync"
        let owner = client.baseURL.absoluteString + "/" + auth.userID
        let localKey = key + ".local." + owner
        let baselineKey = key + ".remote." + owner
        var local = current
        if let last = defaults.string(forKey: key), last != owner {
            let custom = coreSiteSearchCustom(sites: current)
            defaults.set(coreSiteSearchesWrite(searches: custom), forKey: key + ".local." + last)
            let restored = defaults.data(forKey: localKey).flatMap { coreSiteSearchesRead(data: $0) } ?? []
            local = coreSiteSearchApply(sent: custom, current: current, remote: restored)
            storage.write(local)
        }
        defaults.set(owner, forKey: key)
        let sent = coreSiteSearchCustom(sites: local)
        let previous = defaults.data(forKey: baselineKey).flatMap { coreSiteSearchesRead(data: $0) } ?? []
        let changes = coreSiteSearchChanges(previous: previous, current: sent)
        siteSearchTask = Task { [weak self] in
            defer { self?.siteSearchTask = nil }
            guard let remote = try? await client.exchangeSites(changes, auth: auth),
                  let self, core.isCurrent(context: context), defaults.string(forKey: key) == owner,
                  let latest = storage.read() else { return }
            let updated = coreSiteSearchApply(sent: sent, current: latest, remote: remote)
            if coreSiteSearchesWrite(searches: updated) !=
                coreSiteSearchesWrite(searches: latest) { storage.write(updated) }
            defaults.set(coreSiteSearchesWrite(searches: remote), forKey: baselineKey)
        }
    }

    /// The core has already dropped the generation's work; stop its timers too.
    private func cancelPendingWork() {
        pendingPushTask?.cancel()
        pendingPushTask = nil
        // Keep the worker handle until it returns. A transport may deliver a
        // response after cancellation; starting a second worker would overlap it.
        processingTask?.cancel()
        pollTask?.cancel()
        pollTask = nil
        clearRetry()
    }

    private func startPolling() {
        guard pollTask == nil, let interval = pollInterval, let context = core.currentContext() else { return }
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.browserSleep(for: interval)
                    try Task.checkCancellation()
                } catch {
                    return
                }
                guard let self, core.isCurrent(context: context) else { return }
                guard retryTask == nil else { continue }
                schedulePull()
            }
        }
    }

    private func scheduleRetry(context: CoreSyncContext) {
        guard retryTask == nil, let retryDelay, core.isCurrent(context: context) else { return }
        let delay = retryDelay * (1 << min(retryAttempt, 5))
        retryAttempt = min(retryAttempt + 1, 5)
        retryTask = Task { [weak self] in
            do {
                try await Task.browserSleep(for: delay)
                try Task.checkCancellation()
            } catch {
                return
            }
            guard let self else { return }
            retryTask = nil
            guard core.isCurrent(context: context) else { return }
            schedulePull()
        }
    }

    private func clearRetry() {
        retryTask?.cancel()
        retryTask = nil
        retryAttempt = 0
    }

    private func startProcessing() {
        guard processingTask == nil else { return }
        let workerGeneration = core.generation()
        processingTask = Task { [weak self] in
            guard let self else { return }
            while !Task.isCancelled, let job = core.nextJob(generation: workerGeneration) {
                await run(job)
            }
            processingTask = nil
            if core.hasPendingWork() {
                startProcessing()
            }
        }
    }

    private func report(_ failure: CoreSyncFailure, phase: BrowserSyncFailurePhase) {
        let error: Error =
            switch failure {
            case .transport: transportError ?? BrowserRemoteSyncError.unexpectedOpenAPIResponse
            case .invalidMutationReceipt: BrowserRemoteSyncError.invalidMutationReceipt
            case .unsupportedSyncProtocol: BrowserRemoteSyncError.unsupportedSyncProtocol
            case .invalidPullCursor: BrowserRemoteSyncError.invalidPullCursor
            case .store(let error): BrowserSQLiteSessionStore.mapped(error)
            }
        let name = phase == .push ? "push" : "pull"
        Self.logger.error("Sync \(name, privacy: .public) failed: \(error.localizedDescription, privacy: .public)")
        errorReporter(error, phase)
    }

    /// Runs one step: performs each effect the core asks for and answers it.
    private func run(_ job: CoreSyncJob) async {
        transportError = nil
        var result = CoreSyncEffectResult.start
        while true {
            switch job.resume(result: result) {
            case .pull(let cursor, let protocolVersion, let session):
                do {
                    let response = try await remoteClient.pull(
                        cursor: Int(cursor), protocolVersion: Int(protocolVersion), authSession: .init(session),
                    )
                    syncSites(.init(session))
                    result = .pulled(response: response.core)
                } catch {
                    transportError = error
                    result = .pullFailed(bootstrapVersion: (error as? BrowserRemoteSyncError)?.bootstrapVersion)
                }
            case .push(let mutation, let session):
                do {
                    result = try await .pushed(response: push(.init(mutation), authSession: .init(session)))
                } catch BrowserRemoteSyncError.mutationAlreadyUsed {
                    // The core knows whether the row is one it rewrote; any other row fails as a push does.
                    transportError = BrowserRemoteSyncError.mutationAlreadyUsed
                    result = .pushConflicted
                } catch {
                    transportError = error
                    result = .pushFailed
                }
            case .waitForInputPause:
                await waitForInputPause()
                result = .inputPaused
            case .expiryCandidates(
                let owner, let state, let now, let ignoringMutationID, let after, let excluding, let validating,
            ):
                do {
                    let batch = try await localStore.syncExpiryCandidates(
                        owner: owner, state: state, now: now, ignoringMutationID: ignoringMutationID, after: after,
                        excluding: excluding, validatingEntityIDs: validating,
                    )
                    result = .candidates(batch: batch)
                } catch let error as CoreStoreError {
                    result = .candidatesFailed(error: error)
                } catch {
                    result = .candidatesFailed(error: .InvalidStoredData(reason: error.localizedDescription))
                }
            case .finished:
                return
            }
        }
    }

    private func push(
        _ mutation: BrowserSyncQueuedMutation, authSession session: BrowserAuthSession,
    ) async throws -> CoreSyncPushResponse {
        switch mutation {
        case .legacy(let payload): try await remoteClient.push(mutation: payload, authSession: session).core
        case .semantic(let payload): try await remoteClient.push(mutation: payload, authSession: session).core
        case .folders(let payload): try await remoteClient.push(mutation: payload, authSession: session).core
        case .expiry(let payload): try await remoteClient.push(mutation: payload, authSession: session).core
        case .boosts(let payload): try await remoteClient.push(mutation: payload, authSession: session).core
        case .mobileTabs(let payload): try await remoteClient.push(mutation: payload, authSession: session).core
        }
    }
}

// MARK: - BrowserRemoteSyncClient + BrowserShareTransport

extension BrowserRemoteSyncClient: BrowserShareTransport {
    func publishShare(
        _ request: BrowserShareRequest,
        authSession: BrowserAuthSession,
    ) async throws -> BrowserSharedLink {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        let body = try Self.publishBody(request)
        let output = try await authorized(authSession) {
            let output = try await openAPIClient(accessToken: $0.accessToken)
                .publishShare(.init(body: .json(body)))
            if case .default(401, _) = output { throw BrowserShareError.signedOut }
            return output
        }
        switch output {
        case .created(let response):
            switch response.body {
            case .json(let body): return try Self.sharedLink(body)
            }
        case .default(let statusCode, let response):
            throw Self.shareError(statusCode: statusCode, body: response.body)
        }
    }

    func listShares(authSession: BrowserAuthSession) async throws -> [BrowserSharedLink] {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        let output = try await authorized(authSession) {
            let output = try await openAPIClient(accessToken: $0.accessToken)
                .listShares(.init(query: .init(shareVersion: "2", includeSplits: true)))
            if case .default(401, _) = output { throw BrowserShareError.signedOut }
            return output
        }
        switch output {
        case .ok(let response):
            switch response.body {
            case .json(let body): return try body.shares.map(Self.sharedLink)
            }
        case .default(let statusCode, let response):
            throw Self.shareError(statusCode: statusCode, body: response.body)
        }
    }

    func deleteShare(id: String, authSession: BrowserAuthSession) async throws {
        guard authSession.belongs(to: baseURL) else { throw BrowserSyncAccountError.serverChanged }
        let output = try await authorized(authSession) {
            let output = try await openAPIClient(accessToken: $0.accessToken).deleteShare(.init(path: .init(id: id)))
            if case .default(401, _) = output { throw BrowserShareError.signedOut }
            return output
        }
        switch output {
        case .noContent: return
        case .default(let statusCode, let response):
            throw Self.shareError(statusCode: statusCode, body: response.body)
        }
    }

    func readShare(id: String) async throws -> BrowserSharedContent {
        switch try await openAPIClient(accessToken: nil).readShare(.init(path: .init(id: id))) {
        case .ok(let response):
            switch response.body {
            case .json(.SharedSplitContent(let body)):
                let json = try String(decoding: JSONEncoder().encode(body), as: UTF8.self)
                guard body.id == id, let split = coreShareReadSplit(json: json) else {
                    throw BrowserRemoteSyncError.unexpectedOpenAPIResponse
                }
                return BrowserSharedContent(
                    id: body.id, kind: .split, title: split.title, icon: nil, colors: [], items: [],
                    updatedAt: body.updatedAt, pageURL: URL(string: body.shareURL), split: split,
                )
            case .json(.SharedContentV2(let body)):
                guard let kind = BrowserShareKind(rawValue: body.kind.rawValue) else {
                    throw BrowserRemoteSyncError.unexpectedOpenAPIResponse
                }
                return try BrowserSharedContent(
                    id: body.id,
                    kind: kind,
                    title: body.title,
                    icon: body.icon,
                    colors: body.colors ?? [],
                    items: (body.items ?? []).map(Self.shareItem),
                    updatedAt: body.updatedAt,
                    pageURL: URL(string: body.shareURL),
                    boostJSON: body.boost.map { try String(decoding: JSONEncoder().encode($0), as: UTF8.self) },
                )
            }
        case .default(let statusCode, let response):
            throw Self.shareError(statusCode: statusCode, body: response.body)
        }
    }

    // MARK: Private

    private static func publishBody(_ request: BrowserShareRequest) throws -> Components.Schemas.SharePublishRequest {
        switch request {
        case .folder(let collection),
             .space(let collection):
            .SharePublishRequestV2(.init(
                kind: request.kind == .space ? .space : .folder,
                sourceID: collection.sourceID,
                title: collection.title,
                icon: collection.icon,
                iconImage: collection.iconPNG.map(BrowserShareLink.dataURL(png:)),
                colors: collection.colors,
                items: collection.items.map { item in
                    Components.Schemas.ShareItem(
                        _type: item.kind == .tab ? .tab : .folder,
                        title: item.title,
                        url: item.urlString,
                        favicon: item.faviconPNG.map(BrowserShareLink.dataURL(png:)),
                        icon: item.icon,
                        parent: item.parent,
                    )
                },
            ))
        case .quote(let quote):
            .SharePublishRequestV2(.init(
                kind: .quote,
                title: quote.title,
                text: quote.text,
                url: quote.urlString,
                favicon: quote.faviconPNG.map(BrowserShareLink.dataURL(png:)),
            ))
        case .document(let document):
            try JSONDecoder().decode(Components.Schemas.SharePublishRequest.self, from: Data(document.json.utf8))
        }
    }

    private static func shareItem(_ item: Components.Schemas.ShareItem) -> BrowserShareItem {
        BrowserShareItem(
            kind: item._type == .folder ? .folder : .tab,
            title: item.title,
            urlString: item.url,
            faviconPNG: item.favicon.flatMap(BrowserShareLink.png(dataURL:)),
            icon: item.icon,
            parent: item.parent,
        )
    }

    private static func sharedLink(_ body: Components.Schemas.ShareSummary) throws -> BrowserSharedLink {
        guard let kind = BrowserShareKind(rawValue: body.kind.rawValue), coreShareIsWebAddress(url: body.url),
              let url = URL(string: body.url)
        else {
            throw BrowserRemoteSyncError.unexpectedOpenAPIResponse
        }
        return BrowserSharedLink(
            id: body.id,
            kind: kind,
            url: url,
            sourceID: body.sourceID,
            title: body.title,
            excerpt: body.excerpt,
            itemCount: body.itemCount,
            createdAt: body.createdAt,
            updatedAt: body.updatedAt,
        )
    }

    private static func shareError(
        statusCode: Int,
        body: Components.Responses._Error.Body,
    ) -> BrowserShareError {
        let message: String? =
            switch body {
            case .json(let error): error.message
            }
        return switch statusCode {
        case 401: .signedOut
        case 404: .notFound
        case 429: .tooManyRequests(message)
        case 400: .rejected(message)
        default: .server(statusCode: statusCode, message: message)
        }
    }
}
