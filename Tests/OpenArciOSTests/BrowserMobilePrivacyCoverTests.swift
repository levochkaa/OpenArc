// BrowserMobilePrivacyCoverTests.swift

import BrowserMobileTestHost
import Foundation
import Testing
import UIKit

// MARK: - BrowserMobilePrivacyCoverTests

@Suite(.serialized)
@MainActor struct BrowserMobilePrivacyCoverTests {
    // MARK: Internal

    @Test func theBackgroundPictureOfPrivateTabsIsCoveredAtOnce() throws {
        let f = try CoverFixture(.privateTabs, delay: 60)
        defer { f.cover.sceneDidBecomeActive() }
        f.cover.sceneWillResignActive()
        #expect(!f.cover.isCovering, "A system alert or Control Center does not flash it")
        f.cover.sceneDidEnterBackground()
        let window = try #require(f.cover.window)
        #expect(!window.isHidden && window.alpha == 1 && window.windowScene === f.scene)
        #expect(window.windowLevel > .alert && !window.isKeyWindow)
        #expect(window.frame == f.scene.effectiveGeometry.coordinateSpace.bounds)
        f.cover.sceneDidBecomeActive()
        #expect(!f.cover.isCovering && f.hidden.isEmpty)
    }

    @Test func theAppSwitcherIsCoveredUnlessTheAppComesRightBack() async throws {
        let f = try CoverFixture(.privateTabs, delay: 0.05)
        f.cover.sceneWillResignActive()
        f.cover.sceneDidBecomeActive()
        try await Task.sleep(for: .milliseconds(200))
        #expect(!f.cover.isCovering)
        f.cover.sceneWillResignActive()
        #expect(await coverEventually { f.cover.isCovering })
        // Still fading in as the app goes on to the background.
        f.cover.sceneDidEnterBackground()
        #expect(f.cover.window?.alpha == 1)
        #expect(f.cover.window?.layer.animationKeys() == nil)
        f.cover.sceneDidBecomeActive()
        #expect(!f.cover.isCovering)
    }

    @Test func aRegularPageStaysInThePictureWithoutPrivateMiniatures() throws {
        let regular = try CoverFixture(.regular, delay: 60)
        regular.cover.sceneDidEnterBackground()
        #expect(!regular.cover.isCovering && regular.hidden.isEmpty)
        regular.cover.sceneDidBecomeActive()
        #expect(regular.hidden.isEmpty)

        let cards = try CoverFixture(.privateCards, delay: 60)
        cards.cover.sceneDidEnterBackground()
        #expect(!cards.cover.isCovering && cards.hidden == [true])
        cards.cover.sceneDidBecomeActive()
        #expect(cards.hidden == [true, false])
    }

    @Test func theBrowserSaysWhatOfItIsPrivate() async throws {
        let engine = MobileTabsEngine()
        let workspace = BrowserMobileWorkspace(engine: engine, store: CoverMemoryStore())
        await workspace.restore()
        workspace.submit("https://example.com/regular")
        let regular = try #require(workspace.selectedTabID)
        let browser = BrowserMobilePhoneViewController(workspace: workspace, contentView: engine.hostView)
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.rootViewController = browser
        window.isHidden = false
        defer {
            window.isHidden = true
            window.rootViewController = nil
        }
        browser.view.layoutIfNeeded()
        #expect(browser.privacyContent == .regular)
        workspace.submitInNewPrivateTab("https://example.com/secret")
        let secret = try #require(workspace.selectedTabID)
        #expect(browser.privacyContent == .privateTabs)
        workspace.selectTab(id: regular)
        #expect(browser.privacyContent == .privateCards)

        // The memory cache is emptied in the background; a private picture has no file.
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 20, height: 40)).image { context in
            UIColor.systemRed.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 20, height: 40))
        }
        BrowserMobileTabThumbnails.shared.store(picture, for: secret, persist: false)
        browser.hidesPrivateCards = true
        BrowserMobileTabThumbnails.shared.remove(secret)
        browser.hidesPrivateCards = false
        #expect(BrowserMobileTabThumbnails.shared.image(for: secret) === picture)
        workspace.closeTab(id: secret)
        #expect(browser.privacyContent == .regular)
        #expect(await workspace.shutdown())
    }
}

// MARK: - CoverFixture

@MainActor private final class CoverFixture {
    let scene: UIWindowScene
    private(set) var hidden = [Bool]()
    private(set) var cover: BrowserMobilePrivacyCover!

    init(_ content: BrowserMobilePrivacyCover.Content, delay: TimeInterval) throws {
        self.scene = try #require(BrowserMobileTestScene.windowScene)
        self.cover = BrowserMobilePrivacyCover(
            scene: scene, delay: delay, content: { content }, hidePrivateCards: { [weak self] in
                self?.hidden.append($0)
            },
        )
    }
}

// MARK: - CoverMemoryStore

private actor CoverMemoryStore: BrowserMobileSessionStoring {
    func load() -> BrowserMobileSession? { nil }
    func save(_: BrowserMobileSession) {}
}

@MainActor private func coverEventually(_ condition: () -> Bool) async -> Bool {
    for _ in 0..<300 where !condition() {
        try? await Task.sleep(for: .milliseconds(10))
    }
    return condition()
}
