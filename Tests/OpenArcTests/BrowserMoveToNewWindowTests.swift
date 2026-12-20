// BrowserMoveToNewWindowTests.swift

import AppKit
import Testing

// MARK: - BrowserMoveToNewWindowTests

@Suite(.serialized)
@MainActor struct BrowserMoveToNewWindowTests {
    @Test func theNewWindowSitsUnderTheDropInsideTheScreen() {
        let screen = CGRect(x: 0, y: 0, width: 2560, height: 1410)
        let min = CGSize(width: 960, height: 640)
        let size = CGSize(width: 1400, height: 1000)
        let frame = BrowserWindowGeometry.frame(
            droppedAt: CGPoint(x: 600, y: 1200),
            size: size,
            minSize: min,
            visible: screen,
        )
        #expect(frame.minX == 560 && frame.maxY == 1220 && frame.size == size)
        let corner = BrowserWindowGeometry.frame(
            droppedAt: CGPoint(x: 2550, y: 10),
            size: size,
            minSize: min,
            visible: screen,
        )
        #expect(screen.contains(corner), "A drop near the edge keeps the window on screen")
        let small = BrowserWindowGeometry.frame(
            droppedAt: CGPoint(x: 600, y: 900),
            size: CGSize(width: 300, height: 200),
            minSize: min,
            visible: screen,
        )
        #expect(small.size == min)
    }
}

@Test func eachProfileAndTestRuntimeKeepsItsOwnWindowFrame() {
    let plain = BrowserWindowGeometry.frameAutosaveName(profileID: "Default", runtimeSuffix: nil)
    let test = BrowserWindowGeometry.frameAutosaveName(profileID: "Default", runtimeSuffix: "dt-test")
    let work = BrowserWindowGeometry.frameAutosaveName(profileID: "Work", runtimeSuffix: nil)
    #expect(plain == "OpenArc Window Default")
    #expect(Set([plain, test, work]).count == 3, "A test run never moves the real window")
}
