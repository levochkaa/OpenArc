// BrowserMobileFloatingBarTests.swift

import Foundation
import Testing
import UIKit

struct BrowserMobileFloatingBarTests {
    private typealias Layout = BrowserMobileFloatingBarLayout

    @Test(arguments: [320, 402, 440, 874] as [CGFloat]) func piecesStandInARowWithoutTouching(width: CGFloat) {
        let layout = layout(width: width)
        #expect(layout.leading.maxX + Layout.gap == layout.address.minX)
        #expect(layout.address.maxX + Layout.gap == layout.trailing.minX)
        #expect(layout.leading.minX >= Layout.margin)
        #expect(layout.trailing.maxX <= width - Layout.margin)
        #expect(layout.row.width <= Layout.maxWidth)
        #expect(abs(layout.row.midX - width / 2) < 0.01)
    }

    @Test func pillFitsTheNameInTheMiddleAndNeverPassesTheRow() {
        let layout = layout(width: 402)
        let short = layout.mini(titleWidth: 100)
        #expect(short.width == 128)
        #expect(abs(short.midX - 201) < 0.01)
        #expect(layout.mini(titleWidth: 1000).width == layout.row.width)
        #expect(Layout.collapsedHeight(safeBottom: 34) < Layout.height(safeBottom: 34))
    }

    @Test func overTheSwitcherTheMiddleIsNewTab() {
        let layout = layout(width: 402, centersPlus: true)
        #expect(layout.address.width == 96)
        #expect(abs(layout.address.midX - 201) < 0.01)
    }

    @Test func pulledPlusFillsTheRowBetweenTheCircles() {
        let layout = layout(width: 402, centersPlus: true)
        #expect(layout.pulled(0) == layout.address)
        #expect(layout.pulled(1).minX == layout.leading.maxX + Layout.gap)
        #expect(layout.pulled(1).maxX == layout.trailing.minX - Layout.gap)
        // Beside the address New Tab moves inside its capsule.
        let address = self.layout(width: 402)
        #expect(address.pulled(1) == address.address)
    }

    @Test func plusOpensSearchPulledFarEnoughOrFlicked() {
        typealias Phone = BrowserMobilePhoneViewController
        #expect(!Phone.pullOpensSearch(travel: 80, width: 402, velocity: 0))
        #expect(Phone.pullOpensSearch(travel: 130, width: 402, velocity: 0))
        #expect(Phone.pullOpensSearch(travel: 40, width: 402, velocity: 900))
        #expect(!Phone.pullOpensSearch(travel: 200, width: 402, velocity: -500))
        #expect(!Phone.pullOpensSearch(travel: -20, width: 402, velocity: 900))
    }

    /// The point the finger took stays under it, up to where the page hardly shrinks any more.
    @Test(arguments: [40, 150, 280, 420] as [CGFloat]) func draggedPageStaysUnderTheFinger(travel: CGFloat) {
        let size = CGSize(width: 402, height: 874)
        let start = CGPoint(x: 250, y: 820)
        var motion = BrowserMobileTabPinch(origin: .page(index: 1, count: 2), start: start)
        let finger = CGPoint(x: 270, y: start.y - travel)
        motion.drag(to: finger, width: size.width, height: size.height)
        let scale = 1 - motion.progress * 0.68
        #expect(scale > 0.32 && scale < 1)
        let middle = CGPoint(
            x: size.width / 2 + motion.shift * BrowserMobileTabPinch.pageStride(scale: scale, width: size.width),
            y: size.height / 2 + motion.verticalOffset,
        )
        #expect(abs(middle.x + (start.x - size.width / 2) * scale - finger.x) < 0.01)
        #expect(abs(middle.y + (start.y - size.height / 2) * scale - finger.y) < 0.01)
    }

    @Test func draggedPageOpensTheTabsUnlessItHeadsBack() {
        #expect(BrowserMobileTabPinch.dragOpensTabs(travel: 100, velocity: 0))
        #expect(BrowserMobileTabPinch.dragOpensTabs(travel: 20, velocity: -900))
        #expect(!BrowserMobileTabPinch.dragOpensTabs(travel: 30, velocity: 0))
        #expect(!BrowserMobileTabPinch.dragOpensTabs(travel: 300, velocity: 700))
    }

    @Test func barStaysDockedUntilFloatingIsChosen() throws {
        let name = "BrowserMobileFloatingBarTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        #expect(BrowserMobileBarStyle.current(defaults) == .floating)
        BrowserMobileBarStyle.address.save(in: defaults)
        #expect(BrowserMobileBarStyle.current(defaults) == .address)
        defaults.set("gone", forKey: BrowserMobileBarStyle.key)
        #expect(BrowserMobileBarStyle.current(defaults) == .floating)
    }

    @Test func glassIsOnUntilTurnedOff() throws {
        let name = "BrowserMobileFloatingBarTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        #expect(BrowserMobileGlass.isOn(defaults) == BrowserMobileGlass.isSupported)
        defaults.set(false, forKey: BrowserMobileGlass.key)
        #expect(!BrowserMobileGlass.isOn(defaults))
    }

    /// A tab just switched to has its last picture, with whatever photo was under the bar.
    @Test @MainActor func aKnownSectionGoesBeforeTheLastPicture() {
        typealias Phone = BrowserMobilePhoneViewController
        var state = BrowserMobilePageState()
        #expect(Phone.isBarDark(state) == nil)
        state.backgroundColor = .white
        #expect(Phone.isBarDark(state) == false)
        #expect(Phone.isBarDark(state, picture: true) == true)
        state.bottomColor = .black
        #expect(Phone.isBarDark(state, picture: false) == true)
    }

    @Test @MainActor func theBarsToneSurvivesARelaunchButNotAPrivateTabs() throws {
        let name = "BrowserMobileFloatingBarTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(name)
        let thumbnails = BrowserMobileTabThumbnails(directory: folder, defaults: defaults)
        thumbnails.keepBarTone(true, for: "tab", persist: true)
        thumbnails.keepBarTone(true, for: "gone", persist: true)
        thumbnails.keepBarTone(true, for: "private", persist: false)
        thumbnails.removeSaved(except: ["tab"])
        #expect(thumbnails.wasBarDark("private") == true)
        #expect(thumbnails.wasBarDark("gone") == nil)
        let relaunched = BrowserMobileTabThumbnails(directory: folder, defaults: defaults)
        #expect(relaunched.wasBarDark("tab") == true)
        #expect(relaunched.wasBarDark("private") == nil)
        relaunched.remove("tab")
        #expect(relaunched.wasBarDark("tab") == nil)
    }

    @Test @MainActor func pageBlursUnderBothFloatingBars() {
        #expect(!floatingBar(.floating).edgeBlur.isHidden)
        #expect(!floatingBar(.address).edgeBlur.isHidden)
        #expect(floatingBar(.docked).edgeBlur.isHidden)
    }

    @Test @MainActor func withoutTheBlurTheBarsStandOnSolidColorAndThePiecesStayGlass() {
        let bar = floatingBar(.floating)
        bar.blursPage = true
        bar.blursPage = false
        #expect(bar.edgeBlur.isHidden)
        #expect(bar.glass.leading.effect != nil)
        bar.style = .docked
        #expect(bar.background.effect == nil)
        // A panel out of it is glass again.
        bar.background.setGlassShare(1)
        #expect(bar.background.effect != nil)
        bar.background.setGlassShare(0)
        bar.blursPage = true
        #expect(bar.background.effect != nil)
        bar.style = .floating
        #expect(!bar.edgeBlur.isHidden)

        let band = BrowserMobileStatusBand(frame: CGRect(x: 0, y: 0, width: 402, height: 62))
        band.blursPage = false
        band.setScrollDistance(300)
        #expect(!band.pageUnderClock)
        band.blursPage = true
        #expect(band.pageUnderClock)
    }

    /// Without Liquid Glass the pieces are the blur of earlier systems, and swell by themselves under a finger.
    @Test @MainActor func piecesTurnIntoPlainBlurAndBack() {
        guard #available(iOS 26, *) else { return }
        let bar = floatingBar()
        let pieces = [bar.glass.leading, bar.glass.address, bar.glass.trailing]
        bar.glass.isLiquid = false
        #expect(pieces.allSatisfy { $0.effect is UIBlurEffect && $0.clipsToBounds })
        bar.glass.press(bar.glass.leading, true)
        #expect(bar.glass.leading.transform.a > 1)
        bar.glass.isLiquid = true
        #expect(pieces.allSatisfy { $0.effect is UIGlassEffect && $0.transform == .identity })
        bar.glass.press(bar.glass.leading, true)
        #expect(bar.glass.leading.transform == .identity)
    }

    /// The setting reaches the bars of an open sheet at once, both ways.
    @Test @MainActor func navigationBarsLoseTheirGlassAndGetItBack() throws {
        guard #available(iOS 26, *) else { return }
        let defaults = UserDefaults.standard
        let before = defaults.object(forKey: BrowserMobileGlass.key)
        func set(_ value: Any?) {
            defaults.set(value, forKey: BrowserMobileGlass.key)
            NotificationCenter.default.post(name: BrowserMobileTabLayout.didChange, object: defaults)
        }
        defer { set(before) }
        set(true)
        let root = UITableViewController()
        root.title = "First"
        let done = UIBarButtonItem(title: "Done")
        root.navigationItem.rightBarButtonItem = done
        let navigation = BrowserMobileNavigationController(rootViewController: root)
        navigation.loadViewIfNeeded()
        let page = UIViewController()
        navigation.pushViewController(page, animated: false)
        #expect(!done.hidesSharedBackground && page.navigationItem.leftBarButtonItem == nil)
        set(false)
        #expect(done.hidesSharedBackground)
        #expect(page.navigationItem.hidesBackButton)
        let back = try #require(page.navigationItem.leftBarButtonItem?.customView as? UIButton)
        #expect(back.accessibilityLabel == "First")
        set(true)
        #expect(!done.hidesSharedBackground && done.tintColor == nil)
        #expect(!page.navigationItem.hidesBackButton && page.navigationItem.leftBarButtonItem == nil)
        set(false)
        (page.navigationItem.leftBarButtonItem?.customView as? UIButton)?.sendActions(for: .primaryActionTriggered)
        #expect(navigation.topViewController === root)
    }

    @Test(arguments: [BrowserMobilePhoneBarView.PanelSource.address, .newTab])
    @MainActor func whatAPanelCoversRidesHomeWithIt(source: BrowserMobilePhoneBarView.PanelSource) {
        let bar = BrowserMobilePhoneBarView(frame: CGRect(
            x: 0,
            y: 0,
            width: 402,
            height: Layout.height(safeBottom: 34),
        ))
        bar.safeBottom = 34
        bar.style = .address
        bar.panelSource = source
        let covered: UIView = source == .address ? bar.addressButton : bar.plusButton
        let home = covered.center
        bar.hideControls(duration: 0)
        bar.ride(from: CGPoint(x: 40, y: -300))
        #expect(covered.center == CGPoint(x: 40, y: -300))
        #expect(covered.alpha == 0)
        bar.land()
        bar.restoreControls()
        #expect(covered.center == home)
        #expect(covered.alpha == 1)
    }

    /// A closing panel and the bar crossfade, so the site's name on both has to be in one place, as large and cut
    /// alike.
    @Test(arguments: [
        ("a.com", false), ("developer.mozilla.org", false), ("a-long-name.developers.cloudflare.com", false),
        ("developer.mozilla.org", true),
    ])
    @MainActor func panelsCloseWithTheNameTheBarHas(site: String, isInsecure: Bool) throws {
        let bar = floatingBar()
        bar.panelSource = .address
        bar.updateAddress(site, isInsecure: isInsecure, isLoading: false)
        bar.layoutIfNeeded()
        let capsule = bar.panelCapsule(width: 402)
        let name = try #require(names(in: bar.addressButton).first { $0.text == site })
        let place = name.convert(name.bounds, to: bar).offsetBy(dx: 0, dy: -bar.panelFrame.minY)

        let search = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 600))
        search.collapsedCapsule = capsule
        search.collapsedTitle = site
        search.isCollapsedTitleInsecure = isInsecure
        search.setFieldExpanded(false)
        let found = try #require(names(in: search).first { $0.text == site })
        #expect(found.font == name.font)
        #expect(found.bounds.size == name.bounds.size)
        // The field stands at its own height in the panel.
        #expect(abs(found.convert(found.bounds, to: search).midX - place.midX) < 0.5)

        let menu = BrowserMobilePagePanel(frame: CGRect(x: 0, y: 0, width: 402, height: 600))
        menu.update(
            host: site, isInsecure: isInsecure, canGoBack: false, canGoForward: false, isLoading: false, canCopy: true,
            canReload: true, tiles: [], display: nil, siteSettings: nil,
        )
        menu.takeCapsule(from: bar)
        let row = try #require(names(in: menu).first { $0.text == site })
        let shown = row.convert(row.bounds, to: menu)
        #expect(abs(shown.width - place.width) < 1.5)
        #expect(abs(shown.midX - place.midX) < 1)
        #expect(abs(shown.midY - place.midY) < 0.5)
        // Open, it has the row's size.
        menu.setAddressExpanded(true)
        #expect(row.transform == .identity)
        menu.returnCapsule()
    }

    /// The tab grid opens in a property animator, which would stretch a nested animation over all of its own time.
    @Test @MainActor func nameLeavesForTheSwitcherAtItsOwnPace() throws {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
        let bar = BrowserMobilePhoneBarView(frame: CGRect(x: 0, y: 784, width: 402, height: 90))
        window.addSubview(bar)
        window.isHidden = false
        bar.safeBottom = 34
        bar.style = .address
        let animator = UIViewPropertyAnimator(duration: 5, dampingRatio: 1)
        animator.addAnimations { bar.setShowsSwitcherControls(true) }
        animator.startAnimation()
        for view in [bar.addressButton, bar.moreButton, bar.reloadButton, bar.tabStack] as [UIView] {
            #expect(view.alpha == 0)
            #expect(view.layer.animation(forKey: "opacity") == nil)
            #expect(try #require(view.layer.animation(forKey: "contents")).duration < 0.1)
        }
        animator.stopAnimation(true)
    }

    /// Under a finger the controls are in the glass, which moves with all it holds; a panel gets them out of it.
    @Test @MainActor func controlsGetIntoTheGlassWithoutMoving() {
        let bar = floatingBar()
        let controls: [UIView] = [bar.tabStack, bar.addressButton, bar.moreButton, bar.reloadButton, bar.plusButton]
        let places = controls.map(bar.middle(of:))
        bar.seat()
        #expect(controls.map(bar.middle(of:)) == places)
        #expect(bar.plusButton.isDescendant(of: bar.glass.address))
        #expect(bar.moreButton.isDescendant(of: bar.glass.trailing))
        #expect(bar.addressButton.isDescendant(of: bar.glass.address))
        #expect(bar.tabStack.isDescendant(of: bar.glass.leading))
        bar.hideControls(duration: 0)
        bar.restoreControls()
        #expect(controls.map(bar.middle(of:)) == places)
        #expect(!bar.plusButton.isDescendant(of: bar.glass))
    }

    /// The bar hears of every touch in the window, and getting the controls into the glass takes a scroll's first
    /// frame.
    @Test @MainActor func aFingerOnThePageLeavesTheControlsOverTheGlass() {
        final class Touch: UIEvent {
            override var type: EventType { .touches }
        }
        let bar = floatingBar()
        #expect(bar.hitTest(CGPoint(x: bar.bounds.midX, y: -200), with: Touch()) == nil)
        #expect(!bar.plusButton.isDescendant(of: bar.glass))
        _ = bar.hitTest(bar.middle(of: bar.plusButton), with: Touch())
        #expect(bar.plusButton.isDescendant(of: bar.glass.address))
    }

    @Test @MainActor func bottomBarPageShowsEachChoiceAndSavesIt() throws {
        let name = "BrowserMobileFloatingBarTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let page = BrowserMobileBarSettingsViewController(defaults: defaults)
        page.loadViewIfNeeded()
        let table = try #require(page.tableView)
        func isChosen(_ section: Int, row: Int = 0) -> Bool {
            page.tableView(table, cellForRowAt: IndexPath(row: row, section: section))
                .accessibilityTraits
                .contains(.selected)
        }
        #expect(table.numberOfSections == 4)
        #expect(!isChosen(0) && isChosen(1) && !isChosen(2))
        page.tableView(table, didSelectRowAt: IndexPath(row: 0, section: 2))
        #expect(BrowserMobileBarStyle.current(defaults) == .address && isChosen(2) && !isChosen(1))
        #expect(isChosen(3) && !isChosen(3, row: 1))
        page.tableView(table, didSelectRowAt: IndexPath(row: 1, section: 3))
        #expect(defaults.bool(forKey: BrowserMobileTabLayout.hidesBarKey) && isChosen(3, row: 1) && !isChosen(3))
        page.tableView(table, didSelectRowAt: IndexPath(row: 0, section: 3))
        #expect(!defaults.bool(forKey: BrowserMobileTabLayout.hidesBarKey))
        page.tableView(table, didSelectRowAt: IndexPath(row: 0, section: 0))
        #expect(BrowserMobileBarStyle.current(defaults) == .docked)
    }

    @Test @MainActor func pictureOfABarIsNoBar() {
        let preview = BrowserMobileBarPreview(frame: CGRect(x: 0, y: 0, width: 360, height: 108))
        preview.show(.address)
        preview.layoutIfNeeded()
        #expect(preview.hitTest(CGPoint(x: 180, y: 80), with: nil) == nil)
        #expect(preview.accessibilityElementsHidden)
        #expect(preview.bar.accessibilityIdentifier == nil && preview.bar.plusButton.accessibilityIdentifier == nil)
        #expect(preview.bar.frame.maxY == 108 && preview.bar.moreButton.center == preview.bar.glass.trailing.center)
    }

    @Test @MainActor func pictureOfAScrolledPageShowsWhatIsLeftOfTheBar() {
        let preview = BrowserMobileBarPreview(frame: CGRect(x: 0, y: 0, width: 360, height: 108))
        for style in BrowserMobileBarStyle.allCases {
            preview.show(style, scrolled: .collapsed)
            preview.layoutIfNeeded()
            #expect(!preview.bar.isHidden && preview.bar.isCollapsed && preview.bar.plusButton.alpha == 0)
            #expect(preview.bar.frame.minY == (style == .address ? 24 : 74))
            preview.show(style, scrolled: .hidden)
            #expect(preview.bar.isHidden && preview.bar.edgeBlur.isHidden)
            // The cell is another bar's next.
            preview.show(style)
            preview.layoutIfNeeded()
            #expect(!preview.bar.isHidden && preview.bar.plusButton.alpha == 1 && preview.bar.frame.maxY == 108)
        }
    }

    @Test @MainActor func plusStandsInTheAddressAndTheMenuInItsCircle() {
        let bar = floatingBar()
        #expect(bar.plusButton.center.x == bar.glass.address.frame.maxX - 24)
        #expect(bar.moreButton.center == bar.glass.trailing.center)
        #expect(bar.reloadButton.center.x < bar.addressButton.center.x)
        bar.seat()
        #expect(bar.plusButton.isDescendant(of: bar.glass.address))
        #expect(bar.moreButton.isDescendant(of: bar.glass.trailing))
        // Over the switcher the bar is as ever.
        bar.setShowsSwitcherControls(true)
        #expect(bar.plusButton.center.x == 201 && bar.plusButton.alpha == 1 && bar.moreButton.alpha == 0)
    }

    @Test @MainActor func plusInTheAddressGoesToTheMiddleAndPushesTheNameOut() {
        let bar = floatingBar()
        bar.layoutIfNeeded()
        let end = bar.plusButton.center.x
        bar.panelSource = .newTab
        // It is there as letting go starts to open search.
        #expect(bar.pullTravel == BrowserMobilePhoneViewController.pullReach(width: 402))
        bar.pullPlus(0.5)
        bar.slideAddress(bar.pushedName, neighbor: "")
        #expect(bar.plusButton.center.x == (end + 201) / 2 && bar.plusButton.alpha == 1)
        #expect(bar.addressButton.slide < 0 && bar.reloadButton.alpha == 0 && bar.moreButton.alpha == 1)
        bar.pullPlus(1)
        #expect(bar.plusButton.center.x == 201 && bar.plusShift == 0)
        #expect(bar.panelFrame == bar.glass.address.frame)
        bar.endPull()
        #expect(bar.plusButton.center.x == end && bar.plusShift == end - 201)
        bar.slideAddress(-0.5, neighbor: "example.org")
        #expect(bar.plusButton.alpha == 0)
    }

    @Test @MainActor func plusInTheAddressRidesHomeWithItsPanel() {
        let bar = floatingBar()
        bar.layoutIfNeeded()
        bar.panelSource = .newTab
        let home = bar.plusButton.center
        bar.hideControls(duration: 0)
        #expect(bar.addressButton.alpha == 0 && bar.moreButton.alpha == 0)
        bar.ride(from: CGPoint(x: 40, y: -300))
        #expect(bar.plusButton.center == CGPoint(x: 40, y: -300))
        bar.land()
        bar.restoreControls()
        #expect(bar.plusButton.center == home && bar.addressButton.alpha == 1 && bar.moreButton.alpha == 1)
    }

    /// Search has Reload, and New Tab beside an address it grew out of, and they come home from where they are on it.
    @Test(arguments: [BrowserMobilePhoneBarView.PanelSource.address, .newTab])
    @MainActor func whatIsBesideRidesHomeWithSearch(source: BrowserMobilePhoneBarView.PanelSource) throws {
        let bar = floatingBar()
        bar.layoutIfNeeded()
        bar.panelSource = source
        let (reload, plus) = (bar.reloadButton.center, bar.plusButton.center)
        #expect(bar.besidePanel.count == (source == .address ? 2 : 1))
        #expect(try #require(bar.besidePanel.first).shift == reload.x - bar.panelFrame.midX)
        bar.hideControls(duration: 0)
        // Search's field is twice as wide and 300 points up.
        let middle = CGPoint(x: bar.panelFrame.midX, y: bar.panelFrame.midY - 300)
        bar.ride(from: CGPoint(x: middle.x + bar.plusShift * 2, y: middle.y), spread: 2)
        #expect(abs(bar.reloadButton.center.x - (middle.x + (reload.x - middle.x) * 2)) < 0.01)
        #expect(abs(bar.plusButton.center.x - (middle.x + (plus.x - middle.x) * 2)) < 0.01)
        #expect(bar.reloadButton.center.y == reload.y - 300 && bar.plusButton.center.y == plus.y - 300)
        bar.land()
        bar.restoreControls()
        #expect(bar.reloadButton.center == reload && bar.plusButton.center == plus)
        // A pull has pushed it all out.
        bar.pullPlus(0.5)
        #expect(bar.besidePanel.isEmpty)
    }

    @Test(arguments: [false, true]) @MainActor func plusLeavesWithItsGlassAsScrollingHidesTheBar(vanishes: Bool) {
        let bar = floatingBar()
        bar.vanishes = vanishes
        for share in [0.2, 0.6, 1] {
            bar.setCollapseProgress(share)
            #expect(abs(bar.plusButton.center.y - bar.glass.address.center.y) < 0.01)
            #expect(abs(bar.moreButton.center.y - bar.glass.trailing.center.y) < 0.01)
            #expect(abs(bar.moreButton.center.x - bar.glass.trailing.center.x) < 0.01)
        }
    }

    @Test @MainActor func buttonsKeepTheDockedBarsPlacesOnGlass() {
        let bar = floatingBar(.floating)
        #expect(!bar.showsAddress)
        #expect(bar.addressButton.isHidden && bar.reloadButton.isHidden)
        #expect(!bar.edgeBlur.isHidden)
        #expect(bar.plusButton.center.x == 201)
        #expect(bar.moreButton.center == bar.glass.trailing.center)
        #expect(bar.panelFrame == bar.glass.address.frame)
        bar.seat()
        #expect(bar.plusButton.isDescendant(of: bar.glass.address))
        #expect(bar.moreButton.isDescendant(of: bar.glass.trailing))
        bar.setCollapseProgress(1)
        #expect(bar.glass.address.alpha == 0)
        #expect(bar.point(inside: CGPoint(x: 120, y: 20), with: nil))
        bar.style = .docked
        #expect(bar.edgeBlur.isHidden)
    }

    /// Under a finger only the lifted piece gives way at once; the ones beside it go as the panel comes up.
    @Test(arguments: [BrowserMobileBarStyle.address, .floating]) @MainActor
    func sidesFadeWithTheFingerThatLiftsNewTab(style: BrowserMobileBarStyle) {
        let bar = floatingBar(style)
        bar.panelSource = .newTab
        let beside = bar.glass.trailing
        bar.hideControls(duration: 0.1, followsFinger: true)
        #expect(bar.glass.leading.alpha == 1 && beside.alpha == 1 && bar.tabStack.alpha == 1)
        #expect(bar.plusButton.alpha == 0)
        bar.coverSides(0.5)
        #expect(bar.glass.leading.alpha == 0.5 && beside.alpha == 0.5 && bar.tabStack.alpha == 0.5)
        bar.coverSides(1.4)
        #expect(bar.glass.leading.alpha == 0 && beside.alpha == 0)
        bar.restoreControls()
        #expect(bar.glass.leading.alpha == 1 && beside.alpha == 1 && bar.plusButton.alpha == 1)
    }

    /// New Tab's capsule is too short for the load line: it lies on the screen's edge, wherever the bar is.
    @Test @MainActor func loadLineOfTheButtonsStaysOnTheScreensEdge() {
        let screen = UIView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
        let bar = floatingBar(.floating)
        screen.addSubview(bar)
        for top: CGFloat in [790, 840, 880] {
            bar.frame.origin.y = top
            bar.placeEdgeLine()
            let line = bar.loadingLine.convert(bar.loadingLine.bounds, to: screen)
            #expect(line.width == 402)
            #expect(line.minY + BrowserMobileLoadingLine.glowAbove + BrowserMobileLoadingLine.thickness / 2 == 874)
        }
        bar.style = .address
        #expect(bar.loadingLine.isDescendant(of: bar.glass.address))
    }

    @Test(arguments: [BrowserMobileBarStyle.address, .floating], [false, true]) @MainActor
    func edgeBlurGetsLowerAsScrollingTakesTheBarDown(style: BrowserMobileBarStyle, vanishes: Bool) {
        typealias Layout = BrowserMobileFloatingBarLayout
        let screen: CGFloat = 874
        let bar = floatingBar(style)
        bar.vanishes = vanishes
        bar.safeBottom = 34
        let height = Layout.height(safeBottom: 34)
        let strip = vanishes ? 0 : style == .address ? Layout.collapsedHeight(safeBottom: 34) : 34
        let shown = [0, 0.5, 1].map { (share: CGFloat) in
            // The address's bar stays and its glass shrinks; the buttons' bar slides.
            let drop = style == .address ? 0 : (height - strip) * share
            bar.frame = CGRect(x: 0, y: screen - height + drop, width: 402, height: height)
            bar.setCollapseProgress(share)
            bar.layoutEdgeBlur()
            #expect(bar.edgeBlur.frame.height == height + BrowserMobileEdgeBlur.reach)
            return screen - bar.edgeBlur.frame.minY
        }
        let whole = height + BrowserMobileEdgeBlur.reach
        let left = vanishes ? 0 : strip + BrowserMobileEdgeBlur.reach
        #expect(shown == [whole, (whole + left) / 2, left])
    }

    /// Liquid Glass does not fade: what is left of it on the screen would go in one frame.
    @Test(arguments: [false, true]) @MainActor func glassOfTheButtonsSlidesOffTheScreen(vanishes: Bool) {
        let screen: CGFloat = 874
        let bar = floatingBar(.floating)
        bar.vanishes = vanishes
        let height = bar.bounds.height
        let strip = vanishes ? 0 : BrowserMobilePhoneBarView.height(safeBottom: 34, collapsed: true)
        var last: CGFloat = 0
        for share in [0, 0.5, 0.9, 1] as [CGFloat] {
            bar.frame.origin.y = screen - height + (height - strip) * share
            bar.setCollapseProgress(share)
            let tops = [bar.glass.leading, bar.glass.address, bar.glass.trailing].map { bar.frame.minY + $0.frame.minY }
            #expect(Set(tops).count == 1 && tops[0] > last)
            #expect(abs(bar.plusButton.center.y - bar.glass.address.center.y) < 0.01)
            #expect(abs(bar.moreButton.center.y - bar.glass.trailing.center.y) < 0.01)
            last = tops[0]
        }
        #expect(last >= screen)
    }

    @Test @MainActor func edgeBlurGoesWithTheBarAndOverTheCardStack() {
        let bar = floatingBar(.floating)
        #expect(bar.edgeBlur.share == 1)
        bar.setShowsSwitcherControls(true)
        #expect(bar.edgeBlur.share == 0)
        bar.setShowsSwitcherControls(true, showsMaterial: true)
        #expect(bar.edgeBlur.share == 1)
        bar.alpha = 0
        #expect(bar.edgeBlur.share == 0)
        bar.setShowsSwitcherControls(false)
        bar.alpha = 1
        #expect(bar.edgeBlur.share == 1)
    }

    @Test @MainActor func liftedPlusStaysInItsCapsuleUntilTheFieldOpens() throws {
        let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 400))
        panel.collapsedCapsule = CGRect(x: 153, y: 0, width: 96, height: 48)
        panel.setFieldExpanded(false)
        let capsule = try #require(panel.field.superview)
        #expect(capsule.frame == CGRect(x: 153, y: 0, width: 96, height: 48))
        panel.setLift(seat: 1, glass: 1)
        #expect(capsule.frame == CGRect(x: 153, y: 17, width: 96, height: 46))
        #expect(panel.collapsedGlyph.center == CGPoint(x: 48, y: 23))
        #expect(panel.collapsedGlyph.alpha == 1)
        #expect(panel.field.alpha == 0)
        panel.setFieldExpanded(true)
        #expect(capsule.frame == CGRect(x: 16, y: 17, width: 370, height: 46))
        #expect(panel.collapsedGlyph.alpha == 0)
        #expect(panel.field.alpha == 1)
        panel.setFieldExpanded(false)
        #expect(capsule.frame == CGRect(x: 153, y: 0, width: 96, height: 48))
    }

    /// Under a finger the address and the plus beside it fade where they stand, and a plus comes in in the middle.
    @Test @MainActor func liftedPlusGivesWayToOneInTheMiddle() throws {
        let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 400))
        panel.collapsedCapsule = CGRect(x: 84, y: 0, width: 234, height: 48)
        panel.collapsedTitle = "example.com"
        panel.collapsedPlusShift = 93
        let symbol = UIImage(systemName: "arrow.clockwise")
        panel.collapsedBeside = [BrowserMobileCapsuleGlyph(image: symbol, shift: -93)]
        panel.setFieldExpanded(false)
        let title = try #require(panel.field.superview?.subviews.first { $0 is BrowserMobileAddressButton })
        #expect(panel.collapsedGlyph.center.x == 117 + 93 && title.alpha == 1)
        // Reload goes and comes back with them.
        let reload = try #require(panel.field.superview?.subviews.first { ($0 as? UIImageView)?.image == symbol })
        #expect(reload.center.x == 117 - 93 && reload.alpha == 1)
        panel.setLift(seat: 0.175, glass: 0.1)
        #expect(abs(reload.alpha - 0.5) < 0.01 && reload.alpha == title.alpha)
        #expect(reload.alpha == panel.collapsedGlyph.alpha)
        panel.setLift(seat: 0.35, glass: 0.2)
        #expect(reload.alpha == 0 && title.alpha == 0 && panel.collapsedGlyph.alpha == 0 && panel.collapsedGlyph.center
            .x == 117 + 93)
        panel.setLift(seat: 0.55, glass: 0.4)
        #expect(panel.collapsedGlyph.center.x == 117)
        #expect(panel.collapsedGlyph.alpha > 0.1 && panel.collapsedGlyph.alpha < 0.9)
        panel.setLift(seat: 1, glass: 1)
        #expect(panel.collapsedGlyph.center.x == 117 && panel.collapsedGlyph.alpha == 1)
        // Let go there, search opens; closed, the plus is at its own place from the start.
        panel.setFieldExpanded(true)
        #expect(panel.returnPlus())
        panel.setFieldExpanded(false)
        #expect(panel.collapsedGlyph.center.x == 117 + 93 && title.alpha == 1 && !panel.returnPlus())
        // Taken back, the one in the middle fades there.
        panel.setLift(seat: 1, glass: 1)
        #expect(panel.returnPlus() && panel.collapsedGlyph.layer.animation(forKey: "return") != nil)
        panel.setFieldExpanded(false)
        #expect(panel.collapsedGlyph.center.x == 117 + 93 && panel.collapsedGlyph.alpha == 1 && title.alpha == 1)
        #expect(reload.center.x == 117 - 93 && reload.alpha == 1)
    }

    @Test @MainActor func searchHasTheSystemsLookOverAnyBarAndIncognitoIsDark() {
        let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 400))
        panel.panelStyle = .light
        panel.collapsedStyle = .dark
        #expect(panel.overrideUserInterfaceStyle == .light)
        #expect(panel.field.keyboardAppearance == .light)
        panel.isIncognito = true
        #expect(panel.overrideUserInterfaceStyle == .dark)
        panel.isIncognito = false
        #expect(panel.overrideUserInterfaceStyle == .light)
        panel.panelStyle = .dark
        panel.collapsedStyle = .light
        #expect(panel.overrideUserInterfaceStyle == .dark)
        // The system turned while the keyboard was up, which kept its look; the next search sets it.
        panel.field.keyboardAppearance = .light
        panel.panelStyle = .dark
        #expect(panel.field.keyboardAppearance == .dark)
    }

    @Test @MainActor func liftedNameKeepsItsCapsuleInTheMiddle() throws {
        let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 400))
        panel.collapsedCapsule = CGRect(x: 84, y: 0, width: 234, height: 48)
        panel.collapsedTitle = "example.com"
        panel.setFieldExpanded(false)
        panel.setLift(seat: 1, glass: 1)
        let capsule = try #require(panel.field.superview)
        #expect(capsule.frame == CGRect(x: 84, y: 17, width: 234, height: 46))
    }

    @MainActor private func names(in view: UIView) -> [BrowserMobileSiteName] {
        view.subviews.flatMap { ($0 as? BrowserMobileSiteName).map { [$0] } ?? names(in: $0) }
    }

    @MainActor private func floatingBar(_ style: BrowserMobileBarStyle = .address) -> BrowserMobilePhoneBarView {
        let bar = BrowserMobilePhoneBarView(frame: CGRect(
            x: 0, y: 0, width: 402, height: Layout.height(safeBottom: 34),
        ))
        bar.safeBottom = 34
        bar.style = style
        return bar
    }

    private func layout(width: CGFloat, centersPlus: Bool = false) -> BrowserMobileFloatingBarLayout {
        Layout(
            size: CGSize(width: width, height: Layout.height(safeBottom: 34)), safeBottom: 34,
            centersPlus: centersPlus,
        )
    }
}
