// BrowserSessionSnapshots.swift

import Foundation

/// Dated copies of a profile's sidebar and tabs, restored from Help > Restore Data.
/// One is taken at launch, at most once a day. A restore happens at the next launch, before the
/// database opens, and first keeps a copy of what it replaces; the core does the work.
struct BrowserSessionSnapshots {
    static let keptSnapshots = 10
    static let minimumInterval: TimeInterval = 24 * 60 * 60

    let databaseURL: URL

    var directoryURL: URL {
        URL(fileURLWithPath: core.directoryPath(), isDirectory: true)
    }

    private var core: CoreSessionSnapshots { CoreSessionSnapshots(database: databaseURL.path) }

    /// Newest first.
    func snapshots() -> [URL] {
        core.snapshots().map { URL(fileURLWithPath: $0) }
    }

    func date(of snapshot: URL) -> Date? {
        coreSessionSnapshotDate(fileName: snapshot.lastPathComponent).map(Date.init(timeIntervalSince1970:))
    }

    /// What launch does first. Never in the way of opening the app: a failure just leaves things as they are.
    func prepareForLaunch(now: Date = Date()) {
        do {
            try core.prepareForLaunch(now: now.timeIntervalSince1970)
        } catch {
            NSLog("OpenArc restore points: \(error)")
        }
    }

    /// The next launch puts this snapshot in place.
    func scheduleRestore(of snapshot: URL) throws {
        try core.scheduleRestore(snapshot: snapshot.path)
    }

    func takeSnapshot(now: Date = Date()) throws {
        try core.takeSnapshot(now: now.timeIntervalSince1970)
    }
}
