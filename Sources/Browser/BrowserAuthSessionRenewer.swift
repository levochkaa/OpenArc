// BrowserAuthSessionRenewer.swift

import Foundation

// MARK: - BrowserAuthSessionRenewer

/// Keeps a signed-in device's access token current, so an account stays signed in for as long as the device uses
/// it. The server's access tokens last 30 days; this renews one in its last week, before the first request that
/// needs it, and again whenever the server refuses one. Renewal sends the refresh token (or, for a session signed in
/// before refresh tokens, the access token, which gets the first one) and keeps the answer in the keychain.
@MainActor final class BrowserAuthSessionRenewer {
    // MARK: Private

    /// After a renewal failed while the token still worked, the next try waits this long.
    private static let retryDelay: TimeInterval = 5 * 60

    private let store: any BrowserSyncAuthSessionStoring
    private let didRenew: @MainActor (BrowserAuthSession) -> Void
    private let refresh: (BrowserAuthSession) async throws -> BrowserAuthSession
    private let now: @MainActor () -> Date
    /// One renewal at a time: every request waiting on it gets its answer.
    private var running: Task<BrowserAuthSession, Error>?
    private var nextAttempt: Date?

    // MARK: Internal

    init(
        store: any BrowserSyncAuthSessionStoring,
        now: @escaping @MainActor () -> Date = Date.init,
        didRenew: @escaping @MainActor (BrowserAuthSession) -> Void,
        refresh: @escaping (BrowserAuthSession) async throws -> BrowserAuthSession,
    ) {
        self.store = store
        self.now = now
        self.didRenew = didRenew
        self.refresh = refresh
    }

    /// The session a request sends: the keychain's copy of this device (newer tokens than a caller may hold),
    /// renewed first when its access token is near its end or it has no refresh token yet. While its token still
    /// works, a renewal that fails leaves it as it is.
    func session(for session: BrowserAuthSession) async throws -> BrowserAuthSession {
        let current = latest(session)
        let date = now()
        guard current.needsRenewal(at: date), nextAttempt.map({ $0 <= date }) ?? true else { return current }
        do {
            return try await renew(current)
        } catch {
            // The current token still works: requests go on with it, and the next renewal waits a while.
            nextAttempt = date.addingTimeInterval(Self.retryDelay)
            if current.accessTokenExpiry.map({ $0 > date }) ?? true { return current }
            throw error
        }
    }

    /// After the server refused `rejected`'s access token: a newer one another request already got, or a renewed one.
    func renewAfterRejection(of rejected: BrowserAuthSession) async throws -> BrowserAuthSession {
        let current = latest(rejected)
        if current.accessToken != rejected.accessToken { return current }
        // Neither a refresh token nor a token the server signed (only test doubles send one): nothing to renew with.
        guard current.refreshToken != nil || current.accessTokenExpiry != nil else {
            throw BrowserSyncAccountError.signInRequired
        }
        return try await renew(current)
    }

    // MARK: Private

    private func latest(_ session: BrowserAuthSession) -> BrowserAuthSession {
        guard let stored = store.loadSession(), stored.isSameSession(as: session) else { return session }
        return stored
    }

    private func renew(_ session: BrowserAuthSession) async throws -> BrowserAuthSession {
        if let running {
            return try await running.value
        }
        let refresh = refresh
        let task = Task { try await refresh(session) }
        running = task
        defer { running = nil }
        let renewed = try await task.value
        // A sign-out, or another account, while the server answered keeps the keychain as it is now.
        guard let stored = store.loadSession(), stored.isSameSession(as: renewed) else {
            throw BrowserSyncAccountError.signInRequired
        }
        try store.saveSession(renewed)
        nextAttempt = nil
        didRenew(renewed)
        return renewed
    }
}
