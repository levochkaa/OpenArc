// BrowserSiteControlCenterTests.swift

import AppKit
import Foundation
import Testing

// MARK: - SiteControlFixture

@MainActor private final class SiteControlFixture {
    // MARK: Internal

    let suite: String
    let defaults: UserDefaults
    let driver: FakeBrowserTabDriver
    let model: BrowserChromeModel

    init(extensions: [BrowserExtension] = [], mode: BrowserWindowMode = .normal) throws {
        let suite = BrowserTestDefaults.suiteName("BrowserSiteControlCenterTests")
        let defaults = try #require(UserDefaults(suiteName: suite))
        let driver = FakeBrowserTabDriver()
        self.suite = suite
        self.defaults = defaults
        self.driver = driver
        self.model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: InMemorySessionSnapshotStore(),
            sessionPreferencesStore: InMemorySessionPreferencesStore(),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(extensions: extensions),
            windowMode: mode,
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        // macOS has already let OpenArc use the camera, microphone and location.
        model.requestSystemMediaCaptureAuthorization = { _, completion in completion(true) }
        model.requestSystemLocationAuthorization = { completion in completion(true) }
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        model.createNewTab()
        driver.flushPendingCreateEvents()
        model.refreshBrowserExtensions()
    }

    func show(_ urlString: String) throws {
        let tab = try #require(model.selectedTabID)
        driver.emitUpdate(id: tab, urlString: urlString)
    }

    func cleanup() {
        model.discardUnsavedSessionForClosure()
        model.prepareForTermination()
        defaults.removePersistentDomain(forName: suite)
    }
}

@MainActor @Test func siteSettingsListRememberedAnswersAndChromiumValuesInOrder() throws {
    let fixture = try SiteControlFixture()
    defer { fixture.cleanup() }
    let url = "https://meet.example/room?x=1"
    try fixture.show(url)
    #expect(fixture.model.siteSettingRows(forURLString: url).filter { !$0.kind.isOpenArcFeature }.isEmpty)

    fixture.driver.siteSettingsByURL[url] = [.notifications: .block, .location: .allow]
    fixture.model.setSiteSetting(.microphone, value: .allow, forURLString: url)
    fixture.model.setSiteSetting(.camera, value: .block, forURLString: "https://meet.example/other")
    #expect(fixture.model.siteSettingRows(forURLString: url).filter { !$0.kind.isOpenArcFeature } == [
        .init(kind: .camera, value: .block),
        .init(kind: .microphone, value: .allow),
        .init(kind: .location, value: .allow),
        .init(kind: .notifications, value: .block),
    ])

    // Ask forgets a remembered answer; Chromium kinds go to the engine.
    fixture.model.setSiteSetting(.camera, value: .ask, forURLString: url)
    fixture.model.setSiteSetting(.notifications, value: .default, forURLString: url)
    fixture.model.setSiteSetting(.popups, value: .allow, forURLString: url)
    #expect(fixture.model.siteSettingRows(forURLString: url).filter { !$0.kind.isOpenArcFeature }.map(\.kind) == [
        .microphone,
        .location,
        .popups,
    ])
    #expect(fixture.model.rememberedSitePermissions.map(\.kind) == [.microphone])

    // Internal pages have no site settings.
    #expect(fixture.model.siteSettingRows(forURLString: "openarc://settings").isEmpty)
}

@MainActor @Test func incognitoSiteSettingsStayInTheWindow() throws {
    let fixture = try SiteControlFixture(mode: .incognito)
    defer { fixture.cleanup() }
    let url = "https://meet.example/"
    fixture.model.setSiteSetting(.camera, value: .allow, forURLString: url)
    #expect(fixture.model.userPreferencesStore.sitePermissionDecisions.isEmpty)
    #expect(fixture.model.siteSettingRows(forURLString: url).filter { !$0.kind.isOpenArcFeature } == [.init(
        kind: .camera,
        value: .allow,
    )])
}

@MainActor @Test func pictureInPictureCanGoBackToAsk() {
    #expect(BrowserSiteSettingKind.autoPictureInPicture.choices == [.allow, .block, .ask])
    #expect(BrowserSiteSettingKind.popups.choices == [.allow, .block])
}

@MainActor @Test func allSiteSettingsOpensChromiumsPageForTheOrigin() throws {
    let fixture = try SiteControlFixture()
    defer { fixture.cleanup() }
    fixture.model.openAllSiteSettings(forURLString: "https://meet.example:8443/room")
    fixture.driver.flushPendingCreateEvents()
    #expect(fixture.driver.createdTabRequests.last?.urlString
        == "openarc://settings/content/siteDetails?site=https://meet.example:8443")
}

@MainActor @Test func controlCenterLaysOutActionsWrappedExtensionsSettingsAndConnection() throws {
    let extensions = (1...6).map { BrowserExtension(id: "e\($0)", name: "E\($0)", version: "1", isEnabled: true) }
    let fixture = try SiteControlFixture(extensions: extensions)
    defer { fixture.cleanup() }
    let url = "https://meet.example/room"
    try fixture.show(url)
    try fixture.driver.onSecurityLevelChanged?(#require(fixture.model.selectedTabID), url, 3)
    fixture.model.setSiteSetting(.camera, value: .allow, forURLString: url)
    fixture.driver.siteSettingsByURL[url] = [.location: .block]

    let controller = BrowserSiteControlCenterViewController(model: fixture.model)
    var actions = [BrowserSiteControlCenterViewController.Action]()
    controller.onAction = { actions.append($0) }
    _ = controller.view
    controller.reloadSiteSettings()
    let view = controller.view
    view.layoutSubtreeIfNeeded()

    let identifiers = ["share", "boost", "capture", "capture-full-page"]
    let buttons = try identifiers.map { try #require(siteControlView("browser.site-control.\($0)", in: view)) }
    #expect(Set(buttons.map(\.frame.minY)).count == 1, "The page actions share one row")
    // Six extensions and Add wrap four to a row.
    let tiles = view.subviews.compactMap { $0 as? BrowserNativeExtensionButton }
    #expect(tiles.count == 7)
    #expect(Set(tiles.map(\.frame.minY)).count == 2)
    #expect(tiles.allSatisfy { $0.frame.maxX <= BrowserChromeLayout.siteControlPopoverWidth })
    // Tiles and page actions are the same 48 x 32 keys, four across a 236 pt popover.
    #expect(tiles.allSatisfy { $0.frame.size == CGSize(width: 48, height: 32) })
    #expect(buttons.allSatisfy { $0.frame.size == CGSize(width: 48, height: 32) })
    #expect(controller.preferredContentSize.width == 236)
    let camera = try #require(siteControlView("browser.site-control.setting.camera", in: view))
    let location = try #require(siteControlView("browser.site-control.setting.location", in: view))
    #expect(camera.frame.maxY <= location.frame.minY)
    let security = try #require(siteControlView("browser.site-control.security", in: view))
    #expect(security.accessibilityLabel() == BrowserStrings.siteControlSecure)
    #expect(security.frame.maxY <= controller.preferredContentSize.height)

    let boost = try #require(buttons[1] as? BrowserNativePressableView)
    boost.onClick(nil)
    #expect(actions == [.editBoost])
    #expect(
        siteControlView(prefix: "browser.site-control.boost-row.", in: view) == nil,
        "No Boost, no Boosts section",
    )
    fixture.model.updateBoost(host: "meet.example") { $0.css = "a {}" }
    controller.refresh()
    let id = try #require(fixture.model.userPreferencesStore.boosts.first?.syncID)
    let boostRow = try #require(siteControlView(
        "browser.site-control.boost-row.\(id)",
        in: view,
    ) as? BrowserNativePressableView)
    #expect(!boostRow.isHidden)
    boostRow.onClick(nil)
    #expect(fixture.model.boost(forHost: "meet.example").isEnabled == false, "A click on the Boost turns it off")
    (siteControlView("browser.site-control.boost-edit.\(id)", in: view) as? BrowserNativePressableView)?.onClick(nil)
    #expect(actions == [.editBoost, .editSiteBoost(id)])

    // A page that moves to another origin while the popover is open shows that
    // site's settings: a plain HTTP page without any, and not secure.
    try fixture.show("http://plain.example/")
    controller.refresh()
    #expect(security.accessibilityLabel() == BrowserStrings.siteControlNotSecure)
    #expect(siteControlView("browser.site-control.setting.camera", in: view)?.isHidden ?? true)
}

@MainActor @Test(arguments: [3, 5]) func replacingThePageAtTheSameAddressNeedsANewVerdict(previous: Int) throws {
    let fixture = try SiteControlFixture()
    defer { fixture.cleanup() }
    let id = try #require(fixture.model.selectedTabID)
    let url = "https://same.example/"
    let controller = BrowserSiteControlCenterViewController(model: fixture.model)
    let chip = try #require(siteControlView("browser.site-control.security", in: controller.view))
    try fixture.show(url)
    fixture.driver.onSecurityLevelChanged?(id, url, previous)
    controller.refresh()
    #expect(!chip.isHidden)
    // A repeated address alone does not replace a page. The controller withdraws the verdict before changing engines.
    try fixture.show(url)
    #expect(fixture.model.currentTab?.securityLevel == previous)
    fixture.driver.onSecurityLevelChanged?(id, url, -1)
    fixture.driver.emitTabCreationState(id: id, state: .creating)
    fixture.driver.emitTabCreationState(id: id, state: .ready)
    try fixture.show(url)
    controller.refresh()
    #expect(chip.isHidden)
    #expect(fixture.model.currentTab?.securityLevel == nil)
    fixture.driver.onSecurityLevelChanged?(id, url, previous == 3 ? 5 : 3)
    controller.refresh()
    #expect(!chip.isHidden)
    let expected: CorePageSecurity = previous == 3 ? .dangerous : .secure
    #expect(fixture.model.currentTab?.security == expected)
}

@MainActor @Test func aSecureVerdictBelongsOnlyToTheAddressThatReceivedIt() throws {
    let fixture = try SiteControlFixture()
    defer { fixture.cleanup() }
    let id = try #require(fixture.model.selectedTabID)
    let controller = BrowserSiteControlCenterViewController(model: fixture.model)
    let chip = try #require(siteControlView("browser.site-control.security", in: controller.view))
    var actions = [BrowserSiteControlCenterViewController.Action]()
    controller.onAction = { actions.append($0) }
    try fixture.show("https://valid.example/")
    controller.refresh()
    #expect(chip.isHidden)
    fixture.driver.onSecurityLevelChanged?(id, "https://valid.example/", 3)
    controller.refresh()
    #expect(!chip.isHidden && chip.accessibilityLabel() == BrowserStrings.siteControlSecure)
    #expect(chip.isAccessibilityElement())
    #expect(chip.accessibilityRole() == .button)
    #expect(chip.accessibilityPerformPress())
    #expect(actions == [.showCertificate])
    try fixture.show("https://invalid.example/")
    controller.refresh()
    #expect(chip.isHidden)
    fixture.driver.onSecurityLevelChanged?(id, "https://valid.example/", 3)
    controller.refresh()
    #expect(chip.isHidden, "A late callback from the preceding page cannot bless the new address")
    fixture.driver.onSecurityLevelChanged?(id, "https://invalid.example/", 5)
    controller.refresh()
    #expect(!chip.isHidden && chip.accessibilityLabel() == BrowserStrings.siteControlNotSecure)
    #expect(fixture.model.currentTab?.security == .dangerous)
    #expect(chip.accessibilityPerformPress())
    fixture.driver.onSecurityLevelChanged?(id, "https://invalid.example/", 6)
    #expect(fixture.model.currentTab?.security == .notSecure)
    controller.refresh()
    #expect(chip.accessibilityRole() == .staticText)
    #expect(!chip.accessibilityPerformPress())
    #expect(actions == [.showCertificate, .showCertificate])
    fixture.driver.onSecurityLevelChanged?(id, "https://invalid.example/", -1)
    controller.refresh()
    #expect(chip.isHidden)
}

@MainActor private func siteControlView(prefix: String, in view: NSView) -> NSView? {
    if view.accessibilityIdentifier().hasPrefix(prefix) {
        return view
    }
    return view.subviews.lazy.compactMap { siteControlView(prefix: prefix, in: $0) }.first
}

@MainActor private func siteControlView(_ identifier: String, in view: NSView) -> NSView? {
    if view.accessibilityIdentifier() == identifier {
        return view
    }
    for subview in view.subviews {
        if let match = siteControlView(identifier, in: subview) {
            return match
        }
    }
    return nil
}

@MainActor @Test func controlCenterKeepsWherePopoverPlacesItsContent() throws {
    let fixture = try SiteControlFixture(extensions: [])
    defer { fixture.cleanup() }
    try fixture.show("https://meet.example/room")
    let controller = BrowserSiteControlCenterViewController(model: fixture.model)
    // A popover with its arrow on the left puts the content past the arrow.
    controller.view.setFrameOrigin(NSPoint(x: 13, y: 0))
    controller.reloadSiteSettings()
    #expect(controller.view.frame.origin == NSPoint(x: 13, y: 0))
    #expect(controller.view.frame.size == controller.preferredContentSize)
}

@MainActor @Test func boostRowArrowTakesItsOwnClicks() throws {
    let row = BrowserSiteBoostRowView(frame: NSRect(x: 0, y: 0, width: 244, height: 48))
    var toggles = 0
    var edits = 0
    row.onClick = { _ in toggles += 1 }
    row.onEdit = { edits += 1 }
    row.update(BrowserBoost(host: "example.com"))
    row.boostID = "b"
    row.layoutSubtreeIfNeeded()
    let arrow = try #require(siteControlView("browser.site-control.boost-edit.b", in: row))
    let arrowCenter = row.convert(NSPoint(x: arrow.bounds.midX, y: arrow.bounds.midY), from: arrow)
    // hitTest takes a point in the superview's coordinates; the row's frame starts at zero.
    #expect(row.hitTest(arrowCenter) === arrow)
    #expect(row.hitTest(NSPoint(x: 60, y: 24)) === row)
    #expect(toggles == 0 && edits == 0)
}

@MainActor @Test func connectionChipShowsItsWholeLabel() throws {
    let fixture = try SiteControlFixture()
    defer { fixture.cleanup() }
    try fixture.show("http://plain.example/")
    let controller = BrowserSiteControlCenterViewController(model: fixture.model)
    _ = controller.view
    controller.refresh()
    let security = try #require(siteControlView("browser.site-control.security", in: controller.view))
    let label = try #require(security.subviews.compactMap { $0 as? NSTextField }.first)
    #expect(label.stringValue == BrowserStrings.siteControlNotSecure)
    // The label's frame holds its text with the cell's inset on both sides.
    #expect(label.frame.width >= ceil(label.attributedStringValue.size().width) + 4)
    #expect(security.frame.width == label.frame.width + 36)
}
