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
        let layout = layout(width: 402, showsSwitcher: true)
        #expect(layout.address.width == 96)
        #expect(abs(layout.address.midX - 201) < 0.01)
    }

    @Test func barStaysDockedUntilFloatingIsChosen() throws {
        let name = "BrowserMobileFloatingBarTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        #expect(BrowserMobileBarStyle.current(defaults) == .docked)
        BrowserMobileBarStyle.floating.save(in: defaults)
        #expect(BrowserMobileBarStyle.current(defaults) == .floating)
        defaults.set("gone", forKey: BrowserMobileBarStyle.key)
        #expect(BrowserMobileBarStyle.current(defaults) == .docked)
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
        bar.style = .floating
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

    /// The tab grid opens in a property animator, which would stretch a nested animation over all of its own time.
    @Test @MainActor func nameLeavesForTheSwitcherAtItsOwnPace() throws {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
        let bar = BrowserMobilePhoneBarView(frame: CGRect(x: 0, y: 784, width: 402, height: 90))
        window.addSubview(bar)
        window.isHidden = false
        bar.safeBottom = 34
        bar.style = .floating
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
        #expect(bar.plusButton.isDescendant(of: bar.glass.trailing))
        #expect(bar.addressButton.isDescendant(of: bar.glass.address))
        #expect(bar.tabStack.isDescendant(of: bar.glass.leading))
        bar.hideControls(duration: 0)
        bar.restoreControls()
        #expect(controls.map(bar.middle(of:)) == places)
        #expect(!bar.plusButton.isDescendant(of: bar.glass))
    }

    @Test(arguments: [false, true]) @MainActor func plusLeavesWithItsGlassAsScrollingHidesTheBar(vanishes: Bool) {
        let bar = floatingBar()
        bar.vanishes = vanishes
        for share in [0.2, 0.6, 1] {
            bar.setCollapseProgress(share)
            #expect(abs(bar.plusButton.center.y - bar.glass.trailing.center.y) < 0.01)
            #expect(abs(bar.plusButton.center.x - bar.glass.trailing.center.x) < 0.01)
        }
    }

    @Test @MainActor func liftedPlusStaysInACircleUntilTheFieldOpens() throws {
        let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 400))
        panel.collapsedCapsule = CGRect(x: 326, y: 0, width: 48, height: 48)
        panel.setFieldExpanded(false)
        let capsule = try #require(panel.field.superview)
        #expect(capsule.frame == CGRect(x: 326, y: 0, width: 48, height: 48))
        panel.setLift(seat: 1, glass: 1)
        #expect(capsule.frame == CGRect(x: 340, y: 17, width: 46, height: 46))
        #expect(panel.collapsedGlyph.center == CGPoint(x: 23, y: 23))
        #expect(panel.collapsedGlyph.alpha == 1)
        #expect(panel.field.alpha == 0)
        panel.setFieldExpanded(true)
        #expect(capsule.frame == CGRect(x: 16, y: 17, width: 370, height: 46))
        #expect(panel.collapsedGlyph.alpha == 0)
        #expect(panel.field.alpha == 1)
        panel.setFieldExpanded(false)
        #expect(capsule.frame == CGRect(x: 326, y: 0, width: 48, height: 48))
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

    @MainActor private func floatingBar() -> BrowserMobilePhoneBarView {
        let bar = BrowserMobilePhoneBarView(frame: CGRect(
            x: 0, y: 0, width: 402, height: Layout.height(safeBottom: 34),
        ))
        bar.safeBottom = 34
        bar.style = .floating
        return bar
    }

    private func layout(width: CGFloat, showsSwitcher: Bool = false) -> BrowserMobileFloatingBarLayout {
        Layout(
            size: CGSize(width: width, height: Layout.height(safeBottom: 34)), safeBottom: 34,
            showsSwitcher: showsSwitcher,
        )
    }
}
