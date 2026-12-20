// BrowserSQLiteSessionStore.swift

import CoreGraphics
import Foundation
import GRDB
import OSLog

// MARK: - BrowserSyncExpiryCandidateCursor

struct BrowserSyncExpiryCandidateCursor: Hashable {
    let serverSeq: Int
    let entityID: String
}

// MARK: - BrowserSQLiteSessionStore

/// The profile's database, kept by the Rust core (`store`): the session, its preferences, the archive,
/// notes and the sync state, with the schema and migrations GRDB gave the file. Every write is one
/// transaction; calls run one at a time.
final class BrowserSQLiteSessionStore: BrowserTabSessionSnapshotStoring, BrowserSessionPreferencesStoring,
    BrowserTabArchiveStoring, BrowserSyncOwnershipReading
{
    // MARK: Private

    private enum Key {
        static let selectedTabIndex = "browser.session.selectedTabIndex"
        static let selectedSpaceIndex = "browser.session.selectedSpaceIndex"
        static let sidebarWidth = "browser.session.sidebarWidth"
        static let temporaryTabLifetime = "browser.settings.temporaryTabLifetime"
        static let localAutomaticTabArchivalOff = "browser.settings.localAutomaticTabArchivalOff"
        static let syncCursor = "browser.sync.cursor"
    }

    /// Builds an imported session inside the import's transaction, keeping the app's own error.
    private final class SessionImport: CoreSessionImport, @unchecked Sendable {
        let make: (BrowserTabSessionSnapshot?) throws -> BrowserTabSessionSnapshot
        var failure: Error?

        init(make: @escaping (BrowserTabSessionSnapshot?) throws -> BrowserTabSessionSnapshot) {
            self.make = make
        }

        func snapshot(stored: CoreSessionSnapshot?) throws -> CoreSessionSnapshot {
            do {
                return try make(stored.map(BrowserTabSessionSnapshot.init)).core
            } catch {
                failure = error
                throw CoreStoreError.ImportFailed
            }
        }
    }

    // MARK: Internal

    static let databaseFileName = "OpenArc.sqlite"

    private static let logger = Logger(
        subsystem: Bundle.main.bundleIdentifier ?? "com.levochkaa.OpenArc",
        category: "SQLiteSession",
    )

    let core: CoreSessionStore

    init(databaseURL: URL) throws {
        self.core = try Self.call {
            try CoreSessionStore(
                path: databaseURL.path, defaultSpaceTitle: BrowserSyncOutboxProjection.defaultSpaceTitle,
            )
        }
    }

    /// The app's error for a core one: sync, queue, archive and SQLite errors keep their types.
    static func mapped(_ error: Error) -> Error {
        guard let error = error as? CoreStoreError else { return error }
        switch error {
        case .OwnerNotBound: return BrowserSyncStoreError.ownerNotBound
        case .OwnerMismatch: return BrowserSyncStoreError.ownerMismatch
        case .InvalidCursor: return BrowserSyncStoreError.invalidCursor
        case .InvalidStoredOwner: return BrowserSyncStoreError.invalidStoredOwner
        case .AuthenticationRequired: return BrowserSyncStoreError.authenticationRequired
        case .InvalidAuthenticationState: return BrowserSyncStoreError.invalidAuthenticationState
        case .UnsupportedProtocolVersion(let version):
            return BrowserSyncQueueError.unsupportedProtocolVersion(Int(version))
        case .ProtocolVersionMismatch: return BrowserSyncQueueError.protocolVersionMismatch
        case .InvalidMutationIdentity: return BrowserSyncQueueError.invalidMutationIdentity
        case .MutationTooLarge: return BrowserSyncQueueError.mutationTooLarge
        case .BootstrapRequiresLegacyDrain: return BrowserSyncQueueError.bootstrapRequiresLegacyDrain
        case .ExpiryBootstrapRequired: return BrowserSyncQueueError.expiryBootstrapRequired
        case .MutationIdentityConflict: return BrowserSyncQueueError.mutationIdentityConflict
        case .InvalidLimit: return BrowserSyncOutboxError.invalidLimit
        case .InvalidEvent: return BrowserSyncOutboxError.invalidEvent
        case .InvalidExpiry: return BrowserSyncExpiryError.invalidOperation
        case .CandidatesChanged: return BrowserSyncExpiryError.candidatesChanged
        case .InvalidBoost: return BrowserSyncBoostError.invalidOperation
        case .InvalidMobileTab: return BrowserSyncMobileTabError.invalidOperation
        case .ArchiveAlreadyRestored: return BrowserTabArchiveError.archiveAlreadyRestored
        case .ArchiveIdConflict: return BrowserTabArchiveError.archiveIDConflict
        case .ArchiveEntryMissing: return BrowserTabArchiveError.entryMissing
        case .InvalidArchiveEntry: return BrowserTabArchiveError.invalidEntry
        case .InvalidArchiveTransition: return BrowserTabArchiveError.invalidTransition
        case .InvalidArchiveCursor: return BrowserTabArchiveError.invalidCursor
        case .InvalidArchiveLimit: return BrowserTabArchiveError.invalidLimit
        case .InvalidArchiveQuery: return BrowserTabArchiveError.invalidQuery
        case .InvalidArchiveBoundary: return BrowserTabArchiveError.invalidBoundary
        case .RestoredTabIdNotFresh: return BrowserTabArchiveError.restoredTabIDNotFresh
        case .ArchiveRequiresLocalWrite: return BrowserTabArchiveError.requiresLocalWrite
        case .DuplicateMoveIds: return BrowserSessionWriteError.duplicateMoveIDs
        case .SyncedProfile: return BrowserSessionImportError.syncedProfile
        case .InvalidSettings: return BrowserAutomaticArchivalSettingsError.invalidValue
        case .ImportFailed: return error
        case .InvalidStoredData(let message):
            return DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: message))
        case .Database(let code, let message):
            return DatabaseError(resultCode: ResultCode(rawValue: code), message: message)
        }
    }

    private static func call<T>(_ body: () throws -> T) throws -> T {
        do {
            return try body()
        } catch {
            throw mapped(error)
        }
    }

    /// Runs a call away from the caller's actor, as GRDB's queue did for async reads and writes.
    private static func background<T: Sendable>(
        _ body: @escaping @Sendable () throws -> T,
    ) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                continuation.resume(with: Result { try call(body) })
            }
        }
    }

    /// New profile owners must distinguish an empty database from a failed read.
    func loadSnapshotStrict() throws -> BrowserTabSessionSnapshot? {
        try Self.call { try core.loadSnapshot().map(BrowserTabSessionSnapshot.init) }
    }

    func hasCompletedSessionImport(_ identifier: String) throws -> Bool {
        try Self.call { try core.hasCompletedSessionImport(identifier: identifier) }
    }

    /// The marker and imported logical state commit together. Retrying after a
    /// crash cannot reintroduce imported tabs that the user has since deleted.
    @discardableResult func importSessionOnce(
        _ identifier: String,
        makeSnapshot: @escaping (BrowserTabSessionSnapshot?) throws -> BrowserTabSessionSnapshot,
    ) throws -> Bool {
        let session = SessionImport(make: makeSnapshot)
        do {
            return try core.importSessionOnce(identifier: identifier, import: session)
        } catch CoreStoreError.ImportFailed where session.failure != nil {
            throw session.failure!
        } catch {
            throw Self.mapped(error)
        }
    }

    func loadSnapshot() -> BrowserTabSessionSnapshot? {
        do {
            return try loadSnapshotStrict()
        } catch {
            Self.logger.error("Failed to load SQLite session snapshot: \(error.localizedDescription, privacy: .public)")
            return nil
        }
    }

    func saveSnapshot(_ snapshot: BrowserTabSessionSnapshot) {
        saveCompatibility(BrowserSessionWrite(snapshot: snapshot, origin: .local(syncMove: nil)))
    }

    func saveSnapshot(_ snapshot: BrowserTabSessionSnapshot, syncMove: BrowserSyncMoveIntent) {
        saveCompatibility(BrowserSessionWrite(snapshot: snapshot, origin: .local(syncMove: syncMove)))
    }

    func saveRemoteProjectionSnapshot(_ snapshot: BrowserTabSessionSnapshot) {
        saveCompatibility(BrowserSessionWrite(snapshot: snapshot, origin: .remoteProjection))
    }

    func writeSessionBatch(_ writes: [BrowserSessionWrite]) throws {
        try Self.call { try core.writeSessionBatch(writes: writes.map(\.core)) }
    }

    func loadArchiveEntry(id: String) throws -> BrowserTabArchiveEntry? {
        try Self.call { try core.loadArchiveEntry(id: id).map(BrowserTabArchiveEntry.init) }
    }

    func loadArchivePage(
        before cursor: BrowserTabArchiveCursor? = nil, limit: Int = 50,
    ) throws -> BrowserTabArchivePage {
        try Self.call { try .init(core.loadArchivePage(query: "", cursor: cursor?.core, limit: Int64(limit))) }
    }

    nonisolated(nonsending) func searchArchivePage(
        query: String, before cursor: BrowserTabArchiveCursor? = nil, limit: Int = 50,
    ) async throws -> BrowserTabArchivePage {
        let core = core
        let cursor = cursor?.core
        return try await .init(Self.background {
            try core.loadArchivePage(query: query, cursor: cursor, limit: Int64(limit))
        })
    }

    /// Adds archive entries brought from another browser, skipping any held before; returns how many it added.
    nonisolated(nonsending) func importArchiveEntries(_ entries: [CoreTabArchiveEntry]) async throws -> Int {
        let core = core
        return try await Int(Self.background { try core.importArchiveEntries(entries: entries) })
    }

    nonisolated(nonsending) func archiveClearBoundary() async throws -> BrowserTabArchiveBoundary {
        let core = core
        return try await .init(insertionSequence: Self.background { try core.archiveClearBoundary() })
    }

    /// A page that never was a tab, such as a closed small window's, into the Archive.
    nonisolated(nonsending) func archivePage(_ entry: BrowserTabArchiveEntry) async throws {
        let core = core
        let entry = entry.core
        try await Self.background { try core.archivePage(entry: entry) }
    }

    nonisolated(nonsending) func removeArchiveEntry(id: String) async throws -> Bool {
        let core = core
        return try await Self.background { try core.removeArchiveEntry(id: id) }
    }

    nonisolated(nonsending) func clearArchive(through boundary: BrowserTabArchiveBoundary) async throws -> Int {
        let core = core
        return try await Int(Self.background { try core.clearArchive(boundary: boundary.insertionSequence) })
    }

    func loadSnapshotForSync(for owner: BrowserSyncOwner) throws -> BrowserTabSessionSnapshot? {
        try Self.call { try core.loadSnapshotForSync(owner: owner.core).map(BrowserTabSessionSnapshot.init) }
    }

    func pendingSyncMutations(for owner: BrowserSyncOwner, limit: Int = 100) throws -> [BrowserSyncMutation] {
        try pendingSyncQueue(for: owner, limit: limit).map { mutation in
            guard case .legacy(let legacy) = mutation else { throw BrowserSyncQueueError.protocolVersionMismatch }
            return legacy
        }
    }

    func pendingSyncQueue(for owner: BrowserSyncOwner, limit: Int = 100) throws -> [BrowserSyncQueuedMutation] {
        try Self.call {
            try core.pendingSyncQueue(owner: owner.core, limit: Int64(limit)).map(BrowserSyncQueuedMutation.init)
        }
    }

    /// Persist a conditional intent without hiding its tab or changing the
    /// canonical baseline. Ordinary local edits continue to use the v4 codec.
    /// Retries reuse a queued row unchanged. Once ACK removes it, the server's
    /// permanent receipt owns replay identity; each new sweep needs a fresh UUID.
    func enqueueSyncExpiry(
        _ mutation: BrowserSyncExpiryMutation, for owner: BrowserSyncOwner, automaticBaseline: Data? = nil,
    ) throws {
        try Self.call {
            try core.enqueueSyncExpiry(
                id: mutation.id, operations: mutation.operations.map(\.core), owner: owner.core,
                automaticBaseline: automaticBaseline,
            )
        }
    }

    /// The potentially large baseline scan runs away from MainActor.
    nonisolated(nonsending) func syncExpiryCandidates(
        for owner: BrowserSyncOwner, state: BrowserSyncExpirySchedulingState, now: Date,
        ignoringMutationID: String? = nil, after: BrowserSyncExpiryCandidateCursor? = nil,
        excluding: Set<BrowserSyncExpiryCandidateCursor> = [], validatingEntityIDs: Set<String>? = nil,
    ) async throws -> BrowserSyncExpiryCandidateBatch {
        let core = core
        let owner = owner.core
        let state = state.core
        let after = after?.core
        let excluding = excluding.map(\.core)
        let validating = validatingEntityIDs.map(Array.init)
        let now = now.timeIntervalSince1970
        let batch = try await Self.background {
            try core.syncExpiryCandidates(
                owner: owner, state: state, now: now, ignoringMutationId: ignoringMutationID, after: after,
                excluding: excluding, validatingEntityIds: validating,
            )
        }
        return BrowserSyncExpiryCandidateBatch(
            baseline: batch.baseline, operations: batch.operations.map(BrowserSyncExpiryOperation.init),
        )
    }

    /// The sync service's candidate read, with the core's records and errors.
    nonisolated(nonsending) func syncExpiryCandidates(
        owner: CoreSyncOwner, state: CoreSyncExpirySchedulingState, now: Double, ignoringMutationID: String?,
        after: CoreSyncExpiryCandidateCursor?, excluding: [CoreSyncExpiryCandidateCursor],
        validatingEntityIDs: [String]?,
    ) async throws -> CoreSyncExpiryCandidateBatch {
        let core = core
        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                continuation.resume(with: Result {
                    try core.syncExpiryCandidates(
                        owner: owner, state: state, now: now, ignoringMutationId: ignoringMutationID, after: after,
                        excluding: excluding, validatingEntityIds: validatingEntityIDs,
                    )
                })
            }
        }
    }

    func automaticExpiryNeedsValidation(id: String, for owner: BrowserSyncOwner) throws -> Bool {
        try Self.call { try core.automaticExpiryNeedsValidation(id: id, owner: owner.core) }
    }

    /// Only never-attempted automatic intents can be consumed without an ACK.
    /// The exact body stays immutable; invalidating any member cancels the batch.
    @discardableResult func prepareAutomaticExpiry(
        id: String, baseline: Data?, for owner: BrowserSyncOwner,
    ) throws -> Bool {
        try Self.call { try core.prepareAutomaticExpiry(id: id, baseline: baseline, owner: owner.core) }
    }

    func enableSemanticSyncMutations(for owner: BrowserSyncOwner) throws {
        try Self.call { try core.enableSemanticSyncMutations(owner: owner.core) }
    }

    func syncPullProtocolVersion(for owner: BrowserSyncOwner) throws -> Int {
        try Self.call { try Int(core.syncPullProtocolVersion(owner: owner.core)) }
    }

    func syncArchiveRevision(for owner: BrowserSyncOwner) throws -> Int64 {
        try Self.call { try core.syncArchiveRevision(owner: owner.core) }
    }

    func completeExpirySyncBootstrap(
        events: [BrowserSyncEvent], cursor: Int, for owner: BrowserSyncOwner,
    ) throws -> BrowserTabSessionSnapshot {
        try completeSyncBootstrap(events: events, cursor: cursor, for: owner, protocolVersion: 5)
    }

    /// Call only after every page of a v6 pull from cursor zero. Local boosts
    /// the server has not seen are queued in the same transaction.
    func completeBoostSyncBootstrap(
        events: [BrowserSyncEvent], cursor: Int, for owner: BrowserSyncOwner, localBoosts: [BrowserSyncBoostEntry],
    ) throws -> BrowserTabSessionSnapshot {
        try completeSyncBootstrap(
            events: events, cursor: cursor, for: owner, protocolVersion: 6, localBoosts: localBoosts,
        )
    }

    /// The server no longer offers v6: read at v5 until it does, then bootstrap
    /// boosts again. The boost baseline and queued rows stay.
    func suspendBoostSync(for owner: BrowserSyncOwner) throws {
        try Self.call { try core.suspendBoostSync(owner: owner.core) }
    }

    /// Changes whenever the synced boosts change, so the coordinator knows when to show them.
    func syncBoostRevision(for owner: BrowserSyncOwner) throws -> Int64 {
        try Self.call { try core.syncBoostRevision(owner: owner.core) }
    }

    /// The synced boosts with queued writes on top. Nil until the profile has an
    /// account whose server carries boosts.
    func loadSyncBoostState() throws -> BrowserSyncBoostState? {
        try Self.call { try core.loadSyncBoostState().map(BrowserSyncBoostState.init) }
    }

    /// Queues boost writes. False, writing nothing, until boost sync started:
    /// its first upload then takes every local boost.
    @discardableResult func enqueueSyncBoosts(_ operations: [BrowserSyncBoostOperation]) throws -> Bool {
        try Self.call { try core.enqueueSyncBoosts(operations: operations.map(\.core)) }
    }

    /// Call only after every page of a v7 pull from cursor zero. Boosts and the
    /// local mobile tabs the server has not seen are queued in the same transaction.
    func completeMobileTabSyncBootstrap(
        events: [BrowserSyncEvent], cursor: Int, for owner: BrowserSyncOwner,
        localBoosts: [BrowserSyncBoostEntry], localMobileTabs: [BrowserSyncMobileTabEntry],
    ) throws -> BrowserTabSessionSnapshot {
        try completeSyncBootstrap(
            events: events, cursor: cursor, for: owner, protocolVersion: 7, localBoosts: localBoosts,
            localMobileTabs: localMobileTabs,
        )
    }

    /// The server no longer offers v7: read at v6 until it does, then bootstrap
    /// mobile tabs again. Their baseline and queued rows stay.
    func suspendMobileTabSync(for owner: BrowserSyncOwner) throws {
        try Self.call { try core.suspendMobileTabSync(owner: owner.core) }
    }

    /// Changes whenever the synced mobile tabs change.
    func syncMobileTabRevision(for owner: BrowserSyncOwner) throws -> Int64 {
        try Self.call { try core.syncMobileTabRevision(owner: owner.core) }
    }

    /// The synced mobile tabs with queued writes on top. Nil until the profile
    /// has an account whose server carries mobile tabs.
    func loadSyncMobileTabState() throws -> BrowserSyncMobileTabState? {
        try Self.call { try core.loadSyncMobileTabState().map(BrowserSyncMobileTabState.init) }
    }

    /// This device's own mobile tabs; nil before the first save.
    func loadMobileTabs() throws -> [BrowserSyncMobileTabEntry]? {
        try Self.call { try core.loadMobileTabs()?.map(BrowserSyncMobileTabEntry.init) }
    }

    /// Saves this device's mobile tabs and, in the same transaction, queues
    /// their sync writes and archives or restores a closed tab. Writes are
    /// queued only once mobile tab sync started: its first upload takes every
    /// local tab. Returns whether anything was queued.
    @discardableResult func saveMobileTabs(
        _ tabs: [BrowserSyncMobileTabEntry], operations: [BrowserSyncMobileTabOperation] = [],
        archiving entry: BrowserTabArchiveEntry? = nil, restoringArchiveID: String? = nil,
    ) throws -> Bool {
        try Self.call {
            try core.saveMobileTabs(
                tabs: tabs.map(\.core), operations: operations.map(\.core), archiving: entry?.core,
                restoringArchiveId: restoringArchiveID,
            )
        }
    }

    /// Call only after every page of an explicit v4 pull starting at cursor zero.
    /// Re-registering a device can require the same bootstrap again; adoption is
    /// tied to the profile's durable version and never repeats on that path.
    func completeFolderSyncBootstrap(
        events: [BrowserSyncEvent], cursor: Int, for owner: BrowserSyncOwner,
    ) throws -> BrowserTabSessionSnapshot {
        try completeSyncBootstrap(events: events, cursor: cursor, for: owner, protocolVersion: 4)
    }

    /// How many queue replays this store skipped; tests read it.
    func syncReplayReuses() -> Int {
        Int(core.syncReplayReuses())
    }

    func acknowledgeSyncMutation(
        id: String, protocolVersion: Int = 2, events: [BrowserSyncEvent], for owner: BrowserSyncOwner,
    ) throws -> BrowserTabSessionSnapshot {
        try Self.call {
            try .init(core.acknowledgeSyncMutation(
                id: id, protocolVersion: Int64(protocolVersion), events: events.map(\.core), owner: owner.core,
            ))
        }
    }

    func applyRemoteSyncEvents(
        _ events: [BrowserSyncEvent], cursor: Int, for owner: BrowserSyncOwner, enableSemanticMutations: Bool = false,
    ) throws -> BrowserTabSessionSnapshot {
        try Self.call {
            try .init(core.applyRemoteSyncEvents(
                events: events.map(\.core), cursor: Int64(cursor), owner: owner.core,
                enableSemanticMutations: enableSemanticMutations,
            ))
        }
    }

    func saveSyncSnapshot(_ snapshot: BrowserTabSessionSnapshot, cursor: Int?, for owner: BrowserSyncOwner) throws {
        try Self.call { try core.saveSyncSnapshot(
            snapshot: snapshot.core,
            cursor: cursor.map(Int64.init),
            owner: owner.core,
        ) }
    }

    func loadSelectedTabIndex(tabCount: Int) -> Int? {
        guard tabCount > 0, let storedIndex = integerPreference(for: Key.selectedTabIndex) else {
            return nil
        }

        return min(max(storedIndex, 0), tabCount - 1)
    }

    func saveSelectedTabIndex(_ index: Int?) {
        setPreference(index.map(String.init), for: Key.selectedTabIndex)
    }

    func loadSelectedSpaceIndex(spaceCount: Int) -> Int? {
        guard spaceCount > 0, let storedIndex = integerPreference(for: Key.selectedSpaceIndex) else {
            return nil
        }

        return min(max(storedIndex, 0), spaceCount - 1)
    }

    func saveSelectedSpaceIndex(_ index: Int?) {
        setPreference(index.map(String.init), for: Key.selectedSpaceIndex)
    }

    func loadSidebarWidth(minimum: CGFloat, maximum: CGFloat) -> CGFloat? {
        guard let value = doublePreference(for: Key.sidebarWidth), value.isFinite else {
            return nil
        }

        return min(max(CGFloat(value), minimum), maximum)
    }

    func saveSidebarWidth(_ width: CGFloat) {
        guard width.isFinite else {
            return
        }

        setPreference(String(Double(width)), for: Key.sidebarWidth)
    }

    func loadTemporaryTabLifetime() -> BrowserTemporaryTabLifetime {
        guard
            let rawValue = stringPreference(for: Key.temporaryTabLifetime),
            let lifetime = BrowserTemporaryTabLifetime(rawValue: rawValue)
        else {
            return .defaultValue
        }

        return lifetime
    }

    func saveTemporaryTabLifetime(_ lifetime: BrowserTemporaryTabLifetime) {
        setPreference(lifetime.rawValue, for: Key.temporaryTabLifetime)
    }

    func loadLocalAutomaticArchivalOff() -> Bool {
        if let explicit = stringPreference(for: Key.localAutomaticTabArchivalOff) { return explicit != "0" }
        // Older versions stored only the interval when the user chose a lifetime.
        return stringPreference(for: Key.temporaryTabLifetime) == nil
    }

    func saveLocalAutomaticArchivalOff(_ off: Bool) {
        setPreference(off ? "1" : "0", for: Key.localAutomaticTabArchivalOff)
    }

    func loadAutomaticTabArchivalSettings() throws -> (enabled: Bool, lifetime: BrowserTemporaryTabLifetime) {
        let settings = try Self.call { try core.loadAutomaticTabArchivalSettings() }
        return (
            settings.enabled,
            settings.lifetime.flatMap(BrowserTemporaryTabLifetime.init(rawValue:)) ?? .defaultValue,
        )
    }

    func loadAutomaticTabArchivalEnabled() -> Bool {
        (try? loadAutomaticTabArchivalSettings().enabled) ?? false
    }

    func saveAutomaticTabArchival(enabled: Bool, lifetime: BrowserTemporaryTabLifetime) throws {
        try Self.call { try core.saveAutomaticTabArchival(enabled: enabled, lifetime: lifetime.rawValue) }
    }

    func saveTemporaryTabLifetimeStrict(_ lifetime: BrowserTemporaryTabLifetime) throws {
        try Self.call { try core.setPreference(key: Key.temporaryTabLifetime, value: lifetime.rawValue) }
    }

    func syncCursor() -> Int {
        integerPreference(for: Key.syncCursor) ?? 0
    }

    func saveSyncCursor(_ cursor: Int) {
        do {
            // Compatibility for pre-owner callers only. Once bound, every cursor
            // mutation must prove which account the response belongs to.
            try Self.call { try core.saveLegacySyncCursor(cursor: Int64(cursor)) }
        } catch {
            Self.logger.error("Failed to save legacy sync cursor: \(error.localizedDescription, privacy: .public)")
        }
    }

    func syncOwner() throws -> BrowserSyncOwner? {
        try Self.call { try core.syncOwner() }.map { owner in
            guard let url = URL(string: owner.baseUrl) else { throw BrowserSyncStoreError.invalidStoredOwner }
            return BrowserSyncOwner(baseURL: url, userID: owner.userId)
        }
    }

    func bindSyncOwner(_ owner: BrowserSyncOwner) throws {
        try Self.call { try core.bindSyncOwner(owner: owner.core) }
    }

    func syncCursor(for owner: BrowserSyncOwner) throws -> Int {
        try Self.call { try Int(core.syncCursor(owner: owner.core)) }
    }

    func saveSyncCursor(_ cursor: Int, for owner: BrowserSyncOwner) throws {
        try Self.call { try core.saveSyncCursor(cursor: Int64(cursor), owner: owner.core) }
    }

    func pauseSync() throws {
        try Self.call { try core.pauseSync() }
    }

    /// Independent of ownership: logout before adoption must also quarantine
    /// credentials that Keychain failed to remove.
    func requiresSyncSignIn() throws -> Bool {
        try Self.call { try core.requiresSyncSignIn() }
    }

    func requireSyncSignIn() throws {
        try Self.call { try core.requireSyncSignIn() }
    }

    /// Unbinds the profile from a deleted account: its owner, cursor, outbox
    /// and baselines go, so the next account adopts the profile from scratch.
    /// Spaces, tabs, folders, Boosts and the Archive stay. Sign-in stays
    /// required until `allowSyncSignIn` confirms the credentials are gone.
    func forgetSyncAccount() throws {
        try Self.call { try core.forgetSyncAccount() }
    }

    /// Ends the sign-in requirement of a profile no account owns, once its
    /// credentials are removed.
    func allowSyncSignIn() throws {
        try Self.call { try core.allowSyncSignIn() }
    }

    /// Only a newly authenticated, durably saved credential may clear logout.
    /// Completing authentication never adopts an unbound local profile.
    func completeSyncAuthentication(for owner: BrowserSyncOwner) throws {
        try Self.call { try core.completeSyncAuthentication(owner: owner.core) }
    }

    func isSyncPaused(for owner: BrowserSyncOwner) throws -> Bool {
        try Self.call { try core.isSyncPaused(owner: owner.core) }
    }

    func resumeSync(for owner: BrowserSyncOwner) throws {
        try Self.call { try core.resumeSync(owner: owner.core) }
    }

    private func completeSyncBootstrap(
        events: [BrowserSyncEvent], cursor: Int, for owner: BrowserSyncOwner, protocolVersion: Int,
        localBoosts: [BrowserSyncBoostEntry] = [], localMobileTabs: [BrowserSyncMobileTabEntry] = [],
    ) throws -> BrowserTabSessionSnapshot {
        try Self.call {
            try .init(core.completeSyncBootstrap(
                events: events.map(\.core), cursor: Int64(cursor), owner: owner.core,
                protocolVersion: Int64(protocolVersion), localBoosts: localBoosts.map(\.core),
                localMobileTabs: localMobileTabs.map(\.core),
            ))
        }
    }

    private func saveCompatibility(_ write: BrowserSessionWrite) {
        do {
            try writeSessionBatch([write])
        } catch {
            Self.logger.error("Failed to save SQLite session snapshot: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func stringPreference(for key: String) -> String? {
        (try? core.preference(key: key)) ?? nil
    }

    private func integerPreference(for key: String) -> Int? {
        stringPreference(for: key).flatMap(Int.init)
    }

    private func doublePreference(for key: String) -> Double? {
        stringPreference(for: key).flatMap(Double.init)
    }

    private func setPreference(_ value: String?, for key: String) {
        do {
            try Self.call { try core.setPreference(key: key, value: value) }
        } catch {
            Self.logger.error("Failed to save SQLite preference: \(error.localizedDescription, privacy: .public)")
        }
    }
}

// MARK: - BrowserSessionImportError

enum BrowserSessionImportError: Error, LocalizedError {
    case syncedProfile

    // MARK: Internal

    var errorDescription: String? {
        "The saved windows cannot be imported into an already synchronized profile. The original files have been kept."
    }
}
