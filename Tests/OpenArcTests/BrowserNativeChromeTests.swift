// BrowserNativeChromeTests.swift

import AppKit
import Testing

// MARK: - BrowserNativeChromeTests

@Suite(.serialized)
@MainActor struct BrowserNativeChromeTests {
    // MARK: Internal

    /// Hiding the sidebar and closing a Peek card answer in the frame of the key; only
    /// showing the sidebar waits a moment.
    @Test func hidingTheSidebarAndClosingPeekStartAtOnce() {
        #expect(BrowserChromeLayout.sidebarHideDelay == 0)
        #expect(BrowserChromeLayout.peekCloseDelay == 0)
        #expect(BrowserChromeLayout.sidebarShowDelay > BrowserChromeLayout.sidebarHideDelay)
    }

    /// A sidebar resize stretches the drawn theme until its shape changes by 3%.
    @Test func aThemeRedrawsOnlyForAClearlyNewShape() {
        #expect(BrowserChromeBackgroundNSView.themeNeedsRender(aspect: 0.25, renderedAspect: 0))
        #expect(!BrowserChromeBackgroundNSView.themeNeedsRender(aspect: 0.2525, renderedAspect: 0.25))
        #expect(!BrowserChromeBackgroundNSView.themeNeedsRender(aspect: 0.2433, renderedAspect: 0.25))
        #expect(BrowserChromeBackgroundNSView.themeNeedsRender(aspect: 0.26, renderedAspect: 0.25))
        #expect(BrowserChromeBackgroundNSView.themeNeedsRender(aspect: 1.6, renderedAspect: 0.25))
    }

    /// Refreshes set a surface's colors on every pass; only a new value redraws it.
    @Test func settingTheSameLookDoesNotRedrawASurface() {
        let surface = RedrawCountingSurface(frame: NSRect(x: 0, y: 0, width: 40, height: 20))
        surface.fillColor = .red
        surface.cornerRadius = 6
        let marks = surface.redrawRequests
        #expect(marks > 0, "A new look asks to redraw")
        surface.fillColor = .red
        surface.cornerRadius = 6
        surface.strokeWidth = 1
        surface.roundsTopLeadingCorner = true
        #expect(surface.redrawRequests == marks)
    }

    /// The split button's right-click menu is made as it opens, not on every refresh.
    @Test func aButtonBuildsItsMenuWhenItOpens() throws {
        var builds = 0
        let button = BrowserNativeChromeButton(symbol: "rectangle.split.2x1", title: "Split") {}
        button.menuProvider = {
            builds += 1
            let menu = NSMenu()
            menu.addItem(withTitle: "Add Split View", action: nil, keyEquivalent: "")
            return menu
        }
        #expect(builds == 0)
        let event = try #require(NSEvent.mouseEvent(
            with: .rightMouseDown,
            location: .zero,
            modifierFlags: [],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            eventNumber: 0,
            clickCount: 1,
            pressure: 1,
        ))
        #expect(button.menu(for: event)?.items.map(\.title) == ["Add Split View"])
        #expect(builds == 1)
    }

    /// A hovered row refreshes its tooltip with every sidebar redraw; the same tooltip in
    /// the same place stays as it is, and a new title lays it out again.
    @Test func refreshingAShownTooltipLeavesItAlone() async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 200, y: 200, width: 300, height: 200),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false,
        )
        let anchor = NSView(frame: NSRect(x: 20, y: 20, width: 100, height: 30))
        window.contentView?.addSubview(anchor)
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let presenter = BrowserNativeTooltipPresenter.shared
        let id = UUID()
        defer { presenter.end(id: id, detached: true) }
        presenter.begin(id: id, anchor: anchor, title: "Tab")
        try await Task.sleep(for: .milliseconds(700))
        let shown = presenter.presentationCount
        #expect(shown > 0, "Shown after the hover delay")
        presenter.begin(id: id, anchor: anchor, title: "Tab")
        presenter.begin(id: id, anchor: anchor, title: "Tab")
        #expect(presenter.presentationCount == shown)
        presenter.begin(id: id, anchor: anchor, title: "Renamed tab")
        #expect(presenter.presentationCount == shown + 1)
    }

    /// Rows ask for their icons on every refresh and get the image made the first time.
    @Test func anIconIsMadeOnceForEachSizeAndWeight() throws {
        let first = try #require(BrowserIconImage.image(named: "globe", pointSize: 16, weight: .semibold))
        #expect(BrowserIconImage.image(named: "globe", pointSize: 16, weight: .semibold) === first)
        #expect(BrowserIconImage.image(named: "globe", pointSize: 16, weight: .regular) !== first)
        #expect(BrowserIconImage.image(named: "globe", pointSize: 12, weight: .semibold) !== first)
        let emoji = try #require(BrowserIconImage.image(named: BrowserIconImage.name(emoji: "🙂"), pointSize: 16))
        #expect(BrowserIconImage.image(named: BrowserIconImage.name(emoji: "🙂"), pointSize: 16) === emoji)
        #expect(BrowserIconImage.image(named: "no.such.symbol.name", pointSize: 16) == nil)
    }

    @Test func reconfiguringTheSameSymbolKeepsItsImage() throws {
        let button = BrowserNativeChromeButton(symbol: "xmark", title: "Close") {}
        let first = try #require(button.image)
        button.configureSymbol("xmark", title: "Close")
        #expect(button.image === first)
        button.configureSymbol("xmark", title: "Archive")
        #expect(button.image !== first)
        let renamed = try #require(button.image)
        button.configureSymbol("minus", title: "Archive")
        #expect(button.image !== renamed)
    }

    @Test func sharedPaletteResolvesLightAndDarkAppearances() throws {
        let light = try #require(NSAppearance(named: .aqua))
        let dark = try #require(NSAppearance(named: .darkAqua))
        var lightColor: NSColor?
        var darkColor: NSColor?
        light.performAsCurrentDrawingAppearance { lightColor = BrowserChromeColors.primaryText.usingColorSpace(.sRGB) }
        dark.performAsCurrentDrawingAppearance { darkColor = BrowserChromeColors.primaryText.usingColorSpace(.sRGB) }
        #expect(try #require(lightColor).redComponent < 0.1)
        #expect(try #require(darkColor).redComponent > 0.9)
    }

    @Test func menuActionStartsWithReleasedButton() {
        let button = BrowserNativeChromeButton(symbol: "ellipsis", title: "Space menu", action: {})
        var highlightedInsideAction: Bool?
        button.onAction = { highlightedInsideAction = button.isHighlighted }
        button.highlight(true)
        button.performClick(nil)
        #expect(highlightedInsideAction == false)
        #expect(!button.isHighlighted)
        button.onAction = {}
    }
}

// MARK: - RedrawCountingSurface

private final class RedrawCountingSurface: BrowserNativeSurface {
    override var needsDisplay: Bool {
        get { super.needsDisplay }
        set {
            if newValue {
                redrawRequests += 1
            }
            super.needsDisplay = newValue
        }
    }

    private(set) var redrawRequests = 0

    override func setNeedsDisplay(_ invalidRect: NSRect) {
        redrawRequests += 1
        super.setNeedsDisplay(invalidRect)
    }
}
