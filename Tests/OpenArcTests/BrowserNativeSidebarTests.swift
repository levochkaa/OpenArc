// BrowserNativeSidebarTests.swift

import AppKit
import Combine
import Testing

// MARK: - BrowserNativeSidebarTests

@Suite(.serialized)
@MainActor struct BrowserNativeSidebarTests {
    // MARK: Internal

    /// Typing in the command bar redraws only the bar; the window follows the bar opening
    /// and closing.
    @Test func aKeyedRefreshRunsOnlyWhenItsKeyChanges() {
        // The key closure is Sendable, so the flag it reads lives in a box.
        final class Flag: @unchecked Sendable { var value = false }
        let isPresented = Flag()
        var refreshes = 0
        let refresh = BrowserCoalescedRefresh(key: { isPresented.value }) { refreshes += 1 }
        let changes = PassthroughSubject<Void, Never>()
        refresh.observe([changes.eraseToAnyPublisher()])
        changes.send()
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        #expect(refreshes == 1, "The first change sets the key")
        changes.send()
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        #expect(refreshes == 1, "Same key, nothing to redraw")
        isPresented.value = true
        changes.send()
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        #expect(refreshes == 2)
    }

    // MARK: Private
}

// MARK: - BrowserSwipeAxisLockTests

struct BrowserSwipeAxisLockTests {}
