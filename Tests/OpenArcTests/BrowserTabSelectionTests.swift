// BrowserTabSelectionTests.swift

import Foundation
import Testing

private func listedTab(_ id: String, space: String = "space", activity: Double = 0) -> BrowserChromeModel.Tab {
    BrowserChromeModel.Tab(
        id: id,
        syncID: id,
        spaceID: space,
        title: id,
        userTitleOverride: nil,
        urlString: "https://example.com/\(id)",
        faviconURLString: nil,
        placement: .temporary,
        lastActivityAt: Date(timeIntervalSinceReferenceDate: activity),
    )
}

/// The core's tab list, sent only the range that changed each time, holds the tabs it was last given
/// through inserts, removals, moves and edits.
@Test func coreTabListFollowsEveryEdit() {
    var generator = SystemRandomNumberGenerator()
    let list = CoreTabList()
    var held = [BrowserChromeModel.Tab]()
    var tabs = [BrowserChromeModel.Tab]()
    var next = 0
    for _ in 0..<400 {
        switch Int.random(in: 0..<5, using: &generator) {
        case 0:
            next += 1
            tabs.insert(listedTab("t\(next)"), at: Int.random(in: 0...tabs.count, using: &generator))
        case 1 where !tabs.isEmpty:
            tabs.remove(at: Int.random(in: tabs.indices, using: &generator))
        case 2 where tabs.count > 1:
            let moved = tabs.remove(at: Int.random(in: tabs.indices, using: &generator))
            tabs.insert(moved, at: Int.random(in: 0...tabs.count, using: &generator))
        case 3 where !tabs.isEmpty:
            let index = Int.random(in: tabs.indices, using: &generator)
            tabs[index].spaceID = tabs[index].spaceID == "space" ? "other" : "space"
            tabs[index].lastActivityAt = Date(timeIntervalSinceReferenceDate: Double(next))
        default:
            if !tabs.isEmpty { tabs[Int.random(in: tabs.indices, using: &generator)].title = "renamed" }
        }
        list.update(from: held, to: tabs)
        held = tabs
        #expect(list.ids() == tabs.map(\.id))
    }
    let other = tabs.filter { $0.spaceID == "other" }.map(\.id)
    #expect(list.spaceSelectedTabIndices(spaces: [CoreSpaceShownTab(spaceId: "other", tabId: other.last)])
        == [other.isEmpty ? nil : UInt32(other.count - 1)])
}
