// BrowserMobileDownloads.swift

import Foundation
import WebKit

// MARK: - BrowserMobileDownload

struct BrowserMobileDownload: Identifiable, Equatable {
    enum Status: String { case downloading, saving, completed, cancelled, failed }

    let id: UUID
    var filename: String
    var sourceURL: URL?
    var status: Status
    var receivedBytes: Int64
    var totalBytes: Int64?
    var error: String?
    /// The page made the file itself (`blob:` or `data:`), so `sourceURL` is the page.
    var isGenerated = false

    /// What the list can be narrowed to.
    var kind: CoreMobileDownloadKind { coreMobileDownloadKind(filename: filename) }

    /// The file's own address, for Copy Link.
    var linkURL: URL? {
        guard !isGenerated, let sourceURL,
              ["http", "https"].contains(sourceURL.scheme?.lowercased()) else { return nil }
        return sourceURL
    }
}

extension BrowserMobileDownload {
    init?(_ core: CoreMobileDownload) {
        guard let id = UUID(uuidString: core.id) else { return nil }
        self.init(
            id: id, filename: core.filename, sourceURL: core.sourceUrl.flatMap(URL.init(string:)),
            status: .init(core.status), receivedBytes: core.receivedBytes, totalBytes: core.totalBytes,
            error: core.error, isGenerated: core.isGenerated,
        )
    }

    var core: CoreMobileDownload {
        .init(
            id: id.uuidString, filename: filename, sourceUrl: sourceURL?.absoluteString, status: status.core,
            receivedBytes: receivedBytes, totalBytes: totalBytes, error: error, isGenerated: isGenerated,
        )
    }
}

extension BrowserMobileDownload.Status {
    init(_ core: CoreMobileDownloadStatus) {
        self =
            switch core {
            case .downloading: .downloading
            case .saving: .saving
            case .completed: .completed
            case .cancelled: .cancelled
            case .failed: .failed
            }
    }

    var core: CoreMobileDownloadStatus {
        switch self {
        case .downloading: .downloading
        case .saving: .saving
        case .completed: .completed
        case .cancelled: .cancelled
        case .failed: .failed
        }
    }
}

// MARK: - BrowserMobileDownloadClearScope

struct BrowserMobileDownloadClearScope: Equatable {
    // MARK: Internal

    let ids: Set<UUID>

    // MARK: Fileprivate

    fileprivate let ownerID: UUID

    var count: Int { ids.count }

    init(ids: Set<UUID>, ownerID: UUID) {
        self.ids = ids
        self.ownerID = ownerID
    }

    /// Only those of `shown`, when the list is narrowed to a kind.
    func limited(to shown: Set<UUID>) -> Self { .init(ids: ids.intersection(shown), ownerID: ownerID) }
}

// MARK: - BrowserMobileDownloadClearResult

enum BrowserMobileDownloadClearResult: Equatable {
    case removed, busy, invalidScope, failed
}

// MARK: - BrowserMobileDownloadExportLease

@MainActor final class BrowserMobileDownloadExportLease {
    // MARK: Internal

    let url: URL
    let downloadID: UUID

    // MARK: Private

    private var onFinish: (@MainActor () -> Void)?

    init(url: URL, downloadID: UUID, onFinish: @escaping @MainActor () -> Void) {
        self.url = url
        self.downloadID = downloadID
        self.onFinish = onFinish
    }

    isolated deinit { onFinish?() }

    func finish() {
        let callback = onFinish
        onFinish = nil
        callback?()
    }
}

// MARK: - BrowserMobileDownloadQuestions

/// The profile's windows that can ask about a download, and what they still ask.
/// WebKit waits for each answer, so a window that goes away answers no.
@MainActor final class BrowserMobileDownloadQuestions {
    // MARK: Internal

    typealias Answer = @MainActor (Bool) -> Void
    typealias Ask = @MainActor (BrowserMobileDownload, _ answer: @escaping Answer) -> Void
    /// Offers the passes in a file to Wallet. False when the file holds none; the file may go once it answers.
    typealias AddPasses = @MainActor (URL) async -> Bool

    // MARK: Private

    /// The one in front is last.
    private var windows = [(id: ObjectIdentifier, addPasses: AddPasses?, ask: Ask)]()
    private var open = [UUID: (window: ObjectIdentifier, answer: Answer)]()
    private var hadWindow = false

    /// Whether the window in front can offer passes to Wallet.
    var canAddPasses: Bool { windows.last?.addPasses != nil }

    func add(_ window: ObjectIdentifier, addPasses: AddPasses? = nil, ask: @escaping Ask) {
        hadWindow = true
        windows.removeAll { $0.id == window }
        windows.append((window, addPasses, ask))
    }

    func addPasses(from file: URL) async -> Bool {
        guard let addPasses = windows.last?.addPasses else { return false }
        return await addPasses(file)
    }

    func bringToFront(_ window: ObjectIdentifier) {
        guard let index = windows.firstIndex(where: { $0.id == window }) else { return }
        windows.append(windows.remove(at: index))
    }

    func remove(_ window: ObjectIdentifier) {
        windows.removeAll { $0.id == window }
        for (id, question) in open where question.window == window {
            open.removeValue(forKey: id)
            question.answer(false)
        }
    }

    /// With every window gone the answer is no. A profile that never had one lets its transfers go ahead.
    func ask(about download: BrowserMobileDownload, answer: @escaping Answer) {
        guard let window = windows.last else { return answer(!hadWindow) }
        open[download.id] = (window.id, answer)
        window.ask(download) { [weak self] accepted in
            self?.open.removeValue(forKey: download.id)?.answer(accepted)
        }
    }
}

// MARK: - BrowserMobileDownloads

/// A profile owns this coordinator independently of its windows and page views.
/// WebKit supplies and retains the transfer's authenticated request; no URL is
/// fetched again here, and authentication/TLS handling remains with WebKit.
@MainActor final class BrowserMobileDownloads: NSObject, WKDownloadDelegate {
    // MARK: Private

    private final class Transfer {
        // MARK: Internal

        let id: UUID
        let download: WKDownload
        let isPrivate: Bool
        /// Goes to Wallet instead of the list.
        var isPass = false
        var file: URL?

        init(id: UUID, download: WKDownload, isPrivate: Bool) { self.id = id
            self.download = download
            self.isPrivate = isPrivate
        }
    }

    // MARK: Internal

    private(set) var entries = [BrowserMobileDownload]()
    /// Asked once a transfer knows its file name, before anything is written:
    /// no drops the transfer and its entry.
    let questions = BrowserMobileDownloadQuestions()
    private(set) var isLoading = false
    private(set) var error: String?
    /// Files swiped off the list while Undo is offered. They are whole until `deleteAside`.
    private(set) var asideIDs = Set<UUID>()

    private let disk: any BrowserMobileDownloadStoring
    private let clearOwnerID = UUID()
    private var activeClearScope: BrowserMobileDownloadClearScope?
    private var failedClearScope: BrowserMobileDownloadClearScope?
    private var transfers = [ObjectIdentifier: Transfer]()
    private var pendingCompletions = [UUID: BrowserMobileDownload]()
    private var completionFailures = Set<UUID>()
    private var pendingDiscards = Set<UUID>()
    private var diskCleanupIDs = Set<UUID>()
    private var persistedIDs = Set<UUID>()
    private var failedRemovals = Set<UUID>()
    private var removingIDs = Set<UUID>()
    private var renamingIDs = Set<UUID>()
    private var exportTokens = [UUID: UUID]()
    /// Files that private pages downloaded, known until the app quits.
    private var privateIDs = Set<UUID>()
    private var latestDiskState: BrowserMobileDownloadDiskState?
    private var loadFailed = false
    private var observers = [UUID: @MainActor () -> Void]()
    private var progressTask: Task<Void, Never>?
    private var hasLoaded = false
    private var isRetryingPersistence = false

    var canRetryPersistence: Bool {
        !hasLoaded || !completionFailures.isEmpty || !pendingDiscards.isEmpty || !diskCleanupIDs.isEmpty
            || !failedRemovals.isEmpty || failedClearScope != nil
    }

    var canClearCompleted: Bool {
        hasLoaded && activeClearScope == nil && failedClearScope == nil && !capturableCompletedIDs.isEmpty
    }

    var isClearingCompleted: Bool { activeClearScope != nil }

    private var capturableCompletedIDs: Set<UUID> {
        persistedIDs.subtracting(asideIDs).subtracting(pendingCompletions.keys).subtracting(transfers.values.map(\.id))
    }

    init(directory: URL) {
        self.disk = BrowserMobileDownloadDisk(directory: directory)
        super.init()
    }

    init(disk: any BrowserMobileDownloadStoring) {
        self.disk = disk
        super.init()
    }

    /// A generated transfer may have no committed source page. Filtering only
    /// the engine's supplied URL would let its original-request fallback retain
    /// a blob token or the entire data URL in the durable manifest.
    static func persistentSourceURL(sourceURL: URL?, requestURL: URL?) -> URL? {
        coreMobileDownloadSourceUrl(sourceUrl: sourceURL?.absoluteString, requestUrl: requestURL?.absoluteString)
            .flatMap(URL.init(string:))
    }

    static func isGenerated(_ url: URL?) -> Bool {
        ["blob", "data"].contains(url?.scheme?.lowercased())
    }

    func captureCompletedClear() -> BrowserMobileDownloadClearScope? {
        guard canClearCompleted else { return nil }
        return .init(ids: capturableCompletedIDs, ownerID: clearOwnerID)
    }

    func clearCompleted(_ scope: BrowserMobileDownloadClearScope) async -> BrowserMobileDownloadClearResult {
        guard scope.ownerID == clearOwnerID, !scope.ids.isEmpty else { return .invalidScope }
        guard hasLoaded, activeClearScope == nil, failedClearScope == nil else { return .busy }
        return await performClear(scope)
    }

    func canDelete(id: UUID) -> Bool {
        hasLoaded && persistedIDs.contains(id) && !removingIDs.contains(id) && !renamingIDs.contains(id)
            && !isReservedForClear(id)
            && !exportTokens.values.contains(id) && pendingCompletions[id] == nil
            && !transfers.values.contains(where: { $0.id == id })
    }

    func isDeleting(id: UUID) -> Bool { removingIDs.contains(id) || activeClearScope?.ids.contains(id) == true }

    func remove(id: UUID) async -> Bool {
        guard canDelete(id: id) else {
            return hasLoaded && !persistedIDs.contains(id) && !entries.contains(where: { $0.id == id })
        }
        removingIDs.insert(id)
        notify()
        defer { removingIDs.remove(id)
            notify()
        }
        do {
            let state = try await disk.removeState(id: id)
            failedRemovals.remove(id)
            publish(state)
            refreshError()
            return true
        } catch {
            failedRemovals.insert(id)
            refreshError()
            return false
        }
    }

    func setAside(id: UUID) -> Bool {
        guard canDelete(id: id), asideIDs.insert(id).inserted else { return false }
        notify()
        return true
    }

    /// Undo: the row is back in its place.
    func bringBack(id: UUID) {
        guard asideIDs.remove(id) != nil else { return }
        notify()
    }

    /// Undo is no longer offered. A file that cannot go comes back to the list with the reason.
    func deleteAside(id: UUID) {
        guard asideIDs.contains(id) else { return }
        Task { [self] in
            _ = await remove(id: id)
            bringBack(id: id)
        }
    }

    /// Gives a finished file the name the person typed. A file that is being saved elsewhere or removed keeps its name.
    func rename(id: UUID, to typed: String) async -> Bool {
        guard canDelete(id: id), !failedRemovals.contains(id),
              let entry = entries.first(where: { $0.id == id && $0.status == .completed }) else { return false }
        guard let filename = coreMobileDownloadRenamed(filename: entry.filename, typed: typed) else { return true }
        renamingIDs.insert(id)
        notify()
        defer {
            renamingIDs.remove(id)
            notify()
        }
        guard let state = try? await disk.renameState(id: id, to: filename) else { return false }
        publish(state)
        return true
    }

    func acquireExport(id: UUID) async throws -> BrowserMobileDownloadExportLease {
        guard !removingIDs.contains(id), !renamingIDs.contains(id), !failedRemovals.contains(id),
              !isReservedForClear(id)
        else {
            throw BrowserMobileDownloadError.busy
        }
        guard persistedIDs.contains(id), entries.contains(where: { $0.id == id && $0.status == .completed }) else {
            throw BrowserMobileDownloadError.notCompleted
        }
        let token = UUID()
        exportTokens[token] = id
        notify()
        do {
            try Task.checkCancellation()
            let url = try await disk.exportURL(id: id)
            try Task.checkCancellation()
            return BrowserMobileDownloadExportLease(url: url, downloadID: id) { [self] in
                releaseExport(token: token)
            }
        } catch {
            releaseExport(token: token)
            throw error
        }
    }

    func observe(_ observer: @escaping @MainActor () -> Void) -> UUID {
        let id = UUID()
        observers[id] = observer
        return id
    }

    func removeObserver(_ id: UUID) { observers.removeValue(forKey: id) }

    func load() async {
        guard !isLoading else { return }
        isLoading = true
        notify()
        do {
            let state = try await disk.snapshot()
            publish(state)
            hasLoaded = true
            loadFailed = false
            refreshError()
        } catch {
            loadFailed = true
            refreshError()
        }
        isLoading = false
        notify()
    }

    func retryPersistence() async {
        guard !isRetryingPersistence else { return }
        isRetryingPersistence = true
        defer { isRetryingPersistence = false }
        await load()
        guard hasLoaded else { return }
        for id in Array(completionFailures) {
            if let entry = pendingCompletions[id] {
                await commitCompletion(entry)
            }
        }
        if let scope = failedClearScope, activeClearScope == nil {
            _ = await performClear(scope)
        }
        for id in Array(failedRemovals) {
            _ = await remove(id: id)
        }
        for id in Array(pendingDiscards) {
            await discardIncompleteDownload(id: id)
        }
        do {
            try await publish(disk.retryCleanup())
            refreshError()
            notify()
        } catch {
            reportCleanupFailure()
        }
    }

    /// A private page's file is kept without the address it came from. Its name stays: the file is in the app's own
    /// folder, and only the list leads to it.
    func adopt(_ download: WKDownload, sourceURL: URL?, isPrivate: Bool) {
        let key = ObjectIdentifier(download)
        guard transfers[key] == nil else { return }
        let entry = BrowserMobileDownload(
            id: UUID(), filename: "Download",
            sourceURL: Self.persistentSourceURL(sourceURL: sourceURL, requestURL: download.originalRequest?.url),
            status: .downloading, receivedBytes: 0, totalBytes: nil, error: nil,
            isGenerated: Self.isGenerated(download.originalRequest?.url),
        )
        transfers[key] = Transfer(id: entry.id, download: download, isPrivate: isPrivate)
        if isPrivate { privateIDs.insert(entry.id) }
        entries.insert(entry, at: 0)
        download.delegate = self
        startProgressUpdates()
        notify()
    }

    /// Whether a private page downloaded the file, so it opens in a private tab.
    func isPrivate(id: UUID) -> Bool { privateIDs.contains(id) }

    func cancel(id: UUID) {
        guard let pair = transfers.first(where: { $0.value.id == id }) else { return }
        let transfer = pair.value
        transfers.removeValue(forKey: pair.key)
        transfer.download.delegate = nil
        update(id) { $0.status = .cancelled
            $0.error = nil
        }
        stopProgressUpdatesIfIdle()
        // Wait for WebKit to stop writing before removing the partial file.
        transfer.download.cancel { [weak self, disk] _ in
            Task {
                if let self {
                    await self.discardIncompleteDownload(id: id)
                } else {
                    _ = try? await disk.discardState(id: id)
                }
            }
        }
        notify()
    }

    func exportURL(id: UUID) async throws -> URL {
        guard entries.contains(where: { $0.id == id && $0.status == .completed }) else {
            throw BrowserMobileDownloadError.notCompleted
        }
        return try await disk.exportURL(id: id)
    }

    func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
        completionHandler: @escaping @MainActor (URL?) -> Void,
    ) {
        let key = ObjectIdentifier(download)
        guard let transfer = transfers[key] else { completionHandler(nil)
            return
        }
        let filename = BrowserMobileDownloadDisk.safeFilename(suggestedFilename)
        update(transfer.id) {
            $0.filename = filename
            $0.totalBytes = response.expectedContentLength >= 0 ? response.expectedContentLength : nil
            $0.isGenerated = $0.isGenerated || Self.isGenerated(response.url)
        }
        notify()
        guard let entry = entries.first(where: { $0.id == transfer.id }) else {
            prepareDestination(key: key, transfer: transfer, filename: filename, completionHandler: completionHandler)
            return
        }
        // Wallet asks about a pass itself, once the file is here.
        if questions.canAddPasses, response.expectedContentLength <= BrowserMobileWallet.maximumBytes,
           BrowserMobileWallet.isPass(filename: filename, mimeType: response.mimeType)
        {
            transfer.isPass = true
            prepareDestination(key: key, transfer: transfer, filename: filename, completionHandler: completionHandler)
            return
        }
        questions.ask(about: entry) { [weak self] accepted in
            guard let self, transfers[key] === transfer else {
                completionHandler(nil)
                return
            }
            guard accepted else {
                // Nothing was written yet: the transfer leaves no trace.
                transfers.removeValue(forKey: key)
                download.delegate = nil
                entries.removeAll { $0.id == transfer.id }
                stopProgressUpdatesIfIdle()
                completionHandler(nil)
                notify()
                return
            }
            prepareDestination(key: key, transfer: transfer, filename: filename, completionHandler: completionHandler)
        }
    }

    func downloadDidFinish(_ download: WKDownload) {
        let key = ObjectIdentifier(download)
        guard let transfer = transfers.removeValue(forKey: key),
              var entry = entries.first(where: { $0.id == transfer.id }) else { return }
        if transfer.isPrivate {
            entry.sourceURL = nil
        }
        download.delegate = nil
        stopProgressUpdatesIfIdle()
        if transfer.isPass, let file = transfer.file {
            update(entry.id) { $0.status = .saving }
            notify()
            Task { [self, entry] in await addToWallet(entry, file: file) }
            return
        }
        save(entry)
    }

    func download(_ download: WKDownload, didFailWithError _: Error, resumeData _: Data?) {
        fail(key: ObjectIdentifier(download), message: String(mobile: "downloads.error.transfer"))
    }

    /// Shared by terminal WebKit callbacks and deferred cleanup Retry.
    func discardIncompleteDownload(id: UUID) async {
        do {
            try await acceptCleanup(disk.discardState(id: id), id: id)
        } catch {
            reportCleanupFailure(id: id)
        }
    }

    private func save(_ entry: BrowserMobileDownload) {
        pendingCompletions[entry.id] = entry
        update(entry.id) { $0.status = .saving }
        notify()
        Task { [self, entry] in await commitCompletion(entry) }
    }

    /// A pass leaves the list once Wallet has it. A file Wallet cannot read is asked about as any other.
    private func addToWallet(_ entry: BrowserMobileDownload, file: URL) async {
        if await questions.addPasses(from: file) {
            await drop(entry.id)
            return
        }
        questions.ask(about: entry) { [self] accepted in
            if accepted {
                save(entry)
            } else {
                Task { await drop(entry.id) }
            }
        }
    }

    private func drop(_ id: UUID) async {
        entries.removeAll { $0.id == id }
        notify()
        await discardIncompleteDownload(id: id)
    }

    private func prepareDestination(
        key: ObjectIdentifier, transfer: Transfer, filename: String,
        completionHandler: @escaping @MainActor (URL?) -> Void,
    ) {
        Task { [self] in
            let url: URL
            do {
                url = try await disk.prepare(id: transfer.id, filename: filename)
            } catch {
                fail(key: key, message: String(mobile: "downloads.error.destination"))
                completionHandler(nil)
                return
            }
            guard transfers[key] === transfer else {
                completionHandler(nil)
                await discardIncompleteDownload(id: transfer.id)
                return
            }
            transfer.file = url
            completionHandler(url)
        }
    }

    private func isReservedForClear(_ id: UUID) -> Bool {
        activeClearScope?.ids.contains(id) == true || failedClearScope?.ids.contains(id) == true
    }

    private func performClear(_ scope: BrowserMobileDownloadClearScope) async -> BrowserMobileDownloadClearResult {
        let surviving = scope.ids.intersection(persistedIDs)
        let busy = removingIDs.union(renamingIDs)
            .union(failedRemovals)
            .union(exportTokens.values)
            .union(pendingCompletions.keys)
            .union(transfers.values.map(\.id))
        guard surviving.isDisjoint(with: busy) else { return .busy }
        guard !surviving.isEmpty else {
            failedClearScope = nil
            refreshError()
            notify()
            return .removed
        }
        // Reserve synchronously before disk work or observer callbacks. Failed
        // batches retain their whole captured scope for a single explicit Retry.
        activeClearScope = scope
        notify()
        defer {
            activeClearScope = nil
            notify()
        }
        do {
            let state = try await disk.removeState(ids: surviving)
            failedClearScope = nil
            publish(state)
            refreshError()
            return .removed
        } catch {
            failedClearScope = scope
            refreshError()
            return .failed
        }
    }

    private func commitCompletion(_ entry: BrowserMobileDownload) async {
        update(entry.id) { $0.status = .saving
            $0.error = nil
        }
        notify()
        do {
            let state = try await disk.completeState(entry)
            pendingCompletions.removeValue(forKey: entry.id)
            completionFailures.remove(entry.id)
            publish(state)
            refreshError()
        } catch {
            let message = String(mobile: "downloads.error.save")
            completionFailures.insert(entry.id)
            update(entry.id) { $0.status = .failed
                $0.error = message
            }
            refreshError()
        }
        notify()
    }

    private func fail(key: ObjectIdentifier, message: String) {
        guard let transfer = transfers.removeValue(forKey: key) else { return }
        transfer.download.delegate = nil
        update(transfer.id) { $0.status = .failed
            $0.error = message
        }
        stopProgressUpdatesIfIdle()
        Task { [weak self, disk] in
            if let self {
                await discardIncompleteDownload(id: transfer.id)
            } else {
                _ = try? await disk.discardState(id: transfer.id)
            }
        }
        notify()
    }

    private func startProgressUpdates() {
        guard progressTask == nil else { return }
        progressTask = Task { [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.browserSleep(for: .milliseconds(250))
                } catch {
                    return
                }
                guard let self else { return }
                var changed = false
                for transfer in transfers.values {
                    let progress = transfer.download.progress
                    let received = max(0, progress.completedUnitCount)
                    let total = progress.totalUnitCount >= 0 ? progress.totalUnitCount : nil
                    update(transfer.id) { entry in
                        if entry.receivedBytes != received || entry.totalBytes != total {
                            entry.receivedBytes = received
                            entry.totalBytes = total
                            changed = true
                        }
                    }
                }
                if changed {
                    notify()
                }
                // Nobody was asked about these bytes, so a response without a length stops at the limit too.
                for transfer in Array(transfers.values) where transfer.isPass
                    && transfer.download.progress.completedUnitCount > BrowserMobileWallet.maximumBytes
                {
                    cancel(id: transfer.id)
                }
            }
        }
    }

    private func stopProgressUpdatesIfIdle() {
        guard transfers.isEmpty else { return }
        progressTask?.cancel()
        progressTask = nil
    }

    private func update(_ id: UUID, _ transform: (inout BrowserMobileDownload) -> Void) {
        guard let index = entries.firstIndex(where: { $0.id == id }) else { return }
        transform(&entries[index])
    }

    private func acceptCleanup(_ state: BrowserMobileDownloadDiskState, id: UUID) {
        pendingDiscards.remove(id)
        publish(state)
        refreshError()
        notify()
    }

    private func reportCleanupFailure(id: UUID? = nil) {
        if let id {
            pendingDiscards.insert(id)
        }
        refreshError()
        if error == nil {
            error = String(mobile: "downloads.error.cleanup")
        }
        notify()
    }

    private func releaseExport(token: UUID) {
        guard exportTokens.removeValue(forKey: token) != nil else { return }
        notify()
    }

    private func publish(_ state: BrowserMobileDownloadDiskState) {
        if state.revision >= (latestDiskState?.revision ?? 0) {
            latestDiskState = state
        }
        guard let state = latestDiskState else { return }
        // Even an older completion can release a transient saving guard. Always
        // reconcile against the newest disk state, never that older payload.
        let incomingIDs = Set(state.entries.map(\.id))
        let protectedIDs = Set(transfers.values.map(\.id)).union(pendingCompletions.keys)
        entries
            .removeAll { persistedIDs.contains($0.id) && !incomingIDs.contains($0.id) && !protectedIDs.contains($0.id) }
        for entry in state.entries {
            if let index = entries.firstIndex(where: { $0.id == entry.id }) {
                if !protectedIDs.contains(entry.id) {
                    entries[index] = entry
                }
            } else {
                entries.append(entry)
            }
        }
        persistedIDs = incomingIDs
        failedRemovals.formIntersection(incomingIDs)
        diskCleanupIDs = state.pendingCleanupIDs
    }

    private func refreshError() {
        error =
            if loadFailed {
                String(mobile: "downloads.error.load")
            } else if failedClearScope != nil {
                String(mobile: "downloads.error.clear")
            } else if !failedRemovals.isEmpty {
                String(mobile: "downloads.error.remove")
            } else if !completionFailures.isEmpty {
                String(mobile: "downloads.error.save")
            } else if !pendingDiscards.isEmpty || !diskCleanupIDs.isEmpty {
                String(mobile: "downloads.error.cleanup")
            } else {
                nil
            }
    }

    private func notify() {
        for id in Array(observers.keys) {
            observers[id]?()
        }
    }
}
