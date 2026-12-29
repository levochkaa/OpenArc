// BrowserMobileProfileDocument.swift

import Foundation
import UIKit

@MainActor extension CoreMobileTabDevice {
    /// A random ID for this installation. Restoring a backup onto a second phone must
    /// not give both phones write access to the same tab list.
    static func current() throws -> Self {
        var url = try FileManager.default
            .url(
                for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true,
            )
            .appendingPathComponent("MobileTabDevice")
        let id: UUID
        if let saved = try? String(contentsOf: url, encoding: .utf8), let existing = UUID(uuidString: saved) {
            id = existing
        } else {
            id = UUID()
            try id.uuidString.write(to: url, atomically: true, encoding: .utf8)
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try url.setResourceValues(values)
        }
        #if targetEnvironment(simulator)
        let model = ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] ?? UIDevice.current.model
        #else
        var info = utsname()
        uname(&info)
        let model = withUnsafeBytes(of: info.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
        #endif
        return Self(id: id.uuidString, model: model)
    }
}

// MARK: - BrowserMobileProfileDocument

/// One logical profile shared by scene adapters. Scenes submit stable-ID actions;
/// their independently selected tabs and WebKit runtimes never replace this tree.
@MainActor final class BrowserMobileProfileDocument: BrowserSyncSnapshotApplying, BrowserSyncExpiryScheduling,
                                                     BrowserSyncMobileTabApplying
{
    // MARK: Internal

    typealias ObserverToken = UUID

    // MARK: Private

    private enum ArchiveMutation {
        case remove(String)
        case clear(BrowserTabArchiveBoundary)
    }

    private struct ExpiryLease {
        let isActive: Bool
        let isHydrated: Bool
        let hydrationCheck: @MainActor () -> Bool
    }

    private static var defaultSpaceTitle: String { BrowserSyncOutboxProjection.defaultSpaceTitle }

    let downloads: BrowserMobileDownloads?
    /// The mobile tabs pinned in the tab switcher, shared by all windows.
    let tabPins: BrowserMobileTabPins

    /// The Spaces of the account's computers. This device opens their tabs
    /// as mobile tabs; it shows no Space tab as its own.
    private(set) var snapshot: BrowserTabSessionSnapshot
    /// This installation's tabs, shared only by its own scenes.
    private(set) var mobileTabs = [BrowserSyncMobileTabEntry]()
    private(set) var mobileTabError: String?
    private(set) var archiveError: String?
    private(set) var archiveRevision = 0
    private(set) var isArchiveOperationInFlight = false
    private(set) var automaticTabArchivalEnabled = false
    private(set) var temporaryTabLifetime = BrowserTemporaryTabLifetime.defaultValue
    private(set) var automaticTabArchivalError: String?
    weak var syncSession: BrowserMobileSyncSession?

    private let store: any BrowserTabSessionSnapshotStoring
    private var syncCoordinator: (any BrowserSyncCoordinating)?
    private let idProvider: () -> String
    private let dateProvider: () -> Date
    private var writeBuffer: BrowserSessionWriteBuffer
    private var observers = [ObserverToken: (BrowserTabSessionSnapshot) -> Void]()
    private var selectionLeases = [UUID: String]()
    private var expiryLeases = [UUID: ExpiryLease]()
    private var automaticArchivalSettingsLoaded = false
    private let automaticArchivalCheckInterval: BrowserDelay?
    private let preferences: UserDefaults
    private var localArchivalTask: Task<Void, Never>?
    private var lastLocalActivityRefresh: TimeInterval?
    private var isNotifying = false
    private var needsNotification = false
    private var isBatching = false
    /// Mobile tabs changed here and not queued yet: a page changes its URL
    /// and title several times while it loads, so writes wait for a pause.
    private let mobileTabDevice: CoreMobileTabDevice
    private var mobileTabsNeedSync = false
    private var mobileTabFlushTask: Task<Void, Never>?
    private let mobileTabDebounce: BrowserDelay

    var persistenceFailure: BrowserSessionPersistenceFailure? { writeBuffer.failure }
    var hasUncommittedWrites: Bool { !writeBuffer.writes.isEmpty || writeBuffer.isTerminal }
    var canEdit: Bool { !writeBuffer.isTerminal }
    var supportsArchive: Bool { store is any BrowserTabArchiveStoring }
    var canManageArchive: Bool {
        supportsArchive && canEdit && !hasUncommittedWrites && !isArchiveOperationInFlight
    }

    var canRestoreArchivedTab: Bool { canManageArchive }
    var supportsAutomaticTabArchival: Bool { store is BrowserSQLiteSessionStore }

    /// Protection is local to attached windows, never a claim about another
    /// device. A stale lease cannot recreate or protect a deleted identity.
    var protectedTabIDs: Set<String> {
        Set(selectionLeases.values).intersection(snapshot.tabs.compactMap(\.id))
    }

    private var mobileTabStore: (any BrowserMobileTabStoring)? { store as? any BrowserMobileTabStoring }

    init(
        store: any BrowserTabSessionSnapshotStoring,
        initialSnapshot: BrowserTabSessionSnapshot?,
        syncCoordinator: (any BrowserSyncCoordinating)? = nil,
        downloads: BrowserMobileDownloads? = nil,
        idProvider: @escaping () -> String = { UUID().uuidString },
        dateProvider: @escaping () -> Date = Date.init,
        automaticArchivalCheckInterval: BrowserDelay? = .seconds(60),
        mobileTabDebounce: BrowserDelay = .seconds(1),
        mobileTabDevice: CoreMobileTabDevice? = nil,
        preferences: UserDefaults = .standard,
        maximumBufferedWrites: Int = 32,
        maximumBufferedBytes: Int = 32 * 1024 * 1024,
    ) throws {
        let initial = initialSnapshot ?? .init(tabs: [])
        try Self.validate(initial)
        self.store = store
        self.snapshot = initial
        self.syncCoordinator = syncCoordinator
        self.downloads = downloads
        self.idProvider = idProvider
        self.dateProvider = dateProvider
        self.automaticArchivalCheckInterval = automaticArchivalCheckInterval
        self.preferences = preferences
        self.mobileTabDebounce = mobileTabDebounce
        self.writeBuffer = .init(maximumCount: maximumBufferedWrites, maximumBytes: maximumBufferedBytes)
        self.mobileTabDevice = try mobileTabDevice ?? .current()
        let saved = try (store as? any BrowserMobileTabStoring)?.loadMobileTabs() ?? []
        self.mobileTabs = coreMobileLocalTabs(tabs: saved.map(\.core)).map(BrowserSyncMobileTabEntry.init)
        self.tabPins = BrowserMobileTabPins(preferences: preferences)
        tabPins.keep(savedTabIDs: Set(mobileTabs.map(\.id)))
        tabPins.onChange = { [weak self] in self?.notify() }
        reloadAutomaticTabArchivalSettings()
    }

    convenience init(
        store: any BrowserTabSessionSnapshotStoring,
        loadSnapshot: () throws -> BrowserTabSessionSnapshot?,
        syncCoordinator: (any BrowserSyncCoordinating)? = nil,
        downloads: BrowserMobileDownloads? = nil,
    ) throws {
        try self.init(
            store: store, initialSnapshot: loadSnapshot(), syncCoordinator: syncCoordinator, downloads: downloads,
        )
    }

    private static func nonempty(_ value: String?) -> String? { coreTrimmedTitle(title: value) }

    private static func archiveErrorMessage(_ error: Error) -> String {
        guard let error = error as? BrowserTabArchiveError else { return error.localizedDescription }
        switch error {
        case .archiveAlreadyRestored,
             .entryMissing:
            return String(mobile: "This archived tab is no longer available.")
        case .unsupportedStore:
            return String(mobile: "Archive is unavailable for this profile.")
        case .invalidCursor,
             .invalidLimit:
            return String(mobile: "The archive could not be loaded. Try again.")
        case .invalidQuery:
            return String(mobile: "Use a shorter search.")
        case .archiveIDConflict,
             .invalidBoundary,
             .invalidEntry,
             .invalidTransition,
             .requiresLocalWrite,
             .restoredTabIDNotFresh:
            return String(mobile: "This archive action could not be completed. Try again.")
        }
    }

    /// The rules run in the Rust core (`profile_document`, docs/rust-core.md).
    private static func validate(_ snapshot: BrowserTabSessionSnapshot) throws {
        guard coreProfileDocumentIsValid(snapshot: snapshot.core, version: Int64(snapshot.version)) else {
            throw BrowserMobileProfileDocumentError.invalidSnapshot
        }
    }

    @discardableResult func setAutomaticTabArchival(lifetime: BrowserTemporaryTabLifetime?) -> Bool {
        guard canManageArchive, let sqlite = store as? BrowserSQLiteSessionStore else { return false }
        let chosen = lifetime ?? temporaryTabLifetime
        do {
            try sqlite.saveAutomaticTabArchival(enabled: lifetime != nil, lifetime: chosen)
            automaticTabArchivalEnabled = lifetime != nil
            temporaryTabLifetime = chosen
            automaticTabArchivalError = nil
            automaticArchivalSettingsLoaded = true
            keepAutomaticTabArchival()
            notify()
            requestAutomaticArchivalCheck()
            return true
        } catch {
            automaticTabArchivalError = String(mobile: "Auto-Archive settings could not be saved. Try again.")
            notify()
            return false
        }
    }

    func reloadAutomaticTabArchivalSettings() {
        guard let sqlite = store as? BrowserSQLiteSessionStore else { return }
        do {
            try restoreAutomaticTabArchival(in: sqlite)
            let settings = try sqlite.loadAutomaticTabArchivalSettings()
            automaticTabArchivalEnabled = settings.enabled
            temporaryTabLifetime = settings.lifetime
            automaticArchivalSettingsLoaded = true
            automaticTabArchivalError = nil
            keepAutomaticTabArchival()
        } catch {
            automaticArchivalSettingsLoaded = false
            automaticTabArchivalError = String(mobile: "Auto-Archive settings could not be loaded. Try again.")
        }
        notify()
    }

    func updateSelectionLease(owner: UUID, selectedTabID: String?) {
        selectionLeases[owner] = selectedTabID
    }

    func removeSelectionLease(owner: UUID) {
        selectionLeases.removeValue(forKey: owner)
        expiryLeases.removeValue(forKey: owner)
        updateLocalArchivalTimer()
    }

    /// The check belongs to the scene registry and includes windows whose
    /// asynchronous profile load has not yet produced a selection lease.
    func updateExpiryLease(
        owner: UUID, isActive: Bool, isHydrated: Bool,
        hydrationCheck: @escaping @MainActor () -> Bool,
    ) {
        let previous = expiryLeases[owner]
        expiryLeases[owner] = .init(isActive: isActive, isHydrated: isHydrated, hydrationCheck: hydrationCheck)
        updateLocalArchivalTimer()
        if previous?.isActive != isActive || previous?.isHydrated != isHydrated {
            (syncCoordinator as? BrowserSyncService)?.requestExpirySweep()
        }
    }

    func expirySchedulingState() -> BrowserSyncExpirySchedulingState? {
        guard canManageArchive, automaticArchivalSettingsLoaded, !expiryLeases.isEmpty,
              expiryLeases.values.contains(where: \.isActive),
              expiryLeases.values.allSatisfy({ $0.isHydrated && $0.hydrationCheck() })
        else { return nil }
        return .init(
            inactiveForSeconds: automaticTabArchivalEnabled ? Int(temporaryTabLifetime.timeInterval) : nil,
            protectedTabIDs: protectedTabIDs,
        )
    }

    func refreshExpiryActivity() -> Bool {
        guard expirySchedulingState() != nil else { return false }
        let selected = Set(expiryLeases.compactMap { owner, lease in lease.isActive ? selectionLeases[owner] : nil })
        _ = recordActivity(tabIDs: selected)
        return !hasUncommittedWrites && expirySchedulingState() != nil
    }

    /// Never use local deletion for a profile that has adopted sync, including
    /// Pause/logout/offline. The shared service owns conditional server expiry.
    func performAutomaticTabArchivalCheck() {
        guard let state = expirySchedulingState(), let sqlite = store as? BrowserSQLiteSessionStore else { return }
        do {
            guard try sqlite.syncOwner() == nil else { return }
            let now = dateProvider().timeIntervalSince1970
            guard now.isFinite else { return }
            if lastLocalActivityRefresh.map({ now < $0 || now - $0 >= 300 }) ?? true {
                guard refreshExpiryActivity() else { return }
                lastLocalActivityRefresh = now
            }
            guard let interval = state.inactiveForSeconds else { return }
            let candidates = coreProfileDocumentExpiredTabs(
                snapshot: snapshot.core, protectedTabIds: Array(state.protectedTabIDs), now: now,
                inactiveForSeconds: Int64(interval),
            )
            for id in candidates {
                guard expirySchedulingState()?.inactiveForSeconds == interval, !protectedTabIDs.contains(id),
                      let tab = snapshot.tabs.first(where: { $0.id == id }),
                      coreProfileDocumentIsExpired(tab: tab.core, now: now, inactiveForSeconds: Int64(interval)),
                      try sqlite.syncOwner() == nil, archiveTab(id: id), !hasUncommittedWrites else { return }
            }
        } catch {
            automaticTabArchivalError = String(mobile: "Auto-Archive could not check this profile. Try again.")
            notify()
        }
    }

    @discardableResult func recordActivity(tabIDs: Set<String>) -> Bool {
        guard canEdit, !tabIDs.isEmpty else { return false }
        let recordedMobileTab = recordMobileTabActivity(ids: tabIDs)
        guard let next = coreProfileDocumentRecordActivity(
            snapshot: snapshot.core, version: Int64(snapshot.version), tabIds: Array(tabIDs),
            now: dateProvider().timeIntervalSince1970, defaultSpaceTitle: Self.defaultSpaceTitle,
        ) else { return recordedMobileTab }
        return commit(BrowserTabSessionSnapshot(next), moveIntent: nil) || recordedMobileTab
    }

    func archivePage(before: BrowserTabArchiveCursor? = nil, limit: Int = 50) throws -> BrowserTabArchivePage {
        guard let archive = store as? any BrowserTabArchiveStoring
        else { throw BrowserTabArchiveError.unsupportedStore }
        return try archive.loadArchivePage(before: before, limit: limit)
    }

    func searchArchivePage(
        query: String, before: BrowserTabArchiveCursor? = nil, limit: Int = 50,
    ) async throws -> BrowserTabArchivePage {
        guard let archive = store as? any BrowserTabArchiveStoring
        else { throw BrowserTabArchiveError.unsupportedStore }
        return try await archive.searchArchivePage(query: query, before: before, limit: limit)
    }

    /// Capture before showing confirmation. Later closes must survive a clear
    /// even when their archive dates precede this boundary's entries.
    func archiveClearBoundary() async throws -> BrowserTabArchiveBoundary {
        guard let archive = store as? any BrowserTabArchiveStoring
        else { throw BrowserTabArchiveError.unsupportedStore }
        return try await archive.archiveClearBoundary()
    }

    @discardableResult func deleteArchivedTab(id: String) async -> Bool {
        await performArchiveMutation(.remove(id))
    }

    @discardableResult func clearArchive(through boundary: BrowserTabArchiveBoundary) async -> Bool {
        await performArchiveMutation(.clear(boundary))
    }

    /// Only an explicit Today close creates an archive entry. The entry uses the
    /// current shared row, never a stale sidebar or another scene's URL.
    @discardableResult func archiveTab(id: String, displayTitle: String? = nil) -> Bool {
        archiveTabEntry(id: id, displayTitle: displayTitle) != nil
    }

    /// Archives the tab and returns its archive entry's ID, to restore it by.
    @discardableResult func archiveTabEntry(id: String, displayTitle: String? = nil) -> String? {
        guard canRestoreArchivedTab,
              let tab = snapshot.tabs.first(where: { $0.id == id }), tab.placement == .temporary
        else { return nil }
        let archiveID = idProvider()
        guard !archiveID.isEmpty else { return nil }
        let entry = BrowserTabArchiveEntry(
            id: archiveID, tab: tab, archivedAt: dateProvider().timeIntervalSince1970,
            title: Self.nonempty(displayTitle),
        )
        archiveError = nil
        return apply([.deleteTab(id: id)], archiveAction: .insert(entry)) ? archiveID : nil
    }

    /// Restoring is a new logical tab. A deleted Space is never implicitly
    /// recreated, and the consumed archive identity cannot be restored twice.
    @discardableResult func restoreArchivedTab(id: String, toSpaceID: String? = nil) -> String? {
        guard canRestoreArchivedTab, let archive = store as? any BrowserTabArchiveStoring else { return nil }
        do {
            guard let entry = try archive.loadArchiveEntry(id: id) else {
                throw BrowserTabArchiveError.entryMissing
            }
            guard let destination = toSpaceID ?? entry.tab.spaceID,
                  snapshot.spaces?.contains(where: { $0.id == destination }) == true
            else {
                archiveError = String(mobile: "Choose an existing Space to restore this tab.")
                notify()
                return nil
            }
            guard let tabID = newID(type: .tab), tabID != entry.tab.id else {
                throw BrowserTabArchiveError.restoredTabIDNotFresh
            }
            let restored = BrowserTabSessionSnapshotTab(
                id: tabID, urlString: entry.tab.urlString, userTitleOverride: entry.tab.userTitleOverride,
                placement: .temporary, spaceID: destination,
                lastActivityTimestamp: dateProvider().timeIntervalSince1970,
            )
            let next = BrowserTabSessionSnapshot(
                spaces: snapshot.spaces, pinnedTabFolders: snapshot.pinnedTabFolders,
                tabs: snapshot.tabs + [restored],
            )
            try Self.validate(next)
            archiveError = nil
            return commit(next, moveIntent: nil, archiveAction: .restore(archiveID: id, tabID: tabID)) ? tabID : nil
        } catch {
            archiveError = Self.archiveErrorMessage(error)
            notify()
            return nil
        }
    }

    func observe(_ observer: @escaping (BrowserTabSessionSnapshot) -> Void) -> ObserverToken {
        let token = UUID()
        observers[token] = observer
        observer(snapshot)
        return token
    }

    func removeObserver(_ token: ObserverToken) { observers.removeValue(forKey: token) }

    func attachSyncService(_ service: BrowserSyncService) {
        if let previous = syncCoordinator as? BrowserSyncService, previous !== service {
            previous.setExpiryScheduler(nil)
            previous.setSnapshotApplier(nil)
            previous.setMobileTabApplier(nil)
            previous.setLocalPersistenceBlocked(true)
        }
        syncCoordinator = service
        service.setMobileTabApplier(self)
        service.setSnapshotApplier(self)
        service.setExpiryScheduler(self)
        service.setLocalPersistenceBlocked(hasUncommittedWrites)
        // Publish the saved list even when v7 was already enabled before the upgrade.
        syncMobileTabsDidChange()
    }

    /// The coordinator has already committed this canonical projection and cursor.
    /// A blocked document never retains a response to replay over recovered edits.
    func applyRemoteSyncSnapshot(_ snapshot: BrowserTabSessionSnapshot) {
        guard !hasUncommittedWrites, (try? Self.validate(snapshot)) != nil, self.snapshot != snapshot else { return }
        self.snapshot = snapshot
        notify()
    }

    func syncArchiveDidChange() {
        archiveRevision &+= 1
        notify()
    }

    @discardableResult func retryPersistence() -> Bool {
        guard !writeBuffer.isTerminal else { return false }
        guard !writeBuffer.writes.isEmpty else { return true }
        let succeeded = flush(writeBuffer.writes)
        notify()
        return succeeded
    }

    @discardableResult func createSpace(title: String, systemImageName: String = "globe") -> String? {
        guard let title = Self.nonempty(title), let id = newID(type: .space) else { return nil }
        return apply([.createSpace(id: id, data: .init(title: title, systemImageName: systemImageName))]) ? id : nil
    }

    @discardableResult func renameSpace(id: String, title: String) -> Bool {
        guard let title = Self.nonempty(title) else { return false }
        return apply([.patchSpace(id: id, fields: .init(title: title))])
    }

    @discardableResult func createTab(
        urlString: String = "about:blank", spaceID: String,
        placement: BrowserTabPlacement = .temporary, pinnedFolderID: String? = nil,
    ) -> String? {
        guard Self.nonempty(urlString) != nil, let id = newID(type: .tab) else { return nil }
        let date = coreSyncFormatActivity(seconds: dateProvider().timeIntervalSince1970)
        return apply([.createTab(id: id, data: .init(
            spaceID: spaceID, placement: placement, pinnedFolderID: pinnedFolderID,
            urlString: urlString, lastActivityAt: date,
        ))]) ? id : nil
    }

    @discardableResult func updateURL(tabID: String, urlString: String) -> Bool {
        guard Self.nonempty(urlString) != nil, let tab = snapshot.tabs.first(where: { $0.id == tabID }),
              tab.urlString != urlString else { return false }
        let activity = coreProfileDocumentActivity(
            previous: tab.lastActivityTimestamp, now: dateProvider().timeIntervalSince1970,
        )
        return apply([.patchTab(id: tabID, fields: .init(
            urlString: urlString, lastActivityAt: activity.map(BrowserSyncPatchValue.set) ?? .unchanged,
        ))])
    }

    /// Keeps the page's title so the tab shows it while unloaded. It stays on
    /// this device: sync never sends it.
    @discardableResult func setPageTitle(tabID: String, title: String) -> Bool {
        let title = Self.nonempty(title)
        guard canEdit, let index = snapshot.tabs.firstIndex(where: { $0.id == tabID }),
              snapshot.tabs[index].pageTitle != title else { return false }
        let tab = snapshot.tabs[index]
        var tabs = snapshot.tabs
        tabs[index] = BrowserTabSessionSnapshotTab(
            id: tab.id, urlString: tab.urlString, pinnedURLString: tab.pinnedURLString,
            userTitleOverride: tab.userTitleOverride, placement: tab.placement, spaceID: tab.spaceID,
            pinnedFolderID: tab.pinnedFolderID, lastActivityTimestamp: tab.lastActivityTimestamp,
            pinnedSiblingRank: tab.pinnedSiblingRank, pageTitle: title, systemImageName: tab.systemImageName,
        )
        let next = BrowserTabSessionSnapshot(
            version: snapshot.version, spaces: snapshot.spaces, pinnedTabFolders: snapshot.pinnedTabFolders,
            tabs: tabs, splitGroups: snapshot.splitGroups,
        )
        return commit(next, moveIntent: nil)
    }

    @discardableResult func renameTab(id: String, title: String?) -> Bool {
        apply([.patchTab(
            id: id,
            fields: .init(userTitleOverride: Self.nonempty(title).map(BrowserSyncPatchValue.set) ?? .clear),
        )])
    }

    @discardableResult func setPlacement(
        tabID: String, placement: BrowserTabPlacement, spaceID: String? = nil, pinnedFolderID: String? = nil,
    ) -> Bool {
        guard let tab = snapshot.tabs.first(where: { $0.id == tabID }),
              let destinationSpace = spaceID ?? tab.spaceID
        else {
            return false
        }
        return move(items: [.init(entityType: .tab, entityID: tabID)], destination: .tabs(
            spaceID: destinationSpace, placement: placement, pinnedFolderID: pinnedFolderID,
        ))
    }

    @discardableResult func setTabPinned(id: String, isPinned: Bool) -> Bool {
        setPlacement(tabID: id, placement: isPinned ? .spacePinned : .temporary)
    }

    @discardableResult func createFolder(
        spaceID: String, parentFolderID: String? = nil, title: String, systemImageName: String? = nil,
    ) -> String? {
        guard let title = Self.nonempty(title), let id = newID(type: .folder) else { return nil }
        return apply([.createFolder(id: id, data: .init(
            spaceID: spaceID, parentFolderID: parentFolderID, title: title, systemImageName: systemImageName,
        ))]) ? id : nil
    }

    @discardableResult func renameFolder(id: String, title: String) -> Bool {
        guard let title = Self.nonempty(title) else { return false }
        return apply([.patchFolder(id: id, fields: .init(title: title))])
    }

    @discardableResult func setFolderExpanded(id: String, isExpanded: Bool) -> Bool {
        guard let folder = snapshot.pinnedTabFolders?.first(where: { $0.id == id }),
              folder.isExpanded != isExpanded
        else {
            return false
        }
        let folders = snapshot.pinnedTabFolders?.map { value in
            value.id == id
                ? BrowserPinnedTabFolderSessionSnapshot(
                    id: value.id, spaceID: value.spaceID, parentFolderID: value.parentFolderID, title: value.title,
                    systemImageName: value.systemImageName, isExpanded: isExpanded,
                    pinnedSiblingRank: value.pinnedSiblingRank,
                )
                : value
        }
        return commit(.init(spaces: snapshot.spaces, pinnedTabFolders: folders, tabs: snapshot.tabs), moveIntent: nil)
    }

    @discardableResult func move(
        items: [BrowserSyncEntityReference], destination: BrowserSyncFolderDestination,
        before: BrowserSyncEntityReference? = nil, after: BrowserSyncEntityReference? = nil,
    ) -> Bool {
        guard !items.isEmpty, Set(items).count == items.count,
              before.map({ !items.contains($0) }) ?? true,
              after.map({ !items.contains($0) }) ?? true else { return false }
        return apply(
            [.move(items: items, destination: destination, before: before, after: after)],
            moveIntent: .init(items: items), recordTodayTransitions: true,
        )
    }

    @discardableResult func removeTab(id: String) -> Bool { delete(entity: .init(entityType: .tab, entityID: id)) }

    @discardableResult func delete(entity: BrowserSyncEntityReference) -> Bool {
        let operation: BrowserSyncFolderOperation =
            switch entity.entityType {
            case .space: .deleteSpace(id: entity.entityID)
            case .tab: .deleteTab(id: entity.entityID)
            case .folder: .deleteFolder(id: entity.entityID)
            }
        return apply([operation])
    }

    // MARK: Mobile tabs

    /// Several edits that the windows hear of once.
    func batch(_ edits: () -> Void) {
        guard !isBatching else { return edits() }
        isBatching = true
        edits()
        isBatching = false
        if needsNotification { notify() }
    }

    func mobileTab(id: String) -> BrowserSyncMobileTabEntry? {
        mobileTabs.first { $0.id == id }
    }

    /// Adds a mobile tab after the others and returns its identity.
    @discardableResult func createMobileTab(urlString: String = "about:blank", title: String? = nil) -> String? {
        guard canEdit, Self.nonempty(urlString) != nil else { return nil }
        let id = idProvider()
        guard !id.isEmpty, mobileTab(id: id) == nil else { return nil }
        let now = dateProvider()
        let entry = BrowserSyncMobileTabEntry(id: id, record: .init(
            urlString: urlString, title: Self.nonempty(title), createdAt: now, lastActivityAt: now,
        ))
        guard saveMobileTabs(mobileTabs + [entry]) else { return nil }
        return id
    }

    @discardableResult func updateMobileTab(id: String, urlString: String) -> Bool {
        guard Self.nonempty(urlString) != nil, let index = mobileTabs.firstIndex(where: { $0.id == id }),
              mobileTabs[index].record.urlString != urlString else { return false }
        var tabs = mobileTabs
        tabs[index].record = BrowserSyncMobileTabRecord(coreMobileTabNavigated(
            record: tabs[index].record.core, urlString: urlString, now: dateProvider().timeIntervalSinceReferenceDate,
        ))
        return saveMobileTabs(tabs)
    }

    @discardableResult func setMobileTabTitle(id: String, title: String) -> Bool {
        let title = coreMobileTabTitle(title: title)
        guard let index = mobileTabs.firstIndex(where: { $0.id == id }), mobileTabs[index].record.title != title
        else { return false }
        var tabs = mobileTabs
        tabs[index].record.title = title
        return saveMobileTabs(tabs)
    }

    /// Closes a mobile tab in all scenes on this device. A closed tab goes to this
    /// device's Archive; returns the archive entry's ID, to restore it by,
    /// or nil when nothing was archived.
    @discardableResult func closeMobileTab(id: String, archives: Bool = true, displayTitle: String? = nil) -> String? {
        guard canEdit, let entry = mobileTab(id: id) else { return nil }
        flushMobileTabSync()
        var archived: BrowserTabArchiveEntry?
        if archives, supportsArchive, entry.record.urlString != "about:blank" {
            let archiveID = idProvider()
            if !archiveID.isEmpty {
                archived = BrowserTabArchiveEntry(
                    id: archiveID,
                    tab: BrowserTabSessionSnapshotTab(
                        id: id, urlString: entry.record.urlString, placement: .temporary,
                        lastActivityTimestamp: entry.record.lastActivityAt?.timeIntervalSince1970,
                        pageTitle: entry.record.title,
                    ),
                    archivedAt: dateProvider().timeIntervalSince1970,
                    title: Self.nonempty(displayTitle) ?? entry.record.title,
                )
            }
        }
        let tabs = mobileTabs.filter { $0.id != id }
        guard saveMobileTabs(tabs, closing: true, archiving: archived) else { return nil }
        if archived != nil {
            archiveRevision &+= 1
            notify()
        }
        return archived?.id
    }

    /// Opens an archived tab again as a new mobile tab.
    @discardableResult func restoreArchivedMobileTab(archiveID: String) -> String? {
        guard canRestoreArchivedTab, let archive = store as? any BrowserTabArchiveStoring else { return nil }
        do {
            guard let entry = try archive.loadArchiveEntry(id: archiveID) else {
                throw BrowserTabArchiveError.entryMissing
            }
            let id = idProvider()
            guard !id.isEmpty, id != entry.tab.id, mobileTab(id: id) == nil else {
                throw BrowserTabArchiveError.restoredTabIDNotFresh
            }
            let now = dateProvider()
            let restored = BrowserSyncMobileTabEntry(id: id, record: .init(
                urlString: entry.tab.urlString, title: entry.tab.pageTitle ?? entry.title, createdAt: now,
                lastActivityAt: now,
            ))
            archiveError = nil
            guard saveMobileTabs(mobileTabs + [restored], restoringArchiveID: archiveID) else {
                return nil
            }
            archiveRevision &+= 1
            notify()
            return id
        } catch {
            archiveError = Self.archiveErrorMessage(error)
            notify()
            return nil
        }
    }

    /// Queues mobile tab edits still waiting for their pause, for example
    /// before the app goes to the background.
    func flushMobileTabSync() {
        mobileTabFlushTask?.cancel()
        mobileTabFlushTask = nil
        guard mobileTabsNeedSync, let mobileTabStore else { return }
        mobileTabsNeedSync = false
        do {
            guard let state = try mobileTabStore.loadSyncMobileTabState() else { return }
            let operations = publication(mobileTabs, state: state).operations.map(BrowserSyncMobileTabOperation.init)
            guard !operations.isEmpty else { return }
            if try mobileTabStore.saveMobileTabs(
                mobileTabs,
                operations: operations,
                archiving: nil,
                restoringArchiveID: nil,
            ) {
                (syncCoordinator as? BrowserSyncService)?.scheduleQueuedPush()
            }
        } catch {
            mobileTabsNeedSync = true
            mobileTabError = String(mobile: "Tabs could not be saved. Try again.")
            notify()
        }
    }

    func localSyncMobileTabs() -> [BrowserSyncMobileTabEntry] {
        publication(mobileTabs, state: nil).entries.map(BrowserSyncMobileTabEntry.init)
    }

    /// Only this installation edits its tabs. A pull never navigates or closes a local page.
    func syncMobileTabsDidChange() {
        mobileTabsNeedSync = true
        flushMobileTabSync()
    }

    /// Deletes opened files that no tab and no archive entry holds. Those from `date` on may still be on their way to
    /// a tab.
    func removeUnusedFiles(madeBefore date: Date, in directory: URL = BrowserMobileOpenedFiles.directory) async {
        guard let archive = store as? any BrowserTabArchiveStoring,
              let archived = try? await archived(BrowserMobileOpenedFiles.scheme + "://", in: archive) else { return }
        let addresses = archived.map(\.tab.urlString) + mobileTabs.map(\.record.urlString)
        await Task.detached(priority: .utility) {
            BrowserMobileOpenedFiles.keepOnly(addresses, madeBefore: date, in: directory)
        }.value
    }

    /// The copy `BrowserMobileSettingsBackup` keeps, as the database goes with the app.
    private func keepAutomaticTabArchival() {
        let choice = automaticTabArchivalEnabled ? temporaryTabLifetime.rawValue : "off"
        preferences.set(choice, forKey: BrowserMobileSettingsBackup.archivalKey)
    }

    /// Puts the choice of the app's earlier installation into the new database, once.
    private func restoreAutomaticTabArchival(in sqlite: BrowserSQLiteSessionStore) throws {
        guard preferences.bool(forKey: BrowserMobileSettingsBackup.restoredArchivalKey) else { return }
        let choice = preferences.string(forKey: BrowserMobileSettingsBackup.archivalKey)
        if let lifetime = choice.flatMap(BrowserTemporaryTabLifetime.init(rawValue:)) {
            try sqlite.saveAutomaticTabArchival(enabled: true, lifetime: lifetime)
        }
        preferences.removeObject(forKey: BrowserMobileSettingsBackup.restoredArchivalKey)
    }

    private func publication(
        _ tabs: [BrowserSyncMobileTabEntry],
        state: BrowserSyncMobileTabState?,
    ) -> CoreMobileTabPublication {
        // Chats and opened files are on this device only.
        let webTabs = tabs.filter {
            BrowserMobileChatThread.id(in: $0.record.urlString) == nil
                && !BrowserMobileOpenedFiles.isAddress($0.record.urlString)
        }
        return coreMobileTabPublication(device: mobileTabDevice, tabs: webTabs.map(\.core), state: state?.core)
    }

    private func recordMobileTabActivity(ids: Set<String>) -> Bool {
        guard let activity = coreMobileTabsRecordActivity(
            tabs: mobileTabs.map(\.core), ids: Array(ids), now: dateProvider().timeIntervalSinceReferenceDate,
        ) else { return false }
        return saveMobileTabs(activity.tabs.map(BrowserSyncMobileTabEntry.init))
    }

    /// A close queues the new list in the same transaction. Other edits wait for a pause.
    private func saveMobileTabs(
        _ tabs: [BrowserSyncMobileTabEntry], closing: Bool = false, archiving entry: BrowserTabArchiveEntry? = nil,
        restoringArchiveID: String? = nil,
    ) -> Bool {
        guard canEdit else { return false }
        if let mobileTabStore {
            do {
                var operations = [BrowserSyncMobileTabOperation]()
                if closing, let state = try mobileTabStore.loadSyncMobileTabState() {
                    operations = publication(tabs, state: state).operations.map(BrowserSyncMobileTabOperation.init)
                }
                if try mobileTabStore.saveMobileTabs(
                    tabs, operations: operations, archiving: entry, restoringArchiveID: restoringArchiveID,
                ) {
                    (syncCoordinator as? BrowserSyncService)?.scheduleQueuedPush()
                }
            } catch {
                if restoringArchiveID != nil {
                    archiveError = error is BrowserTabArchiveError
                        ? Self.archiveErrorMessage(error)
                        : String(mobile: "This archive action could not be completed. Try again.")
                } else if entry != nil, error is BrowserTabArchiveError {
                    archiveError = Self.archiveErrorMessage(error)
                } else {
                    mobileTabError = String(mobile: "Tabs could not be saved. Try again.")
                }
                notify()
                return false
            }
        }
        mobileTabs = tabs
        tabPins.keep(savedTabIDs: Set(tabs.map(\.id)))
        mobileTabError = nil
        mobileTabsNeedSync = !closing
        if mobileTabsNeedSync {
            scheduleMobileTabFlush()
        }
        notify()
        return true
    }

    private func scheduleMobileTabFlush() {
        mobileTabFlushTask?.cancel()
        let debounce = mobileTabDebounce
        mobileTabFlushTask = Task { @MainActor [weak self] in
            do {
                try await Task.browserSleep(for: debounce)
            } catch {
                return
            }
            self?.flushMobileTabSync()
        }
    }

    private func requestAutomaticArchivalCheck() {
        (syncCoordinator as? BrowserSyncService)?.requestExpirySweep()
        updateLocalArchivalTimer()
        if automaticArchivalCheckInterval != nil {
            Task { @MainActor [weak self] in self?.performAutomaticTabArchivalCheck() }
        }
    }

    private func updateLocalArchivalTimer() {
        guard expiryLeases.values.contains(where: \.isActive), let interval = automaticArchivalCheckInterval else {
            localArchivalTask?.cancel()
            localArchivalTask = nil
            return
        }
        guard localArchivalTask == nil else { return }
        localArchivalTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                guard self != nil else { return }
                self?.performAutomaticTabArchivalCheck()
                do {
                    try await Task.browserSleep(for: interval)
                } catch {
                    return
                }
            }
        }
    }

    /// The archive entries whose address holds `prefix`.
    private func archived(
        _ prefix: String, in archive: any BrowserTabArchiveStoring,
    ) async throws -> [BrowserTabArchiveEntry] {
        var matches = [BrowserTabArchiveEntry]()
        var cursor: BrowserTabArchiveCursor?
        repeat {
            let page = try await archive.searchArchivePage(query: prefix, before: cursor, limit: 50)
            matches += page.entries
            cursor = page.nextCursor
        } while cursor != nil
        return matches
    }

    /// Deletes the chat or the opened file behind the address once nothing leads to it.
    private func removeUnusedPage(_ address: String, in archive: any BrowserTabArchiveStoring) async {
        guard !mobileTabs.contains(where: { $0.record.urlString == address }),
              !snapshot.tabs.contains(where: { $0.urlString == address })
        else { return }
        if let id = BrowserMobileChatThread.id(in: address) {
            BrowserMobileChatThread(id: id).remove()
        } else if BrowserMobileOpenedFiles.isAddress(address),
                  await (try? archived(address, in: archive))?.isEmpty == true
        {
            // A duplicated tab shows the same file, so another entry may still hold it.
            BrowserMobileOpenedFiles.remove(address)
        }
    }

    private func performArchiveMutation(_ mutation: ArchiveMutation) async -> Bool {
        guard canManageArchive, let archive = store as? any BrowserTabArchiveStoring else { return false }
        isArchiveOperationInFlight = true
        archiveError = nil
        notify()
        defer {
            isArchiveOperationInFlight = false
            notify()
        }
        do {
            switch mutation {
            case .remove(let id):
                let address = try archive.loadArchiveEntry(id: id)?.tab.urlString
                if try await archive.removeArchiveEntry(id: id), let address {
                    await removeUnusedPage(address, in: archive)
                }
            case .clear(let boundary):
                let pages = try await archived("openarc://chat/", in: archive)
                    + archived(BrowserMobileOpenedFiles.scheme + "://", in: archive)
                _ = try await archive.clearArchive(through: boundary)
                for entry in pages where try archive.loadArchiveEntry(id: entry.id) == nil {
                    await removeUnusedPage(entry.tab.urlString, in: archive)
                }
            }
            // Missing/previously removed entries are successful idempotent
            // actions. Refresh other windows that may still display them.
            archiveRevision &+= 1
            return true
        } catch {
            archiveError = error is BrowserTabArchiveError
                ? Self.archiveErrorMessage(error)
                : String(mobile: "This archive action could not be completed. Try again.")
            return false
        }
    }

    private func apply(
        _ operations: [BrowserSyncFolderOperation], moveIntent: BrowserSyncMoveIntent? = nil,
        archiveAction: BrowserTabArchiveAction? = nil, recordTodayTransitions: Bool = false,
    ) -> Bool {
        guard canEdit, let next = coreProfileDocumentApply(
            snapshot: snapshot.core, version: Int64(snapshot.version), operations: operations.map(\.core),
            todayTransitionsAt: recordTodayTransitions ? dateProvider().timeIntervalSince1970 : nil,
            defaultSpaceTitle: Self.defaultSpaceTitle,
        ) else { return false }
        return commit(BrowserTabSessionSnapshot(next), moveIntent: moveIntent, archiveAction: archiveAction)
    }

    /// Returns whether the user action was admitted, including a bounded failed
    /// write retained for Retry. A rejected tail never replaces the visible tree.
    private func commit(
        _ next: BrowserTabSessionSnapshot, moveIntent: BrowserSyncMoveIntent?,
        archiveAction: BrowserTabArchiveAction? = nil,
    ) -> Bool {
        guard canEdit else { return false }
        let write = BrowserSessionWrite(
            snapshot: next,
            origin: .local(syncMove: moveIntent),
            archiveAction: archiveAction,
        )
        if hasUncommittedWrites {
            guard writeBuffer.append(write) else { blockAndNotify()
                return false
            }
            snapshot = next
            _ = flush(writeBuffer.writes)
        } else {
            do {
                try store.writeSessionBatch([write])
                snapshot = next
                if archiveAction != nil {
                    archiveRevision &+= 1
                }
                syncCoordinator?.schedulePush(snapshot: next)
            } catch {
                if archiveAction != nil, error is BrowserTabArchiveError {
                    archiveError = Self.archiveErrorMessage(error)
                    notify()
                    return false
                }
                guard writeBuffer.append(write) else { blockAndNotify()
                    return false
                }
                writeBuffer.recordFailure(error)
                snapshot = next
                syncCoordinator?.setLocalPersistenceBlocked(true)
            }
        }
        notify()
        return true
    }

    private func flush(_ writes: [BrowserSessionWrite]) -> Bool {
        do {
            try store.writeSessionBatch(writes)
            if writes.contains(where: { $0.archiveAction != nil }) {
                archiveRevision &+= 1
                archiveError = nil
            }
            writeBuffer.clearAfterSuccess()
            syncCoordinator?.setLocalPersistenceBlocked(false)
            syncCoordinator?.schedulePull()
            syncCoordinator?.schedulePush(snapshot: snapshot)
            return true
        } catch {
            writeBuffer.recordFailure(error)
            syncCoordinator?.setLocalPersistenceBlocked(true)
            return false
        }
    }

    private func blockAndNotify() {
        syncCoordinator?.setLocalPersistenceBlocked(true)
        notify()
    }

    private func newID(type: BrowserSyncChange.EntityType) -> String? {
        let id = idProvider()
        guard !id.isEmpty else { return nil }
        let exists =
            switch type {
            case .space: snapshot.spaces?.contains { $0.id == id } ?? false
            case .tab: snapshot.tabs.contains { $0.id == id }
            case .folder: snapshot.pinnedTabFolders?.contains { $0.id == id } ?? false
            }
        return exists ? nil : id
    }

    private func notify() {
        needsNotification = true
        guard !isNotifying, !isBatching else { return }
        isNotifying = true
        defer { isNotifying = false }
        while needsNotification {
            needsNotification = false
            for token in Array(observers.keys) {
                observers[token]?(snapshot)
            }
        }
    }
}

// MARK: - BrowserMobileTabStoring

/// The profile store that keeps this device's mobile tabs and queues their writes.
protocol BrowserMobileTabStoring: AnyObject {
    func loadMobileTabs() throws -> [BrowserSyncMobileTabEntry]?
    func loadSyncMobileTabState() throws -> BrowserSyncMobileTabState?
    @discardableResult func saveMobileTabs(
        _ tabs: [BrowserSyncMobileTabEntry], operations: [BrowserSyncMobileTabOperation],
        archiving entry: BrowserTabArchiveEntry?, restoringArchiveID: String?,
    ) throws -> Bool
}

// MARK: - BrowserSQLiteSessionStore + BrowserMobileTabStoring

extension BrowserSQLiteSessionStore: BrowserMobileTabStoring {}

// MARK: - BrowserMobileProfileDocumentError

enum BrowserMobileProfileDocumentError: Error, Equatable {
    case invalidSnapshot
}
