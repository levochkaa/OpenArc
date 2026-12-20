// BrowserEaselsTests.swift

import AppKit
import Foundation
import Testing
import WebKit

// MARK: - BrowserEaselModelTests

@MainActor struct BrowserEaselModelTests {
    @Test func theEngineServesEaselPagesItselfRatherThanChromium() {
        #expect(BrowserInternalURLNormalizer.canonicalURLString(for: "openarc://easel/abc") == nil)
        #expect(BrowserInternalURLNormalizer.chromiumURLString(forCanonicalURLString: "openarc://easel/abc") == nil)
        #expect(BrowserInternalURLNormalizer.host(for: "openarc://easel/abc") == nil)
        #expect(BrowserInternalURLNormalizer.chromiumURLString(forCanonicalURLString: "openarc://history") != nil)
    }
}

// MARK: - BrowserEaselStoreTests

@MainActor struct BrowserEaselStoreTests {
    static func png(color: NSColor = .systemRed, size: CGSize = CGSize(width: 40, height: 20)) -> Data? {
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(size.width),
            pixelsHigh: Int(size.height),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0,
        )
        guard let rep, let context = NSGraphicsContext(bitmapImageRep: rep) else { return nil }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        color.setFill()
        CGRect(origin: .zero, size: size).fill()
        NSGraphicsContext.restoreGraphicsState()
        return rep.representation(using: .png, properties: [:])
    }
}

// MARK: - BrowserEaselEditorTests

@MainActor struct BrowserEaselEditorTests {}

// MARK: - BrowserEaselChromeModelTests

@MainActor struct BrowserEaselChromeModelTests {}

// MARK: - BrowserEaselRenderTests

/// Offscreen pictures of the canvas. With OPENARC_EASEL_SNAPSHOTS set (through
/// TEST_RUNNER_OPENARC_EASEL_SNAPSHOTS) the PNGs are written to that folder.
@MainActor struct BrowserEaselRenderTests {}

// MARK: - BrowserEaselDescriptionTests

@MainActor struct BrowserEaselDescriptionTests {}
