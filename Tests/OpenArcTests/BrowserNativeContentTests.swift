// BrowserNativeContentTests.swift

import AppKit
import Testing

@Suite(.serialized)
@MainActor struct BrowserNativeContentTests {
    @Test func floatingSidebarStaysWhileThePointerIsInTheSafeZonePastItsEdge() {
        let sidebar = CGRect(x: 5, y: 5, width: 300, height: 790)
        let zone = BrowserChromeLayout.sidebarHoverOverlaySafeZone
        func left(_ x: CGFloat, leading: Bool = true) -> Bool {
            BrowserChromeLayout.pointerLeftHoverSidebar(x: x, sidebar: sidebar, onLeadingEdge: leading)
        }
        #expect(!left(sidebar.maxX + 1), "Overshooting the edge to grab it keeps the sidebar")
        #expect(!left(sidebar.maxX + zone))
        #expect(left(sidebar.maxX + zone + 1), "Past the safe zone the sidebar hides")
        #expect(!left(0), "The strip at the window edge counts as the sidebar")
        #expect(!left(sidebar.minX - zone, leading: false))
        #expect(left(sidebar.minX - zone - 1, leading: false))
    }

    @Test func privateWindowsAndChildPanelsDoNotReadOrLoadRegularIcons() async throws {
        final class HostWindow: NSWindow, BrowserFaviconWindow {
            var allowsSharedFavicons = false
        }

        let window = HostWindow(contentRect: .zero, styleMask: .borderless, backing: .buffered, defer: true)
        let panel = BrowserFaviconPanel(contentRect: .zero, styleMask: .borderless, backing: .buffered, defer: true)
        panel.allowsSharedFavicons = window.allowsSharedFavicons
        let cache = BrowserFaviconCache(dataLoader: { _ in
            Issue.record("The private page reached the icon loader")
            return nil
        })
        var lookedUp = [String]()
        cache.pageIconProvider = { page in
            lookedUp.append(page)
            return nil
        }
        let view = BrowserFaviconNSView(cache: cache)
        let page = "https://fixture.example.com/private?query=example"
        let url = try #require(BrowserFaviconCache.pageIconURL(forPageURLString: page))
        let original = NSImage(size: NSSize(width: 16, height: 16))
        let icon = try #require(URL(string: "https://fixture.example.com/icon"))
        cache.store(original, for: icon)
        view.update(url: url, pageURLString: page)
        for host in [window as NSWindow, panel] {
            let content = try #require(host.contentView)
            content.addSubview(view)
            view.update(url: url, pageURLString: page)
            try await Task.sleep(for: .milliseconds(10))
            view.update(url: icon, pageURLString: page)
            #expect(view.image !== original)
            view.removeFromSuperview()
        }
        #expect(lookedUp.isEmpty)
        #expect(cache.image(for: url) == nil)
        window.allowsSharedFavicons = true
        window.contentView?.addSubview(view)
        #expect(view.image === original)
    }

    @Test func faviconReuseIgnoresCacheUpdatesForPreviousURL() async throws {
        let cache = BrowserFaviconCache(dataLoader: { _ in nil })
        let firstURL = try #require(URL(string: "https://first.example/icon.png"))
        let secondURL = try #require(URL(string: "https://second.example/icon.png"))
        let first = NSImage(size: NSSize(width: 16, height: 16))
        let second = NSImage(size: NSSize(width: 16, height: 16))
        let view = BrowserFaviconNSView(cache: cache)
        let host = NSWindow(contentRect: .zero, styleMask: .borderless, backing: .buffered, defer: true)
        host.contentView?.addSubview(view)
        defer { withExtendedLifetime(host) {} }
        cache.store(first, for: firstURL)
        view.update(url: firstURL, pageURLString: "https://first.example")
        #expect(view.image === first)
        view.update(url: secondURL, pageURLString: "https://second.example")
        #expect(view.image !== first)
        cache.store(second, for: secondURL)
        cache.store(NSImage(), for: firstURL)
        for _ in 0..<100 {
            if view.image === second {
                break
            }
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(view.image === second)
    }
}
