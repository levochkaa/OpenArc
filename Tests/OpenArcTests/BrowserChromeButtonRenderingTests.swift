// BrowserChromeButtonRenderingTests.swift

import AppKit
import Testing

@MainActor struct BrowserChromeButtonRenderingTests {
    private final class ScaleWindow: NSWindow {
        override var backingScaleFactor: CGFloat { scale }

        var scale: CGFloat = 2
    }

    /// A display change keeps the same button and symbol. At 1× the cell must
    /// draw the parts above and below the symbol's typographic alignment rect.
    @Test func toolbarSymbolsKeepTheirHeightAcrossDisplays() throws {
        let window = ScaleWindow(
            contentRect: NSRect(x: 0, y: 0, width: 40, height: 40),
            styleMask: .borderless,
            backing: .buffered,
            defer: false,
        )
        let symbols = [
            "link", "photo.artframe", "camera", "apple.terminal", "globe", "scope",
            "puzzlepiece.extension", "rectangle.split.2x1",
        ]
        for symbol in symbols {
            let button = BrowserNativeChromeButton(symbol: symbol, title: symbol) {}
            button.frame.size = button.intrinsicContentSize
            window.contentView?.addSubview(button)
            defer { button.removeFromSuperview() }
            window.scale = 2
            let retina = try inkHeight(button, scale: 2)
            window.scale = 1
            let standard = try inkHeight(button, scale: 1)
            // Antialiasing can add one row at either edge on the coarser grid.
            #expect(retina >= 24, "\(symbol) at 2×")
            #expect(standard >= 12, "\(symbol) at 1×")
            #expect(abs(standard * 2 - retina) <= 4, "\(symbol) at 1× and 2×")
        }
    }

    private func inkHeight(_ button: NSButton, scale: Int) throws -> Int {
        let side = Int(button.bounds.width) * scale
        let bitmap = try #require(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
            bytesPerRow: 0, bitsPerPixel: 0,
        ))
        bitmap.size = button.bounds.size
        let context = try #require(NSGraphicsContext(bitmapImageRep: bitmap)?.cgContext)
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        context.translateBy(x: 0, y: button.bounds.height)
        context.scaleBy(x: 1, y: -1)
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
        button.draw(button.bounds)
        let rows = (0..<side).filter { y in
            (0..<side).contains { x in (bitmap.colorAt(x: x, y: y)?.alphaComponent ?? 0) > 0.1 }
        }
        return rows.count
    }
}
