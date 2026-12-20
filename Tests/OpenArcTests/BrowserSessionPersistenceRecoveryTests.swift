// BrowserSessionPersistenceRecoveryTests.swift

import Foundation
import Testing

// MARK: - BrowserSessionPersistenceRecoveryTests

@Suite(.serialized)
@MainActor struct BrowserSessionPersistenceRecoveryTests {
    @Test func byteLimitRetainsEarlierFIFOEntryAndNeverClearsTerminalFailure() throws {
        let first = BrowserSessionWrite(
            snapshot: recoverySnapshot(ids: ["a"]),
            origin: .local(syncMove: .init(tabIDs: ["a"])),
        )
        let second = BrowserSessionWrite(snapshot: recoverySnapshot(ids: ["b"]), origin: .remoteProjection)
        let bytes = try JSONEncoder().encode(first.snapshot).count
        var buffer = BrowserSessionWriteBuffer(maximumCount: 8, maximumBytes: bytes)
        let appendedFirst = buffer.append(first)
        #expect(appendedFirst)
        buffer.recordFailure(SessionRecoveryTestError.unavailable)
        let appendedSecond = buffer.append(second)
        #expect(!appendedSecond)
        #expect(buffer.failure?.reason == .bufferLimitExceeded)
        #expect(buffer.writes == [first])
        #expect(buffer.encodedBytes == bytes)
        buffer.clearAfterSuccess()
        #expect(buffer.writes == [first])
        let appendedAfterTerminalFailure = buffer.append(first)
        #expect(!appendedAfterTerminalFailure)
        #expect(buffer.failure?.reason == .bufferLimitExceeded)
    }
}

// MARK: - SessionRecoveryTestError

private enum SessionRecoveryTestError: Error { case unavailable }

// MARK: - SessionRecoverySyncRecorder

@MainActor private final class SessionRecoverySyncRecorder: BrowserSyncCoordinating {
    var pushes = [BrowserTabSessionSnapshot]()
    var pulls = 0
    var blocked = [Bool]()

    func schedulePush(snapshot: BrowserTabSessionSnapshot) { pushes.append(snapshot) }
    func schedulePull() { pulls += 1 }
    func setLocalPersistenceBlocked(_ blocked: Bool) { self.blocked.append(blocked) }
    func reset() { pushes.removeAll()
        pulls = 0
        blocked.removeAll()
    }
}

private func recoverySnapshot(ids: [String], title: String = "Space") -> BrowserTabSessionSnapshot {
    .init(spaces: [.init(id: "s", title: title, systemImageName: "circle")], tabs: ids.map {
        .init(id: $0, urlString: "https://\($0).example/", userTitleOverride: $0.uppercased(), spaceID: "s")
    })
}
