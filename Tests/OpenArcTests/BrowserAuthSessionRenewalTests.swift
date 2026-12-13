// BrowserAuthSessionRenewalTests.swift

import Foundation
import Testing

// MARK: - BrowserAuthSessionRenewalTests

@Suite(.serialized)
@MainActor struct BrowserAuthSessionRenewalTests {
    @Test func aSessionAsksForANewTokenInItsLastWeekOrForItsFirstRefreshToken() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let fresh = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(20 * 86400)), refresh: "r1")
        let ending = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(6 * 86400)), refresh: "r1")
        let legacy = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(20 * 86400)), refresh: nil)
        let opaque = renewalSession(token: "test-token", refresh: nil)

        #expect(fresh.accessTokenExpiry == now.addingTimeInterval(20 * 86400))
        #expect(!fresh.needsRenewal(at: now))
        #expect(ending.needsRenewal(at: now))
        #expect(legacy.needsRenewal(at: now), "a session from before refresh tokens gets one at once")
        #expect(!opaque.needsRenewal(at: now))
        #expect(fresh.isSameSession(as: ending))
        #expect(!fresh.isSameSession(as: renewalSession(token: "x", refresh: nil, device: "other")))
    }

    @Test func sessionsSavedBeforeRefreshTokensStillDecode() throws {
        let stored = #"{"accessToken":"a","userID":"u","userEmail":null,"deviceID":"d","serverURL":"https://sync.example"}"#
        let session = try JSONDecoder().decode(BrowserAuthSession.self, from: Data(stored.utf8))
        #expect(session.refreshToken == nil)
        let roundTrip = try JSONDecoder().decode(BrowserAuthSession.self, from: JSONEncoder().encode(
            renewalSession(token: "a", refresh: "r"),
        ))
        #expect(roundTrip.refreshToken == "r")
    }

    @Test func oneRenewalServesEveryRequestAndIsSaved() async throws {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let ending = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(86400)), refresh: "r1")
        let renewed = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(30 * 86400)), refresh: "r2")
        let store = RenewalTestStorage(ending)
        let calls = BrowserMutex(0)
        var told = [BrowserAuthSession]()
        let renewer = BrowserAuthSessionRenewer(store: store, now: { now }, didRenew: { told.append($0) }) { sent in
            calls.withLock { $0 += 1 }
            #expect(sent.refreshToken == "r1")
            try await Task.sleep(for: .milliseconds(20))
            return renewed
        }

        async let first = renewer.session(for: ending)
        async let second = renewer.session(for: ending)
        let sessions = try await [first, second]

        #expect(sessions == [renewed, renewed])
        #expect(calls.withLock { $0 } == 1)
        #expect(store.loadSession() == renewed)
        #expect(told == [renewed])
        // A caller holding the old copy gets the keychain's newer one without asking the server.
        #expect(try await renewer.session(for: ending) == renewed)
        #expect(try await renewer.renewAfterRejection(of: ending) == renewed)
        #expect(calls.withLock { $0 } == 1)
    }

    @Test func aFailedRenewalKeepsAWorkingTokenAndWaitsBeforeTheNextTry() async throws {
        var now = Date(timeIntervalSince1970: 1_800_000_000)
        let ending = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(86400)), refresh: "r1")
        let store = RenewalTestStorage(ending)
        let calls = BrowserMutex(0)
        let renewer = BrowserAuthSessionRenewer(store: store, now: { now }, didRenew: { _ in }) { _ in
            calls.withLock { $0 += 1 }
            throw URLError(.notConnectedToInternet)
        }

        #expect(try await renewer.session(for: ending) == ending)
        #expect(try await renewer.session(for: ending) == ending)
        #expect(calls.withLock { $0 } == 1)
        now.addTimeInterval(6 * 60)
        #expect(try await renewer.session(for: ending) == ending)
        #expect(calls.withLock { $0 } == 2)
        // Past its expiry the token cannot carry the request.
        now.addTimeInterval(2 * 86400)
        await #expect(throws: URLError.self) { try await renewer.session(for: ending) }
    }

    @Test func aSignOutDuringRenewalStaysSignedOut() async throws {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let ending = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(86400)), refresh: "r1")
        let store = RenewalTestStorage(ending)
        let renewer = BrowserAuthSessionRenewer(store: store, now: { now }, didRenew: { _ in }) { [store] _ in
            await MainActor.run { store.clearSession() }
            return renewalSession(token: "new", refresh: "r2")
        }

        await #expect(throws: BrowserSyncAccountError.signInRequired) {
            try await renewer.renewAfterRejection(of: ending)
        }
        #expect(store.loadSession() == nil)
    }

    @Test func thePullTheServerRefusedRunsAgainWithARenewedToken() async throws {
        let now = Date()
        let old = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(20 * 86400)), refresh: "r1")
        let new = renewalToken(expiresAt: now.addingTimeInterval(30 * 86400))
        let store = RenewalTestStorage(old)
        let client = renewalClient()
        var told = [BrowserAuthSession]()
        client.attachSessionRenewal(store: store) { told.append($0) }
        RenewalURLProtocol.respond([
            (401, #"{"error":"unauthorized"}"#),
            (201, renewalAnswer(token: new, refresh: "r2")),
            (201, #"{"cursor":0,"events":[],"supportedPushVersions":[2,3,4,5,6,7]}"#),
        ])

        _ = try await client.pull(cursor: 0, authSession: old)

        let requests = RenewalURLProtocol.requests
        #expect(requests.map(\.path) == ["/v1/sync/pull", "/v1/auth/refresh", "/v1/sync/pull"])
        #expect(requests[0].authorization == "Bearer \(old.accessToken)")
        #expect(try JSONSerialization.jsonObject(with: #require(requests[1].body)) as? [String: String]
            == ["refreshToken": "r1"])
        #expect(requests[2].authorization == "Bearer \(new)")
        #expect(store.loadSession()?.accessToken == new)
        #expect(store.loadSession()?.refreshToken == "r2")
        #expect(told.map(\.accessToken) == [new])
    }

    @Test func aSessionFromBeforeRefreshTokensGetsOneWithItsAccessTokenBeforeItsFirstRequest() async throws {
        let now = Date()
        let legacyToken = renewalToken(expiresAt: now.addingTimeInterval(-86400))
        let legacy = renewalSession(token: legacyToken, refresh: nil)
        let new = renewalToken(expiresAt: now.addingTimeInterval(30 * 86400))
        let store = RenewalTestStorage(legacy)
        let client = renewalClient()
        client.attachSessionRenewal(store: store) { _ in }
        RenewalURLProtocol.respond([
            (201, renewalAnswer(token: new, refresh: "r1")),
            (200, #"{"shares":[]}"#),
        ])

        #expect(try await client.listShares(authSession: legacy).isEmpty)

        let requests = RenewalURLProtocol.requests
        #expect(requests.map(\.path) == ["/v1/auth/refresh", "/v1/shares"])
        #expect(requests[1].query == "shareVersion=2&includeSplits=true")
        #expect(try JSONSerialization.jsonObject(with: #require(requests[0].body)) as? [String: String]
            == ["accessToken": legacyToken, "deviceID": legacy.deviceID])
        #expect(requests[1].authorization == "Bearer \(new)")
        #expect(store.loadSession()?.refreshToken == "r1")
    }

    @Test func splitPublicationAndImportUseTheTypedWireFormatAndKeepThePublicReadAnonymous() async throws {
        let session = renewalSession(token: "synthetic", refresh: "r")
        let client = renewalClient()
        let timeline = #""createdAt":"2026-12-09T10:00:00.000Z","updatedAt":"2026-12-09T10:00:00.000Z""#
        let publicURL = "https://renewal.example/s/AbCdEfGh12"
        let base = #""kind":"split","id":"AbCdEfGh12","title":"Pair""#
        let link = "{\(base),\(timeline),\"sourceID\":\"g\",\"itemCount\":2,\"url\":\"\(publicURL)\"}"
        let content = """
        {\(base),\(timeline),"shareURL":"\(
            publicURL
        )","orientation":"vertical","focusedIndex":1,"fractions":[0.25,0.75],
         "panes":[{"url":"https://a.example/","title":"First"},{"url":"https://b.example/"}]}
        """
        RenewalURLProtocol.respond([(201, link), (200, "{\"shares\":[\(link)]}"), (200, content), (204, "")])
        let split = try #require(coreShareReadSplit(json: content))
        let json = try #require(coreShareSplitRequest(sourceId: "g", split: split))
        let document = BrowserShareDocument(kind: .split, sourceID: "g", title: "Pair", json: json)
        let published = try await client.publishShare(.document(document), authSession: session)
        #expect(published.kind == .split && published.sourceID == "g" && published.itemCount == 2)
        #expect(try await client.listShares(authSession: session) == [published])
        let read = try await client.readShare(id: published.id)
        #expect(read.kind == .split && read.split == split)
        try await client.deleteShare(id: published.id, authSession: session)
        let requests = RenewalURLProtocol.requests
        try #require(requests.count == 4)
        #expect(requests.map(\.authorization) == ["Bearer synthetic", "Bearer synthetic", nil, "Bearer synthetic"])
        #expect(requests[1].query == "shareVersion=2&includeSplits=true")
        let sent = try #require(requests.first?.body)
        let dictionary = try #require(JSONSerialization.jsonObject(with: sent) as? NSDictionary)
        let expected = try #require(JSONSerialization.jsonObject(with: Data(json.utf8)) as? NSDictionary)
        #expect(dictionary == expected)
    }

    @Test func aRefusedRefreshLeavesTheRequestsOwnRefusal() async throws {
        let now = Date()
        let old = renewalSession(token: renewalToken(expiresAt: now.addingTimeInterval(20 * 86400)), refresh: "gone")
        let store = RenewalTestStorage(old)
        let client = renewalClient()
        client.attachSessionRenewal(store: store) { _ in }
        RenewalURLProtocol.respond([(401, #"{"error":"unauthorized"}"#), (401, #"{"error":"unauthorized"}"#)])

        await #expect(throws: BrowserShareError.signedOut) { try await client.listShares(authSession: old) }
        #expect(RenewalURLProtocol.requests.map(\.path) == ["/v1/shares", "/v1/auth/refresh"])
        #expect(store.loadSession() == old)
    }
}

// MARK: - Helpers

private let renewalServer = URL(string: "https://renewal.example")!

private func renewalSession(token: String, refresh: String?, device: String = "device-1") -> BrowserAuthSession {
    BrowserAuthSession(
        accessToken: token, userID: "user-1", userEmail: "a@example.test", deviceID: device,
        serverURL: renewalServer, refreshToken: refresh,
    )
}

/// An unsigned token shaped like the server's: only its `exp` is read here.
private func renewalToken(expiresAt date: Date) -> String {
    let payload = try! JSONSerialization.data(withJSONObject: ["sub": "user-1", "exp": Int(date.timeIntervalSince1970)])
    let encoded = payload.base64EncodedString()
        .replacingOccurrences(of: "+", with: "-")
        .replacingOccurrences(of: "/", with: "_")
        .replacingOccurrences(of: "=", with: "")
    return "eyJhbGciOiJIUzI1NiJ9.\(encoded).signature"
}

private func renewalAnswer(token: String, refresh: String) -> String {
    """
    {"accessToken":"\(token)","refreshToken":"\(refresh)","tokenType":"Bearer","expiresIn":2592000,
     "user":{"id":"user-1","email":"a@example.test"},
     "device":{"id":"device-1","name":"Mac","platform":"macOS","lastSeenAt":"2026-12-09T10:00:00.000Z"}}
    """
}

private func renewalClient() -> BrowserRemoteSyncClient {
    RenewalURLProtocol.reset()
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [RenewalURLProtocol.self]
    return BrowserRemoteSyncClient(
        configuration: BrowserSyncConfiguration(baseURL: renewalServer)!,
        session: URLSession(configuration: configuration),
    )
}

// MARK: - RenewalTestStorage

@MainActor private final class RenewalTestStorage: BrowserSyncAuthSessionStoring {
    private var session: BrowserAuthSession?

    init(_ session: BrowserAuthSession?) { self.session = session }

    func loadSession() -> BrowserAuthSession? { session }
    func saveSession(_ session: BrowserAuthSession) { self.session = session }
    func clearSession() { session = nil }
}

// MARK: - RenewalURLProtocol

/// Answers requests to renewal.example in order, one queued answer each.
private final class RenewalURLProtocol: URLProtocol, @unchecked Sendable {
    // MARK: Internal

    struct Recorded {
        let path: String?
        let query: String?
        let authorization: String?
        let body: Data?
    }

    // MARK: Private

    private struct State {
        var answers = [(Int, String)]()
        var requests = [Recorded]()
    }

    private static let state = BrowserMutex(State())

    // MARK: Internal

    static var requests: [Recorded] { state.withLock { $0.requests } }

    override class func canInit(with request: URLRequest) -> Bool { request.url?.host == "renewal.example" }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let recorded = Recorded(
            path: request.url?.path,
            query: request.url?.query,
            authorization: request.value(forHTTPHeaderField: "Authorization"),
            body: request.readTestBody(),
        )
        let (statusCode, body) = Self.state.withLock { state in
            state.requests.append(recorded)
            return state.answers.isEmpty ? (500, "{}") : state.answers.removeFirst()
        }
        let response = HTTPURLResponse(
            url: request.url!, statusCode: statusCode, httpVersion: "HTTP/1.1",
            headerFields: ["Content-Type": "application/json"],
        )!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}

    static func reset() { state.withLock { $0 = State() } }
    static func respond(_ answers: [(Int, String)]) { state.withLock { $0.answers = answers } }
}
