// BrowserLibrarySectionIconTests.swift

import AppKit
import Testing

@MainActor struct BrowserLibrarySectionIconTests {
    private let colors = BrowserLibrarySectionIcon.Colors(
        outline: CGColor(gray: 1, alpha: 1),
        fill: CGColor(gray: 0, alpha: 1),
    )

    @Test func eachDrawnSectionMovesAndComesToRest() throws {
        for section in BrowserLibrarySection.allCases where section != .mobile {
            let duration = BrowserLibrarySectionIcon.duration(for: section)
            #expect(duration > 0.3 && duration < 0.45, "\(section)")
            let motion = BrowserLibrarySectionIcon.motion(for: section, selected: true, colors: colors, scale: 2)
            #expect(motion.count > 30, "\(section)")
            let rest = try #require(BrowserLibrarySectionIcon.image(
                for: section,
                selected: true,
                colors: colors,
                scale: 2,
            ))
            let last = try #require(motion.last)
            #expect(pixels(last) == pixels(rest), "\(section) ends at rest")
            // Somewhere along the way the icon looks different from its rest.
            #expect(motion.contains { pixels($0) != pixels(rest) }, "\(section) moves")
        }
    }

    @Test func aChosenSectionFillsItsIcon() throws {
        let plain = try #require(BrowserLibrarySectionIcon.image(
            for: .downloads,
            selected: false,
            colors: colors,
            scale: 2,
        ))
        let chosen = try #require(BrowserLibrarySectionIcon.image(
            for: .downloads,
            selected: true,
            colors: colors,
            scale: 2,
        ))
        // The ring's middle is clear until the section is chosen.
        let middle = { (image: CGImage) -> UInt8 in
            let rep = NSBitmapImageRep(cgImage: image)
            return UInt8((rep.colorAt(x: rep.pixelsWide / 2 - 8, y: rep.pixelsHigh / 2 - 8)?.alphaComponent ?? 0) * 255)
        }
        #expect(middle(plain) < 10)
        #expect(middle(chosen) > 240)
    }

    @Test func mobileKeepsItsSymbol() {
        #expect(BrowserLibrarySectionIcon.duration(for: .mobile) == 0)
        #expect(BrowserLibrarySectionIcon.image(for: .mobile, selected: false, colors: colors, scale: 2) != nil)
    }

    private func pixels(_ image: CGImage) -> [UInt8] {
        let rep = NSBitmapImageRep(cgImage: image)
        return Array(UnsafeBufferPointer(start: rep.bitmapData, count: rep.bytesPerRow * rep.pixelsHigh))
    }
}
