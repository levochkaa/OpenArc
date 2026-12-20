// BrowserSessionTestDoubles.swift

import AppKit
import CoreGraphics
import Foundation

// MARK: - InMemorySessionSnapshotStore

final class InMemorySessionSnapshotStore: BrowserTabSessionSnapshotStoring {
    // MARK: Internal

    var loadedSnapshot: BrowserTabSessionSnapshot?
    private(set) var savedSnapshots = [BrowserTabSessionSnapshot]()
    private(set) var savedSyncMoves = [BrowserSyncMoveIntent]()
    var sessionWriteError: Error?
    private(set) var attemptedSessionWriteBatches = [[BrowserSessionWrite]]()
    private(set) var savedSessionWriteBatches = [[BrowserSessionWrite]]()

    init(loadedSnapshot: BrowserTabSessionSnapshot? = nil) {
        self.loadedSnapshot = loadedSnapshot
    }

    func writeSessionBatch(_ writes: [BrowserSessionWrite]) throws {
        attemptedSessionWriteBatches.append(writes)
        if let sessionWriteError {
            throw sessionWriteError
        }
        savedSessionWriteBatches.append(writes)
        for write in writes {
            switch write.origin {
            case .local(let syncMove):
                if let syncMove {
                    saveSnapshot(write.snapshot, syncMove: syncMove)
                } else {
                    saveSnapshot(write.snapshot)
                }
            case .remoteProjection: savedSnapshots.append(write.snapshot)
            }
        }
    }

    func loadSnapshot() -> BrowserTabSessionSnapshot? {
        loadedSnapshot
    }

    func saveSnapshot(_ snapshot: BrowserTabSessionSnapshot) {
        savedSnapshots.append(snapshot)
    }

    func saveSnapshot(_ snapshot: BrowserTabSessionSnapshot, syncMove: BrowserSyncMoveIntent) {
        savedSyncMoves.append(syncMove)
        saveSnapshot(snapshot)
    }
}

// MARK: - InMemorySessionPreferencesStore

final class InMemorySessionPreferencesStore: BrowserSessionPreferencesStoring {
    // MARK: Internal

    var storedSelectedTabIndex: Int?
    var storedSelectedSpaceIndex: Int?
    var storedSidebarWidth: CGFloat?
    var storedTemporaryTabLifetime: BrowserTemporaryTabLifetime

    private(set) var savedSelectedTabIndices = [Int?]()
    private(set) var savedSelectedSpaceIndices = [Int?]()
    private(set) var savedSidebarWidths = [CGFloat]()
    private(set) var savedTemporaryTabLifetimes = [BrowserTemporaryTabLifetime]()

    private var archivalOff: Bool

    init(
        storedSelectedTabIndex: Int? = nil,
        storedSelectedSpaceIndex: Int? = nil,
        storedSidebarWidth: CGFloat? = nil,
        storedTemporaryTabLifetime: BrowserTemporaryTabLifetime? = nil,
    ) {
        self.storedSelectedTabIndex = storedSelectedTabIndex
        self.storedSelectedSpaceIndex = storedSelectedSpaceIndex
        self.storedSidebarWidth = storedSidebarWidth
        self.storedTemporaryTabLifetime = storedTemporaryTabLifetime ?? .defaultValue
        self.archivalOff = storedTemporaryTabLifetime == nil
    }

    func loadLocalAutomaticArchivalOff() -> Bool { archivalOff }
    func saveLocalAutomaticArchivalOff(_ off: Bool) { archivalOff = off }

    func loadSelectedTabIndex(tabCount: Int) -> Int? {
        guard tabCount > 0, let storedSelectedTabIndex else {
            return nil
        }

        return min(max(storedSelectedTabIndex, 0), tabCount - 1)
    }

    func saveSelectedTabIndex(_ index: Int?) {
        storedSelectedTabIndex = index
        savedSelectedTabIndices.append(index)
    }

    func loadSelectedSpaceIndex(spaceCount: Int) -> Int? {
        guard spaceCount > 0, let storedSelectedSpaceIndex else {
            return nil
        }

        return min(max(storedSelectedSpaceIndex, 0), spaceCount - 1)
    }

    func saveSelectedSpaceIndex(_ index: Int?) {
        storedSelectedSpaceIndex = index
        savedSelectedSpaceIndices.append(index)
    }

    func loadSidebarWidth(minimum: CGFloat, maximum: CGFloat) -> CGFloat? {
        guard let storedSidebarWidth else {
            return nil
        }

        return min(max(storedSidebarWidth, minimum), maximum)
    }

    func saveSidebarWidth(_ width: CGFloat) {
        storedSidebarWidth = width
        savedSidebarWidths.append(width)
    }

    func loadTemporaryTabLifetime() -> BrowserTemporaryTabLifetime {
        storedTemporaryTabLifetime
    }

    func saveTemporaryTabLifetime(_ lifetime: BrowserTemporaryTabLifetime) {
        storedTemporaryTabLifetime = lifetime
        savedTemporaryTabLifetimes.append(lifetime)
    }
}

// MARK: - FakeSuggestionProvider

// MARK: - FakeBrowserExtensionManager

// MARK: - FakeBrowserExtensionSidePanelDriver

// MARK: - FakeBrowserExtensionActionPopupDriver
