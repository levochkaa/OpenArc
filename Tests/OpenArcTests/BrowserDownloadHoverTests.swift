// BrowserDownloadHoverTests.swift

import AppKit
import Testing

@Suite(.serialized)
@MainActor struct BrowserDownloadHoverTests {
    // MARK: Internal

    @Test func theLibraryButtonsTooltipSitsBesideIt() {
        let origin = BrowserTooltipPlacementResolver.topLeft(
            sourceFrame: CGRect(x: 10, y: 500, width: 30, height: 30),
            tooltipSize: CGSize(width: 120, height: 26),
            containerSize: CGSize(width: 800, height: 600),
            placement: .trailingCapsule,
            verticalGap: 8,
        )
        #expect(origin == CGPoint(x: 48, y: 502), "Right of the button, on its center line, clear of the tray above")
    }

    private func write(_ name: String, in folder: URL) throws -> URL {
        let url = folder.appendingPathComponent(name)
        try Data("x".utf8).write(to: url)
        return url
    }
}
