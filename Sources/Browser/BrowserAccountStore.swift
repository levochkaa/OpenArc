// BrowserAccountStore.swift

import Combine
import Foundation
import OpenAPIRuntime

// MARK: - BrowserAppleIdentityProviding

/// Native Sign in with Apple, which only apps from the App Store can use.
@MainActor protocol BrowserAppleIdentityProviding: AnyObject {
    func requestIdentityToken() async throws -> String
    func requestCredential() async throws -> BrowserAppleCredential
}

/// Providers that only return an identity token, like test doubles.
extension BrowserAppleIdentityProviding {
    func requestCredential() async throws -> BrowserAppleCredential {
        try await BrowserAppleCredential(identityToken: requestIdentityToken())
    }
}

// MARK: - BrowserAppleCredential

/// What native Sign in with Apple returns. The server redeems the
/// authorization code for a refresh token, which it revokes when the account
/// is deleted.
struct BrowserAppleCredential: Equatable {
    let identityToken: String
    var authorizationCode: String?
}

// MARK: - BrowserWebSignInPresenting

/// Runs a provider's sign-in page and returns the URL it ends at, for
/// example an ASWebAuthenticationSession.
@MainActor protocol BrowserWebSignInPresenting: AnyObject {
    /// Throws `BrowserWebSignInError.cancelled` when the user closes it.
    func signIn(at url: URL, callbackScheme: String) async throws -> URL
    func cancel()
}

// MARK: - BrowserSyncSuccessRelay

/// Carries a sync round trip's success from the sync service to the account
/// store, which is made after it.
@MainActor final class BrowserSyncSuccessRelay {
    weak var accountStore: BrowserAccountStore?
}

// MARK: - BrowserWebSignInError

enum BrowserWebSignInError: Error, Equatable {
    case cancelled
}

// MARK: - BrowserAccountAuthenticating

@MainActor protocol BrowserAccountAuthenticating: AnyObject {
    var baseURL: URL { get }
    func authenticateWithApple(
        identityToken: String, deviceName: String, devicePlatform: String,
    ) async throws -> BrowserAuthSession
    func authenticateWithApple(
        identityToken: String, authorizationCode: String?, deviceName: String, devicePlatform: String,
    ) async throws -> BrowserAuthSession
    /// Deletes the signed-in account and everything the server keeps for it.
    func deleteAccount(authSession: BrowserAuthSession) async throws
    func signInProviders() async throws -> [BrowserAccountProvider]
    func exchangeWebSignIn(
        code: String, codeVerifier: String, deviceName: String, devicePlatform: String,
    ) async throws -> BrowserAuthSession
    func startEmailSignIn(email: String) async throws -> BrowserEmailSignInCode
    func verifyEmailSignIn(
        email: String, code: String, deviceName: String, devicePlatform: String,
    ) async throws -> BrowserAuthSession
    /// The ways to sign in to the account; nil from a server that cannot change them.
    func signInMethods(authSession: BrowserAuthSession) async throws -> BrowserSignInMethods?
    /// Adds the provider whose page, started for linking, ended with this code.
    func linkWebSignIn(
        code: String, codeVerifier: String, authSession: BrowserAuthSession,
    ) async throws -> BrowserSignInMethods
    func linkApple(
        _ credential: BrowserAppleCredential, authSession: BrowserAuthSession,
    ) async throws -> BrowserSignInMethods
    func unlink(
        _ provider: BrowserAccountProvider, authSession: BrowserAuthSession,
    ) async throws -> BrowserSignInMethods
}

/// Clients that only offer native Sign in with Apple, like test doubles.
extension BrowserAccountAuthenticating {
    func authenticateWithApple(
        identityToken: String, authorizationCode _: String?, deviceName: String, devicePlatform: String,
    ) async throws -> BrowserAuthSession {
        try await authenticateWithApple(
            identityToken: identityToken, deviceName: deviceName, devicePlatform: devicePlatform,
        )
    }

    func deleteAccount(authSession _: BrowserAuthSession) throws {
        throw BrowserAccountSignInError.notConfigured
    }

    func signInProviders() -> [BrowserAccountProvider] { [.apple] }

    func exchangeWebSignIn(
        code _: String, codeVerifier _: String, deviceName _: String, devicePlatform _: String,
    ) throws -> BrowserAuthSession {
        throw BrowserAccountSignInError.notConfigured
    }

    func startEmailSignIn(email _: String) throws -> BrowserEmailSignInCode {
        throw BrowserAccountSignInError.notConfigured
    }

    func verifyEmailSignIn(
        email _: String, code _: String, deviceName _: String, devicePlatform _: String,
    ) throws -> BrowserAuthSession {
        throw BrowserAccountSignInError.notConfigured
    }

    func signInMethods(authSession _: BrowserAuthSession) -> BrowserSignInMethods? { nil }

    func linkWebSignIn(
        code _: String, codeVerifier _: String, authSession _: BrowserAuthSession,
    ) throws -> BrowserSignInMethods {
        throw BrowserAccountSignInError.notConfigured
    }

    func linkApple(
        _: BrowserAppleCredential, authSession _: BrowserAuthSession,
    ) throws -> BrowserSignInMethods {
        throw BrowserAccountSignInError.notConfigured
    }

    func unlink(_: BrowserAccountProvider, authSession _: BrowserAuthSession) throws -> BrowserSignInMethods {
        throw BrowserAccountSignInError.notConfigured
    }
}

// MARK: - BrowserRemoteSyncClient + BrowserAccountAuthenticating

extension BrowserRemoteSyncClient: BrowserAccountAuthenticating {}

// MARK: - BrowserAccountProvider

/// A sign-in method the server offers.
enum BrowserAccountProvider: String, CaseIterable {
    case apple
    case google
    case github
    case email

    // MARK: Internal

    /// Signs in through the provider's web page rather than a code by email.
    var isWeb: Bool { self != .email }
}

// MARK: - BrowserSignInMethods

/// The ways to sign in to the signed-in account.
struct BrowserSignInMethods: Equatable {
    struct Linked: Equatable {
        let provider: BrowserAccountProvider
        var email: String?
        /// Another way to sign in stays without it.
        let canUnlink: Bool
    }

    /// The address a code signs in with, always available.
    var email: String?
    let linked: [Linked]

    func linked(_ provider: BrowserAccountProvider) -> Linked? { linked.first { $0.provider == provider } }
}

// MARK: - BrowserEmailSignInCode

/// A code the server emailed, in seconds from when it answered.
struct BrowserEmailSignInCode: Equatable {
    let expiresIn: Int
    let resendIn: Int
}

// MARK: - BrowserEmailSignInRequest

/// The email a code was sent to, while the user types it.
struct BrowserEmailSignInRequest: Equatable {
    let email: String
    let resendAt: Date
}

// MARK: - BrowserSignInChallenge

/// PKCE (RFC 7636): only the app that started a web sign-in, which keeps the
/// verifier, can exchange the code the browser comes back with.
struct BrowserSignInChallenge: Equatable {
    let verifier: String

    /// Base64url SHA-256 of the verifier, without padding.
    var challenge: String {
        coreAccountChallenge(verifier: verifier)
    }

    /// 32 random bytes, which encode to 43 characters.
    static func random() -> Self {
        Self(verifier: coreAccountRandomVerifier())
    }
}

// MARK: - BrowserAccountSignInError

enum BrowserAccountSignInError: LocalizedError, Equatable {
    case notConfigured
    case tooManyRequests
    case invalidEmail
    case invalidCode
    case signInExpired
    case providerFailed
    /// The provider, or its email, signs in to another account.
    case methodTaken
    case lastMethod
    case server(statusCode: Int, message: String?)

    // MARK: Internal

    var errorDescription: String? {
        switch self {
        case .methodTaken: BrowserStrings.syncAccountMethodTaken
        case .lastMethod: BrowserStrings.syncAccountMethodLastWay
        case .notConfigured: BrowserStrings.syncAccountMethodUnavailable
        case .tooManyRequests: BrowserStrings.syncAccountTooManyRequests
        case .invalidEmail: BrowserStrings.syncAccountInvalidEmail
        case .invalidCode: BrowserStrings.syncAccountInvalidCode
        case .signInExpired: BrowserStrings.syncAccountSignInExpired
        case .providerFailed: BrowserStrings.syncAccountProviderFailed
        case .server(_, let message): message ?? BrowserStrings.syncAccountProviderFailed
        }
    }
}

// MARK: - BrowserAccountDeletionError

enum BrowserAccountDeletionError: LocalizedError, Equatable {
    /// The access token expired or was revoked; the account may still exist.
    case signInRequired
    case tooManyRequests
    case offline
    case server(statusCode: Int, message: String?)

    // MARK: Internal

    var errorDescription: String? {
        switch self {
        case .signInRequired: BrowserStrings.syncAccountDeleteSignInAgain
        case .tooManyRequests: BrowserStrings.syncAccountTooManyRequests
        case .offline: BrowserStrings.syncServerUnreachable
        case .server(_, let message): message ?? BrowserStrings.syncAccountDeleteFailed
        }
    }

    /// Network failures read as offline; the server's errors keep their meaning.
    static func from(_ error: Error) -> Self {
        if let error = error as? Self {
            return error
        }
        if BrowserSyncErrorMessage.underlying(error) is URLError {
            return .offline
        }
        return .server(statusCode: 0, message: nil)
    }
}

// MARK: - BrowserSyncErrorMessage

/// What a failed request to the sync server tells the user. The generated
/// client's own description names the operation, the transport and the whole
/// `NSError`, which reads as a crash report.
enum BrowserSyncErrorMessage {
    static func describe(_ error: Error) -> String {
        let error = underlying(error)
        if error is URLError {
            return BrowserStrings.syncServerUnreachable
        }
        return error.localizedDescription
    }

    static func underlying(_ error: Error) -> Error {
        (error as? ClientError)?.underlyingError ?? error
    }
}

// MARK: - BrowserAppleSignInError

enum BrowserAppleSignInError: Error {
    case missingIdentityToken
}

// MARK: - BrowserAccountStore

@MainActor final class BrowserAccountStore: ObservableObject {
    // MARK: Private

    /// One sign-in, superseded when another starts or the user cancels.
    private struct SignInAttempt {
        let generation: UInt64
        let client: any BrowserAccountAuthenticating
        let coordinator: any BrowserAccountSyncControlling
    }

    // MARK: Internal

    /// The scheme a web sign-in ends at: `openarc-auth://callback?code=…`.
    static let webSignInCallbackScheme = "openarc-auth"

    @Published private(set) var session: BrowserAuthSession?
    @Published private(set) var isSigningIn = false
    @Published private(set) var isDeletingAccount = false
    @Published private(set) var lastError: String?
    @Published private(set) var bindingState: BrowserSyncBindingState? {
        didSet {
            if bindingState != .enabled { failingPhases.removeAll() }
        }
    }

    /// The sign-in methods the server offers, once loaded.
    @Published private(set) var providers: [BrowserAccountProvider]?
    /// The ways to sign in to this account, once loaded; nil while signed out
    /// and on a server that cannot change them.
    @Published private(set) var signInMethods: BrowserSignInMethods?
    /// The email a code was sent to, while the user types the code.
    @Published private(set) var emailSignIn: BrowserEmailSignInRequest?
    /// Whether the server will send another code to `emailSignIn`.
    @Published private(set) var canResendEmailCode = false
    /// When this run last finished a sync round trip with the server.
    @Published private(set) var lastSyncDate: Date?

    private var failingPhases = Set<BrowserSyncFailurePhase>()

    private let syncClient: (any BrowserAccountAuthenticating)?
    private let authSessionStore: any BrowserSyncAuthSessionStoring
    private let syncCoordinator: (any BrowserAccountSyncControlling)?
    private let appleSignInService: (any BrowserAppleIdentityProviding)?
    private let webSignInService: (any BrowserWebSignInPresenting)?
    private let deviceIdentity: BrowserSyncDeviceIdentity
    /// Signing in turns sync on for the profile without asking.
    private let enablesSyncOnSignIn: Bool
    private var signInGeneration: UInt64 = 0
    private var resendTask: Task<Void, Never>?

    var isConfigured: Bool { syncClient != nil && syncCoordinator != nil }
    var isAuthenticated: Bool { session != nil }
    var unavailableMessage: String {
        syncClient == nil ? BrowserStrings.syncAccountServerNotConfigured : BrowserStrings.syncAccountUnavailable
    }

    init(
        syncClient: (any BrowserAccountAuthenticating)?,
        authSessionStore: any BrowserSyncAuthSessionStoring,
        syncCoordinator: (any BrowserAccountSyncControlling)?,
        appleSignInService: (any BrowserAppleIdentityProviding)? = nil,
        webSignInService: (any BrowserWebSignInPresenting)? = nil,
        deviceIdentity: BrowserSyncDeviceIdentity,
        enablesSyncOnSignIn: Bool = false,
    ) {
        self.enablesSyncOnSignIn = enablesSyncOnSignIn
        self.syncClient = syncClient
        self.authSessionStore = authSessionStore
        self.syncCoordinator = syncCoordinator
        self.appleSignInService = appleSignInService
        self.webSignInService = webSignInService
        self.deviceIdentity = deviceIdentity
        (syncClient as? BrowserRemoteSyncClient)?.attachSessionRenewal(store: authSessionStore) { [weak self] renewed in
            self?.sessionDidRenew(renewed)
        }
        guard let syncClient, let syncCoordinator else { return }
        do {
            // A failed Keychain removal must not silently sign back in at launch.
            guard try !syncCoordinator.requiresSignIn() else {
                self.lastError = BrowserStrings.syncAccountSignInAgain
                return
            }
            guard let cached = authSessionStore.loadSession() else { return }
            guard cached.belongs(to: syncClient.baseURL) else {
                self.lastError = BrowserStrings.syncAccountSignInAgain
                return
            }
            var state = try syncCoordinator.bindingState(for: cached)
            if enablesSyncOnSignIn, state == .needsConsent {
                try syncCoordinator.enableSync(for: cached)
                state = try syncCoordinator.bindingState(for: cached)
            }
            self.session = cached
            self.bindingState = state
            if state != .paused {
                syncCoordinator.accountSessionDidChange(cached)
            }
        } catch {
            self.lastError = error.localizedDescription
        }
    }

    static func webSignInURL(
        baseURL: URL,
        provider: BrowserAccountProvider,
        challenge: BrowserSignInChallenge,
    ) -> URL? {
        coreAccountWebSignInUrl(
            baseUrl: baseURL.absoluteString,
            provider: provider.rawValue,
            verifier: challenge.verifier,
        ).flatMap(URL.init(string:))
    }

    /// The page that adds a provider to the account instead of signing in.
    static func webLinkURL(
        baseURL: URL,
        provider: BrowserAccountProvider,
        challenge: BrowserSignInChallenge,
    ) -> URL? {
        coreAccountWebLinkUrl(
            baseUrl: baseURL.absoluteString,
            provider: provider.rawValue,
            verifier: challenge.verifier,
        ).flatMap(URL.init(string:))
    }

    /// The one-time code from `openarc-auth://callback?code=…`. A refusal on
    /// the provider's page ends the sign-in like closing it.
    static func code(fromWebSignInCallback url: URL) throws -> String {
        do {
            return try coreAccountWebSignInCode(callbackUrl: url.absoluteString)
        } catch CoreWebSignInCallbackError.Cancelled {
            throw BrowserWebSignInError.cancelled
        } catch CoreWebSignInCallbackError.Expired {
            throw BrowserAccountSignInError.signInExpired
        } catch {
            throw BrowserAccountSignInError.providerFailed
        }
    }

    func loadProviders() async {
        guard let syncClient else { return }
        do {
            providers = try await syncClient.signInProviders()
        } catch {
            lastError = BrowserSyncErrorMessage.describe(error)
        }
    }

    /// Native Sign in with Apple, on iPhone and iPad.
    func signInWithApple() async {
        guard let attempt = beginSignIn() else { return }
        defer { endSignIn(attempt) }
        do {
            guard let appleSignInService else { throw BrowserAccountSignInError.notConfigured }
            let credential = try await appleSignInService.requestCredential()
            guard isCurrent(attempt) else { return }
            let session = try await attempt.client.authenticateWithApple(
                identityToken: credential.identityToken,
                authorizationCode: credential.authorizationCode,
                deviceName: deviceIdentity.name,
                devicePlatform: deviceIdentity.platform,
            )
            guard isCurrent(attempt) else { return }
            try completeSignIn(with: session, attempt: attempt)
        } catch {
            fail(error, attempt: attempt)
        }
    }

    /// Signs in on the provider's web page, then exchanges the code it ends
    /// with for a session.
    func signIn(with provider: BrowserAccountProvider) async {
        guard provider.isWeb, let attempt = beginSignIn() else { return }
        defer { endSignIn(attempt) }
        do {
            let challenge = BrowserSignInChallenge.random()
            guard let webSignInService,
                  let url = Self.webSignInURL(baseURL: attempt.client.baseURL, provider: provider, challenge: challenge)
            else { throw BrowserAccountSignInError.notConfigured }
            let callback = try await webSignInService.signIn(at: url, callbackScheme: Self.webSignInCallbackScheme)
            guard isCurrent(attempt) else { return }
            let session = try await attempt.client.exchangeWebSignIn(
                code: Self.code(fromWebSignInCallback: callback),
                codeVerifier: challenge.verifier,
                deviceName: deviceIdentity.name,
                devicePlatform: deviceIdentity.platform,
            )
            guard isCurrent(attempt) else { return }
            try completeSignIn(with: session, attempt: attempt)
        } catch {
            fail(error, attempt: attempt)
        }
    }

    /// The ways to sign in and the providers the server can add. A failure
    /// leaves what is shown: signing in and syncing do not need it.
    func loadSignInMethods() async {
        guard let session, let syncClient, !isSigningIn else { return }
        let generation = signInGeneration
        guard let methods = try? await syncClient.signInMethods(authSession: session) else { return }
        let offered = if let providers { providers } else { try? await syncClient.signInProviders() }
        // An answer from before a change, or for another account, would undo it.
        guard generation == signInGeneration, self.session?.isSameSession(as: session) == true else { return }
        providers = offered ?? providers
        signInMethods = methods
    }

    /// Adds a provider to the signed-in account: Apple natively where the
    /// platform offers it, the others on their web page.
    func link(_ provider: BrowserAccountProvider) async {
        guard provider.isWeb else { return }
        await changeSignInMethods { [self] client, session in
            if provider == .apple, let appleSignInService {
                return try await client.linkApple(appleSignInService.requestCredential(), authSession: session)
            }
            let challenge = BrowserSignInChallenge.random()
            guard let webSignInService,
                  let url = Self.webLinkURL(baseURL: client.baseURL, provider: provider, challenge: challenge)
            else { throw BrowserAccountSignInError.notConfigured }
            let callback = try await webSignInService.signIn(at: url, callbackScheme: Self.webSignInCallbackScheme)
            return try await client.linkWebSignIn(
                code: Self.code(fromWebSignInCallback: callback),
                codeVerifier: challenge.verifier,
                authSession: session,
            )
        }
    }

    /// Removes a provider. The server keeps the last way to sign in.
    func unlink(_ provider: BrowserAccountProvider) async {
        await changeSignInMethods { client, session in try await client.unlink(provider, authSession: session) }
    }

    /// Asks the server to email a sign-in code, then waits for it.
    func requestEmailCode(email: String) async {
        guard let email = coreAccountSignInEmail(email: email) else {
            lastError = BrowserStrings.syncAccountInvalidEmail
            return
        }
        guard let attempt = beginSignIn() else { return }
        defer { endSignIn(attempt) }
        do {
            let code = try await attempt.client.startEmailSignIn(email: email)
            guard isCurrent(attempt) else { return }
            showEmailCodeEntry(email: email, resendIn: code.resendIn)
        } catch {
            fail(error, attempt: attempt)
        }
    }

    func signIn(email: String, code: String) async {
        // Codes pasted from the email may carry spaces.
        guard let code = coreAccountSignInCode(code: code) else {
            lastError = BrowserStrings.syncAccountInvalidCode
            return
        }
        guard let attempt = beginSignIn() else { return }
        defer { endSignIn(attempt) }
        do {
            let session = try await attempt.client.verifyEmailSignIn(
                email: email,
                code: code,
                deviceName: deviceIdentity.name,
                devicePlatform: deviceIdentity.platform,
            )
            guard isCurrent(attempt) else { return }
            try completeSignIn(with: session, attempt: attempt)
        } catch {
            fail(error, attempt: attempt)
        }
    }

    /// Back to entering an email.
    func cancelEmailSignIn() {
        cancelSignIn()
        clearEmailSignIn()
        lastError = nil
    }

    func enableSync() {
        guard let session, let syncCoordinator else { return }
        do {
            try syncCoordinator.enableSync(for: session)
            bindingState = try syncCoordinator.bindingState(for: session)
            lastError = nil
            syncCoordinator.accountSessionDidChange(session)
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// Invalidates the sign-in request and a dispatched server exchange. The
    /// platform provider owns dismissing its authorization presentation.
    func cancelSignIn() {
        signInGeneration &+= 1
        isSigningIn = false
        webSignInService?.cancel()
    }

    /// The Sync switch: on adopts or resumes the profile, off pauses it.
    func setSyncEnabled(_ enabled: Bool) {
        switch coreAccountSyncSwitchAction(enabled: enabled, state: bindingState?.core) {
        case .enable: enableSync()
        case .resume: resumeSync()
        case .pause: pauseSync()
        case .nothing: break
        }
    }

    /// Retries share a single notice until every failing direction recovers.
    func shouldNotifySyncFailure(_ phase: BrowserSyncFailurePhase) -> Bool {
        guard bindingState == .enabled, isAuthenticated else { return false }
        let first = failingPhases.isEmpty
        failingPhases.insert(phase)
        return first
    }

    func syncDidSucceed(_ phase: BrowserSyncFailurePhase, at date: Date = Date()) {
        failingPhases.remove(phase)
        lastSyncDate = date
    }

    func pauseSync() {
        guard let session, let syncCoordinator, bindingState == .enabled else { return }
        cancelSignIn()
        do {
            try syncCoordinator.suspendSync()
            bindingState = try syncCoordinator.bindingState(for: session)
            lastError = nil
        } catch {
            lastError = error.localizedDescription
        }
    }

    func resumeSync() {
        guard let session, let syncCoordinator else { return }
        do {
            try syncCoordinator.resumeSync(for: session)
            bindingState = try syncCoordinator.bindingState(for: session)
            lastError = nil
            syncCoordinator.accountSessionDidChange(session)
        } catch {
            lastError = error.localizedDescription
        }
    }

    func signOut() {
        cancelSignIn()
        clearEmailSignIn()
        syncCoordinator?.accountSessionDidChange(nil)
        session = nil
        bindingState = nil
        signInMethods = nil
        lastError = nil
        // Require fresh authentication before removing credentials; preserve ownership and cursor.
        // Attempt both writes so either successful operation prevents auto-resume.
        var failures = [String]()
        do {
            try syncCoordinator?.signOut()
        } catch {
            failures.append(error.localizedDescription)
        }
        do {
            try authSessionStore.clearSession()
        } catch {
            failures.append(error.localizedDescription)
        }
        if !failures.isEmpty {
            lastError = failures.joined(separator: "\n")
        }
    }

    /// Deletes the account on the server, then signs out here and unbinds
    /// this profile from it. Spaces, tabs and Boosts on this device stay, and
    /// stop syncing. On failure the account stays signed in, `lastError` says
    /// why, and sync goes on. Returns whether the account is gone.
    @discardableResult func deleteAccount() async -> Bool {
        guard let session, let syncClient, !isDeletingAccount else { return false }
        cancelSignIn()
        clearEmailSignIn()
        isDeletingAccount = true
        lastError = nil
        defer { isDeletingAccount = false }
        // Nothing may reach the server while it deletes; a push or pull that
        // returns after deletion would find no account.
        syncCoordinator?.accountSessionDidChange(nil)
        do {
            try await syncClient.deleteAccount(authSession: session)
        } catch {
            if self.session?.isSameSession(as: session) == true, bindingState == .enabled {
                syncCoordinator?.accountSessionDidChange(session)
            }
            lastError = BrowserAccountDeletionError.from(error).localizedDescription
            return false
        }
        forgetDeletedAccount()
        return true
    }

    /// The transport renewed this device's tokens and saved them; the account stays as it is.
    private func sessionDidRenew(_ renewed: BrowserAuthSession) {
        guard let session, session.isSameSession(as: renewed) else { return }
        self.session = renewed
    }

    private func changeSignInMethods(
        _ change: @MainActor (any BrowserAccountAuthenticating, BrowserAuthSession) async throws -> BrowserSignInMethods,
    ) async {
        guard let session, let attempt = beginSignIn() else { return }
        do {
            let methods = try await change(attempt.client, session)
            guard isCurrent(attempt) else { return }
            signInMethods = methods
            endSignIn(attempt)
        } catch {
            fail(error, attempt: attempt)
            endSignIn(attempt)
            // Another device may have changed them.
            if isCurrent(attempt), error is BrowserAccountSignInError { await loadSignInMethods() }
        }
    }

    /// Nil while another sign-in runs or sync is unavailable.
    private func beginSignIn() -> SignInAttempt? {
        guard !isSigningIn, !isDeletingAccount else { return nil }
        guard let syncClient, let syncCoordinator else {
            lastError = unavailableMessage
            return nil
        }
        isSigningIn = true
        lastError = nil
        signInGeneration &+= 1
        return SignInAttempt(generation: signInGeneration, client: syncClient, coordinator: syncCoordinator)
    }

    private func isCurrent(_ attempt: SignInAttempt) -> Bool {
        attempt.generation == signInGeneration
    }

    private func endSignIn(_ attempt: SignInAttempt) {
        if isCurrent(attempt) {
            isSigningIn = false
        }
    }

    /// What every sign-in method does with the session the server issued.
    private func completeSignIn(with session: BrowserAuthSession, attempt: SignInAttempt) throws {
        guard session.belongs(to: attempt.client.baseURL) else { throw BrowserSyncAccountError.serverChanged }
        let state = try attempt.coordinator.bindingState(for: session)
        guard state != .differentAccount else { throw BrowserSyncAccountError.differentAccount }
        try authSessionStore.saveSession(session)
        try attempt.coordinator.completeAuthentication(for: session)
        self.session = session
        signInMethods = nil
        bindingState = try attempt.coordinator.bindingState(for: session)
        if enablesSyncOnSignIn, bindingState == .needsConsent {
            // Signing in is the consent; a profile that cannot start syncing
            // still signs in and offers Enable.
            do {
                try attempt.coordinator.enableSync(for: session)
                bindingState = try attempt.coordinator.bindingState(for: session)
            } catch {
                lastError = error.localizedDescription
            }
        }
        attempt.coordinator.accountSessionDidChange(session)
        clearEmailSignIn()
    }

    /// The account no longer exists: the profile forgets it, so a later
    /// sign-in, which makes a new account, can sync the profile again.
    private func forgetDeletedAccount() {
        session = nil
        bindingState = nil
        signInMethods = nil
        lastSyncDate = nil
        var failures = [String]()
        do {
            try syncCoordinator?.forgetAccount { [authSessionStore] in try authSessionStore.clearSession() }
        } catch {
            // Never leave a token this profile could sign back in with.
            failures.append(error.localizedDescription)
            try? syncCoordinator?.signOut()
            do {
                try authSessionStore.clearSession()
            } catch {
                failures.append(error.localizedDescription)
            }
        }
        lastError = failures.isEmpty ? nil : failures.joined(separator: "\n")
    }

    /// Closing the sign-in page is not an error.
    private func fail(_ error: Error, attempt: SignInAttempt) {
        guard isCurrent(attempt), error as? BrowserWebSignInError != .cancelled else { return }
        lastError = BrowserSyncErrorMessage.describe(error)
    }

    private func showEmailCodeEntry(email: String, resendIn: Int) {
        emailSignIn = BrowserEmailSignInRequest(
            email: email,
            resendAt: Date().addingTimeInterval(TimeInterval(max(resendIn, 0))),
        )
        resendTask?.cancel()
        canResendEmailCode = resendIn <= 0
        guard resendIn > 0 else { return }
        resendTask = Task { [weak self] in
            try? await Task.browserSleep(for: .seconds(resendIn))
            guard !Task.isCancelled else { return }
            self?.canResendEmailCode = true
        }
    }

    private func clearEmailSignIn() {
        resendTask?.cancel()
        resendTask = nil
        emailSignIn = nil
        canResendEmailCode = false
    }
}
