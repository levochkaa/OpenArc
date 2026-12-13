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
    /// The page's profile when it was created. Nil means the window's own profile.
    var profileCachePath: String?

    static func engineProfileDownload(_ note: Notification) -> Self? {
        let prefix: String
        switch note.name.rawValue {
        case "OpenArcChromeProfileDownload": prefix = "chrome-"
        case "OpenArcLadybirdProfileDownload": prefix = "ladybird-"
        default: return nil
        }
        guard let path = note.object as? String, !path.isEmpty,
              let info = note.userInfo, info["profilePath"] as? String == path,
              let id = info["id"] as? String, id.hasPrefix(prefix)
        else { return nil }
        return fromEngine(info, profile: path)
    }

    static func fromEngine(_ info: [AnyHashable: Any], profile path: String?) -> Self? {
        guard let id = info["id"] as? String,
              let name = info["fileName"] as? String, let url = info["url"] as? String,
              let file = info["fullPath"] as? String,
              let received = info["receivedBytes"] as? Int64, let total = info["totalBytes"] as? Int64,
              let speed = info["currentSpeed"] as? Int64,
              let raw = info["state"] as? String, let state = BrowserDownloadState(rawValue: raw)
        else { return nil }
        return Self(
            id: id, fileName: name, urlString: url, fullPath: file.isEmpty ? nil : file,
            receivedBytes: received, totalBytes: total, currentSpeedBytesPerSecond: speed,
            state: state, profileCachePath: path,
        )
    }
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

/// All windows of a profile share its transfers. Only finished downloads go to disk.
@MainActor final class BrowserDownloadHistory {
    @Published private(set) var downloads: [BrowserDownloadItem] {
        didSet {
            if registersWithDock { BrowserDockDownloads.shared.setNeedsUpdate() }
        }
    }

    private let fileURL: URL?
    private let registersWithDock: Bool

    var items: [BrowserDownloadItem] { downloads.filter(\.state.isFinished) }

    init(fileURL: URL?, registersWithDock: Bool = false) {
        self.fileURL = fileURL
        self.registersWithDock = registersWithDock
        let data = fileURL.flatMap { try? Data(contentsOf: $0) } ?? Data()
        self.downloads = coreDownloadHistoryRead(data: data).map(BrowserDownloadItem.init)
        if registersWithDock { BrowserDockDownloads.shared.register(self) }
    }

    func apply(_ update: BrowserDownloadUpdate, at date: Date) {
        let index = downloads.firstIndex { $0.id == update.id }
        let item = BrowserDownloadItem(coreDownloadApplied(
            existing: index.map { downloads[$0].core },
            update: CoreDownloadUpdate(
                id: update.id, fileName: update.fileName, urlString: update.urlString, fullPath: update.fullPath,
                receivedBytes: update.receivedBytes, totalBytes: update.totalBytes,
                currentSpeedBytesPerSecond: update.currentSpeedBytesPerSecond, state: update.state.core,
            ),
            now: date.timeIntervalSinceReferenceDate,
            defaultFileName: BrowserStrings.downloadsDefaultFileName,
        ))
        if item.state.isFinished {
            record(item)
        } else if let index {
            downloads[index] = item
        } else {
            downloads.insert(item, at: 0)
        }
    }

    func record(_ item: BrowserDownloadItem) {
        guard let recorded = coreDownloadHistoryRecord(items: items.map(\.core), item: item.core) else { return }
        let running = downloads.filter { !$0.state.isFinished && $0.id != item.id }
        downloads = coreDownloadsMergeHistory(items: running.map(\.core), history: recorded)
            .map(BrowserDownloadItem.init)
        save()
    }

    func removeAll() {
        guard downloads.contains(where: \.state.isFinished) else { return }
        downloads.removeAll { $0.state.isFinished }
        save()
    }

    func remove(id: String) {
        guard let index = downloads.firstIndex(where: { $0.id == id && $0.state.isFinished }) else { return }
        downloads.remove(at: index)
        save()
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

    /// The views keep a stable model while the window changes profiles.
    @Published private(set) var items = [BrowserDownloadItem]()

    var onCancel: ((String) -> Void)?

    private let dateProvider: () -> Date
    private let workspace: NSWorkspace
    private let windowHistory: BrowserDownloadHistory
    private let historyForProfile: (String) -> BrowserDownloadHistory?
    private var history: BrowserDownloadHistory?
    private var historyObserver: AnyCancellable?

    var hasActiveDownloads: Bool {
        items.contains { !$0.state.isFinished }
    }

    var finishedDownloadCount: Int {
        items.filter(\.state.isFinished).count
    }

    /// A download can outlive its original delegate. The callback cannot keep a private session alive.
    var privateDownloadHandler: ([String: Any]) -> Void {
        { [weak windowHistory] info in
            guard info["profilePath"] == nil,
                  let update = BrowserDownloadUpdate.fromEngine(info, profile: nil)
            else { return }
            windowHistory?.apply(update, at: Date())
        }
    }

    init(
        dateProvider: @escaping () -> Date = Date.init,
        workspace: NSWorkspace = .shared,
        history: BrowserDownloadHistory? = nil,
        historyForProfile: @escaping (String) -> BrowserDownloadHistory? = { _ in nil },
    ) {
        self.dateProvider = dateProvider
        self.workspace = workspace
        self.windowHistory = history ?? BrowserDownloadHistory(fileURL: nil)
        self.history = windowHistory
        self.historyForProfile = historyForProfile
        observeHistory()
    }

    func sharingHistory() -> BrowserDownloadsModel {
        BrowserDownloadsModel(history: windowHistory, historyForProfile: historyForProfile)
    }

    @discardableResult func selectProfile(_ path: String?) -> Bool {
        let next = source(path)
        guard next !== history else { return false }
        history = next
        observeHistory()
        return true
    }

    /// Hidden transfers still progress, but only the visible profile launches a badge.
    @discardableResult func apply(_ update: BrowserDownloadUpdate) -> Bool {
        guard let source = source(update.profileCachePath) else { return false }
        source.apply(update, at: dateProvider())
        return source === history
    }

    /// Moves a finished download's file, as Tidy Downloads' rename and its
    /// undo do, and follows it in the list and the kept history.
    @discardableResult func moveFile(id: String, from oldURL: URL, to newURL: URL) -> Bool {
        guard let history, var item = items.first(where: { $0.id == id }),
              item.state == .completed, item.fileURL == oldURL else { return false }
        do {
            try FileManager.default.moveItem(at: oldURL, to: newURL)
        } catch {
            return false
        }
        item.fullPath = newURL.path
        item.fileName = newURL.lastPathComponent
        history.record(item)
        return true
    }

    func clearFinishedDownloads() {
        history?.removeAll()
    }

    /// Drops a finished download from the list and the kept history; the file stays.
    func remove(_ item: BrowserDownloadItem) {
        guard item.state.isFinished else { return }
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

    private func observeHistory() {
        historyObserver = history?.$downloads.sink { [weak self] in self?.items = $0 }
        if history == nil { items = [] }
    }

    private func source(_ path: String?) -> BrowserDownloadHistory? {
        guard let path else { return windowHistory }
        return historyForProfile(path)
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
