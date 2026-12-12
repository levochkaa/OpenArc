// BrowserBoostSync.swift

import Combine
import Foundation
import OSLog

// MARK: - BrowserBoostSyncStoring

/// The profile store that queues boost writes and keeps the synced boosts.
protocol BrowserBoostSyncStoring: AnyObject {
    func loadSyncBoostState() throws -> BrowserSyncBoostState?
    @discardableResult func enqueueSyncBoosts(_ operations: [BrowserSyncBoostOperation]) throws -> Bool
}

// MARK: - BrowserSQLiteSessionStore + BrowserBoostSyncStoring

extension BrowserSQLiteSessionStore: BrowserBoostSyncStoring {}

// MARK: - BrowserBoostSyncMerge

/// The rules between this Mac's boosts and the synced ones.
enum BrowserBoostSyncMerge {
    /// Writes for local edits. A changed boost replaces its synced record and
    /// retires the host's other synced boosts; a removed boost is deleted with
    /// the host's others, unless another local boost now holds the host. A boost
    /// deleted elsewhere stays deleted: the edit does not bring it back.
    static func operations(
        changedIDs: Set<String>,
        removed: [String: String],
        local: [BrowserBoost],
        state: BrowserSyncBoostState,
    ) -> [BrowserSyncBoostOperation] {
        coreBoostSyncOperations(
            changedIds: Array(changedIDs),
            removed: removed.map { CoreRemovedBoost(id: $0.key, host: $0.value) },
            local: local.map(\.core),
            state: state.core,
        ).map(BrowserSyncBoostOperation.init)
    }

    /// The boosts to show: each host's synced boost in this Mac's order, then
    /// hosts that are new here. A local boost sync does not know yet stays.
    static func merged(local: [BrowserBoost], state: BrowserSyncBoostState) -> [BrowserBoost] {
        coreBoostSyncMerged(local: local.map(\.core), state: state.core).map(BrowserBoost.init)
    }
}

// MARK: - BrowserBoostSyncBridge

/// Keeps the app's boosts and one profile's synced boosts in step. Removals
/// queue at once; edits queue after a pause, since the boost editor saves CSS
/// while the user types. Pending edits queue before remote boosts are shown.
@MainActor final class BrowserBoostSyncBridge: BrowserSyncBoostApplying {
    // MARK: Private

    private static let logger = Logger(
        subsystem: Bundle.main.bundleIdentifier ?? "com.levochkaa.OpenArc", category: "BoostSync",
    )

    private let store: any BrowserBoostSyncStoring
    private let preferences: BrowserUserPreferencesStore
    private let debounce: Duration
    private let wake: @MainActor () -> Void
    /// The boosts as the preferences hold them, including a change being set.
    private var shown: [BrowserBoost]
    private var changedIDs = Set<String>()
    /// Removed boost identities and their hosts.
    private var removed = [String: String]()
    private var flushTask: Task<Void, Never>?
    private var isApplying = false
    private var cancellable: AnyCancellable?

    // MARK: Internal

    init(
        store: any BrowserBoostSyncStoring,
        preferences: BrowserUserPreferencesStore,
        debounce: Duration = .seconds(2),
        wake: @escaping @MainActor () -> Void = {},
    ) {
        self.store = store
        self.preferences = preferences
        self.debounce = debounce
        self.wake = wake
        self.shown = preferences.boosts
        // `@Published` sends before it stores; `shown` follows what it sends.
        self.cancellable = preferences.$boosts.dropFirst().sink { [weak self] boosts in
            MainActor.assumeIsolated { self?.boostsWillChange(to: boosts) }
        }
        reconcile()
    }

    /// Boosts waiting for their synced script to be turned on here came from sync, so they are left out.
    func localSyncBoosts() -> [BrowserSyncBoostEntry] {
        coreBoostLocalSyncEntries(boosts: shown.map(\.core)).map(BrowserSyncBoostEntry.init)
    }

    func syncBoostsDidChange() {
        flush()
        applySyncedBoosts()
    }

    /// Queues edits still waiting for their pause, for example before quitting.
    func flush() {
        flushTask?.cancel()
        flushTask = nil
        guard !changedIDs.isEmpty || !removed.isEmpty else { return }
        let changed = changedIDs
        let removed = removed
        changedIDs = []
        self.removed = [:]
        do {
            // Before boost sync starts its first upload takes every local boost.
            guard let state = try store.loadSyncBoostState() else { return }
            let operations = BrowserBoostSyncMerge.operations(
                changedIDs: changed, removed: removed, local: shown, state: state,
            )
            if !operations.isEmpty, try store.enqueueSyncBoosts(operations) {
                wake()
            }
        } catch {
            Self.logger.error("Boost sync write failed: \(error.localizedDescription, privacy: .public)")
        }
    }

    /// At launch: boosts made while this profile could not queue them go up,
    /// and boosts changed elsewhere come down.
    private func reconcile() {
        do {
            guard let state = try store.loadSyncBoostState() else { return }
            let unknown = Set(shown.map(\.syncID).filter { !state.knows($0) })
            let operations = BrowserBoostSyncMerge.operations(
                changedIDs: unknown, removed: [:], local: shown, state: state,
            )
            if !operations.isEmpty, try store.enqueueSyncBoosts(operations) {
                wake()
            }
        } catch {
            Self.logger.error("Boost sync write failed: \(error.localizedDescription, privacy: .public)")
        }
        applySyncedBoosts()
    }

    private func applySyncedBoosts() {
        do {
            guard let state = try store.loadSyncBoostState() else { return }
            let merged = BrowserBoostSyncMerge.merged(local: shown, state: state)
            guard merged != shown else { return }
            isApplying = true
            preferences.boosts = merged
            isApplying = false
        } catch {
            Self.logger.error("Boost sync read failed: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func boostsWillChange(to boosts: [BrowserBoost]) {
        defer { shown = boosts }
        guard !isApplying else { return }
        // The core keeps the rules: a boost that went is removed, a new or changed one is changed.
        let edits = coreBoostSyncEdits(
            previous: shown.map(\.core),
            current: boosts.map(\.core),
            edits: CoreBoostSyncEdits(
                changedIds: Array(changedIDs),
                removed: removed.map { CoreRemovedBoost(id: $0.key, host: $0.value) },
            ),
        )
        changedIDs = Set(edits.changedIds)
        removed = Dictionary(edits.removed.map { ($0.id, $0.host) }, uniquingKeysWith: { _, last in last })
        if !removed.isEmpty {
            // Queue a delete at once: a quit before the pause must not bring the boost back.
            DispatchQueue.main.async { [weak self] in self?.flush() }
        } else if !changedIDs.isEmpty {
            scheduleFlush()
        }
    }

    private func scheduleFlush() {
        flushTask?.cancel()
        let debounce = debounce
        flushTask = Task { [weak self] in
            do {
                try await Task.sleep(for: debounce)
            } catch {
                return
            }
            self?.flush()
        }
    }
}
