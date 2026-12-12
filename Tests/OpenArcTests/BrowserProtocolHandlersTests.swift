// BrowserProtocolHandlersTests.swift

import AppKit
import Testing

@MainActor struct BrowserProtocolHandlersTests {
    /// A page's call, handed over by its page script, asks once; once allowed, its scheme's links open the site.
    @Test func anAllowedSiteOpensItsSchemesLinks() throws {
        let suite = BrowserTestDefaults.suiteName("ProtocolHandlers")
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let handlers = BrowserProtocolHandlers(defaults: defaults)
        let handoff = "openarc://protocol-handler?scheme=mailto"
            + "&url=https%3A%2F%2Fmail.example.com%2Fcompose%3Fto%3D%25s&page=https%3A%2F%2Fmail.example.com%2F"
        let handler = try #require(handlers.request(fromHandoff: handoff))
        #expect(handler.host == "mail.example.com" && handler.scheme == "mailto")
        let link = try #require(URL(string: "mailto:a@b.example"))
        #expect(handlers.target(for: link) == nil)

        handlers.allow(handler)
        #expect(handlers.request(fromHandoff: handoff) == nil, "Allowed once, it asks no more")
        #expect(
            handlers.target(for: link)?.absoluteString
                == "https://mail.example.com/compose?to=mailto%3Aa%40b.example",
        )
        #expect(handlers.targetFromOtherApp(for: link) == nil)
        defaults.set(true, forKey: BrowserProtocolHandlers.emailLinksKey)
        let restored = BrowserProtocolHandlers(defaults: defaults)
        #expect(restored.targetFromOtherApp(for: link) == handlers.target(for: link))
        var opened = [URL]()
        handlers.openPage = { opened.append($0) }
        let launcher = BrowserExternalAppLauncher(
            handlers: handlers,
            appURL: { _ in nil },
            open: { _ in Issue.record("A registered website handles this link") },
        )
        #expect(launcher.handles(link.absoluteString))
        launcher.open(link.absoluteString, in: nil)
        #expect(opened.map(\.absoluteString) == ["https://mail.example.com/compose?to=mailto%3Aa%40b.example"])
        #expect(!handlers.openWithHandler("webcal:x"))

        handlers.remove(handler)
        #expect(handlers.handlers.isEmpty)
        #expect(!launcher.handles(link.absoluteString))
        #expect(restored.targetFromOtherApp(for: link) == nil)
        // Another site's address, or a page off a secure context, asks nothing.
        #expect(handlers.request(fromHandoff: handoff.replacingOccurrences(of: "page=https", with: "page=http")) == nil)
        #expect(coreProtocolHandlerHandoff(address: handoff) != nil)
        #expect(!BrowserProtocolHandlers.takeHandoff("openarc://share?id=1"))
    }
}
