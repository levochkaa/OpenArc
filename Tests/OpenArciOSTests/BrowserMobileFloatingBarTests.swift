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

    private func layout(width: CGFloat, showsSwitcher: Bool = false) -> BrowserMobileFloatingBarLayout {
        Layout(
            size: CGSize(width: width, height: Layout.height(safeBottom: 34)), safeBottom: 34,
            showsSwitcher: showsSwitcher,
        )
    }
}
