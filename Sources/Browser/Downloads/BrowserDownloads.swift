// BrowserDownloads.swift

import AppKit
import Combine
import Foundation

// MARK: - BrowserDownloadState

enum BrowserDownloadState: String, Equatable {
    case inProgress
    case completed
    case canceled
    case interrupted

    // MARK: Internal

    var isFinished: Bool {
        switch self {
        case .canceled,
             .completed,
             .interrupted:
            true
        case .inProgress:
            false
        }
    }
}

// MARK: - BrowserDownloadLaunch

struct BrowserDownloadLaunch: Equatable {
    let id: String
    let fileName: String
}

// MARK: - BrowserDownloadUpdate

struct BrowserDownloadUpdate: Equatable {
    let id: String
    let fileName: String
    let urlString: String
    let fullPath: String?
    let receivedBytes: Int64
    let totalBytes: Int64
    let currentSpeedBytesPerSecond: Int64
    let state: BrowserDownloadState
}

// MARK: - BrowserDownloadItem

struct BrowserDownloadItem: Identifiable, Equatable {
    let id: String
    var fileName: String
    var urlString: String
    var fullPath: String?
    var receivedBytes: Int64
    var totalBytes: Int64
    var currentSpeedBytesPerSecond: Int64
    var state: BrowserDownloadState
    var startedAt: Date
    var updatedAt: Date
    var finishedAt: Date?

    var progressFraction: Double? { coreDownloadProgress(receivedBytes: receivedBytes, totalBytes: totalBytes) }

    var fileURL: URL? {
        guard let fullPath, !fullPath.isEmpty else {
            return nil
        }

        return URL(fileURLWithPath: fullPath, isDirectory: false)
    }
}

extension BrowserDownloadItem {
    init(_ core: CoreDownloadItem) {
        self.init(
            id: core.id, fileName: core.fileName, urlString: core.urlString, fullPath: core.fullPath,
            receivedBytes: core.receivedBytes, totalBytes: core.totalBytes,
            currentSpeedBytesPerSecond: core.currentSpeedBytesPerSecond, state: .init(core.state),
            startedAt: Date(timeIntervalSinceReferenceDate: core.startedAt),
            updatedAt: Date(timeIntervalSinceReferenceDate: core.updatedAt),
            finishedAt: core.finishedAt.map(Date.init(timeIntervalSinceReferenceDate:)),
        )
    }

    var core: CoreDownloadItem {
        .init(
            id: id, fileName: fileName, urlString: urlString, fullPath: fullPath, receivedBytes: receivedBytes,
            totalBytes: totalBytes, currentSpeedBytesPerSecond: currentSpeedBytesPerSecond, state: state.core,
            startedAt: startedAt.timeIntervalSinceReferenceDate, updatedAt: updatedAt.timeIntervalSinceReferenceDate,
            finishedAt: finishedAt?.timeIntervalSinceReferenceDate,
        )
    }
}

extension BrowserDownloadState {
    init(_ core: CoreDownloadState) {
        self =
            switch core {
            case .inProgress: .inProgress
            case .completed: .completed
            case .canceled: .canceled
            case .interrupted: .interrupted
            }
    }

    var core: CoreDownloadState {
        switch self {
        case .inProgress: .inProgress
        case .completed: .completed
        case .canceled: .canceled
        case .interrupted: .interrupted
        }
    }
}

// MARK: - BrowserDownloadHistory

/// A profile's finished downloads, kept in a file so that the Library and the
/// sidebar's tray list them after a relaunch. Every window of the profile
/// records into it and hears what the others record. The rules and the file's
/// format live in the Rust core (`downloads`, docs/rust-core.md).
@MainActor final class BrowserDownloadHistory {
    static let didChangeNotification = Notification.Name("BrowserDownloadHistoryDidChange")

    private(set) var items: [BrowserDownloadItem]

    private let fileURL: URL?

    init(fileURL: URL?) {
        self.fileURL = fileURL
        let data = fileURL.flatMap { try? Data(contentsOf: $0) } ?? Data()
        self.items = coreDownloadHistoryRead(data: data).map(BrowserDownloadItem.init)
    }

    func record(_ item: BrowserDownloadItem) {
        // The core skips running downloads too; this spares their progress updates the bridge.
        guard item.state.isFinished,
              let recorded = coreDownloadHistoryRecord(items: items.map(\.core), item: item.core) else { return }
        items = recorded.map(BrowserDownloadItem.init)
        changed()
    }

    func removeAll() {
        guard !items.isEmpty else { return }
        items = []
        changed()
    }

    func remove(id: String) {
        guard items.contains(where: { $0.id == id }) else { return }
        items.removeAll { $0.id == id }
        changed()
    }

    private func changed() {
        save()
        NotificationCenter.default.post(name: Self.didChangeNotification, object: self)
    }

    private func save() {
        guard let fileURL, let data = coreDownloadHistoryWrite(items: items.map(\.core)) else { return }
        try? FileManager.default.createDirectory(
            at: fileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true,
        )
        try? data.write(to: fileURL, options: .atomic)
    }
}

// MARK: - BrowserDownloadsModel

@MainActor final class BrowserDownloadsModel: ObservableObject {
    // MARK: Private

    private static let byteCountFormatter: ByteCountFormatter = {
        let formatter = ByteCountFormatter()
        formatter.allowedUnits = [.useKB, .useMB, .useGB]
        formatter.countStyle = .file
        formatter.includesUnit = true
        formatter.isAdaptive = true
        return formatter
    }()

    // MARK: Internal

    @Published private(set) var items = [BrowserDownloadItem]() {
        didSet {
            if registersWithDock {
                BrowserDockDownloads.shared.setNeedsUpdate()
            }
        }
    }

    /// Stops a running download in the engine; set by the window's model.
    var onCancel: ((String) -> Void)?

    /// Whether this list feeds the Dock icon's badge and progress bar.
    private let registersWithDock: Bool

    private let dateProvider: () -> Date
    private let workspace: NSWorkspace
    private let history: BrowserDownloadHistory?
    private var historyObserver: NSObjectProtocol?

    var hasActiveDownloads: Bool {
        items.contains { !$0.state.isFinished }
    }

    var finishedDownloadCount: Int {
        items.filter(\.state.isFinished).count
    }

    init(
        dateProvider: @escaping () -> Date = Date.init,
        workspace: NSWorkspace = .shared,
        history: BrowserDownloadHistory? = nil,
        registersWithDock: Bool = false,
    ) {
        self.dateProvider = dateProvider
        self.workspace = workspace
        self.history = history
        self.registersWithDock = registersWithDock
        if registersWithDock {
            BrowserDockDownloads.shared.register(self)
        }
        guard let history else { return }
        self.items = history.items
        self.historyObserver = NotificationCenter.default.addObserver(
            forName: BrowserDownloadHistory.didChangeNotification,
            object: history,
            queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.mergeHistory() }
        }
    }

    isolated deinit {
        if let historyObserver {
            NotificationCenter.default.removeObserver(historyObserver)
        }
    }

    func apply(_ update: BrowserDownloadUpdate) {
        let index = items.firstIndex { $0.id == update.id }
        let item = BrowserDownloadItem(coreDownloadApplied(
            existing: index.map { items[$0].core },
            update: CoreDownloadUpdate(
                id: update.id, fileName: update.fileName, urlString: update.urlString, fullPath: update.fullPath,
                receivedBytes: update.receivedBytes, totalBytes: update.totalBytes,
                currentSpeedBytesPerSecond: update.currentSpeedBytesPerSecond, state: update.state.core,
            ),
            now: dateProvider().timeIntervalSinceReferenceDate,
            defaultFileName: BrowserStrings.downloadsDefaultFileName,
        ))
        if let index {
            items[index] = item
        } else {
            items.insert(item, at: 0)
        }
        history?.record(item)
    }

    /// Moves a finished download's file, as Tidy Downloads' rename and its
    /// undo do, and follows it in the list and the kept history.
    @discardableResult func moveFile(id: String, from oldURL: URL, to newURL: URL) -> Bool {
        guard let index = items.firstIndex(where: { $0.id == id }), items[index].state == .completed else {
            return false
        }
        do {
            try FileManager.default.moveItem(at: oldURL, to: newURL)
        } catch {
            return false
        }
        items[index].fullPath = newURL.path
        items[index].fileName = newURL.lastPathComponent
        history?.record(items[index])
        return true
    }

    func clearFinishedDownloads() {
        items.removeAll { $0.state.isFinished }
        history?.removeAll()
    }

    /// Drops a finished download from the list and the kept history; the file stays.
    func remove(_ item: BrowserDownloadItem) {
        guard item.state.isFinished else { return }
        items.removeAll { $0.id == item.id }
        history?.remove(id: item.id)
    }

    func cancel(_ item: BrowserDownloadItem) {
        guard item.state == .inProgress else { return }
        onCancel?(item.id)
    }

    func open(_ item: BrowserDownloadItem) {
        guard let fileURL = item.fileURL else {
            return
        }

        BrowserDownloadOpening.openWithSystem(fileURL, workspace: workspace)
    }

    func reveal(_ item: BrowserDownloadItem) {
        guard let fileURL = item.fileURL else {
            return
        }

        workspace.activateFileViewerSelecting([fileURL])
    }

    func statusTitle(for item: BrowserDownloadItem) -> String {
        switch item.state {
        case .inProgress:
            BrowserStrings.downloadsStatusInProgress
        case .completed:
            BrowserStrings.downloadsStatusCompleted
        case .canceled:
            BrowserStrings.downloadsStatusCanceled
        case .interrupted:
            BrowserStrings.downloadsStatusInterrupted
        }
    }

    func detailText(for item: BrowserDownloadItem) -> String {
        switch item.state {
        case .completed:
            BrowserStrings.downloadsCompletedDetail
        case .canceled:
            BrowserStrings.downloadsCanceledDetail
        case .interrupted:
            BrowserStrings.downloadsInterruptedDetail
        case .inProgress:
            progressDetailText(for: item)
        }
    }

    /// What other windows of the profile finished, and a clear made in one of them.
    private func mergeHistory() {
        guard let history else { return }
        let merged = coreDownloadsMergeHistory(items: items.map(\.core), history: history.items.map(\.core))
            .map(BrowserDownloadItem.init)
        if merged != items {
            items = merged
        }
    }

    private func progressDetailText(for item: BrowserDownloadItem) -> String {
        let received = byteString(item.receivedBytes)
        let speed = item.currentSpeedBytesPerSecond > 0
            ? byteString(item.currentSpeedBytesPerSecond)
            : nil

        if item.totalBytes > 0 {
            let total = byteString(item.totalBytes)
            if let speed {
                return BrowserStrings.downloadsProgressKnownTotalWithSpeed(
                    received: received,
                    total: total,
                    speed: speed,
                )
            }

            return BrowserStrings.downloadsProgressKnownTotal(received: received, total: total)
        }

        if let speed {
            return BrowserStrings.downloadsProgressUnknownTotalWithSpeed(received: received, speed: speed)
        }

        return BrowserStrings.downloadsProgressUnknownTotal(received)
    }

    private func byteString(_ byteCount: Int64) -> String {
        Self.byteCountFormatter.string(fromByteCount: max(byteCount, 0))
    }
}
