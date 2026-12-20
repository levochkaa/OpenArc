// BrowserSplitViewTests.swift

import AppKit
import GRDB
import Testing

// MARK: - BrowserSplitViewModelTests

@Suite(.serialized)
@MainActor struct BrowserSplitViewModelTests {}

// MARK: - BrowserSplitPaneLayoutTests

@Test func splitPaneFramesFillTheHostWithFixedGaps() {
    let gap = BrowserSplitPaneLayout.paneGap
    let bounds = CGRect(x: 0, y: 0, width: 1000 + gap, height: 600)
    let equal = BrowserSplitPaneLayout.frames(
        in: bounds, count: 2, orientation: .horizontal, fractions: nil, flipped: false,
    )
    #expect(equal == [CGRect(x: 0, y: 0, width: 500, height: 600), CGRect(x: 500 + gap, y: 0, width: 500, height: 600)])
    let weighted = BrowserSplitPaneLayout.frames(
        in: bounds, count: 2, orientation: .horizontal, fractions: [3, 1], flipped: false,
    )
    #expect(weighted.map(\.width) == [750, 250])
    #expect(weighted[1].maxX == bounds.maxX)
    let invalid = BrowserSplitPaneLayout.frames(
        in: bounds, count: 2, orientation: .horizontal, fractions: [1, .nan], flipped: false,
    )
    #expect(invalid == equal)
    let three = BrowserSplitPaneLayout.frames(
        in: CGRect(x: 10, y: 20, width: 900 + gap * 2, height: 100), count: 3, orientation: .horizontal,
        fractions: nil, flipped: false,
    )
    #expect(three.map(\.width).reduce(0, +) + gap * 2 == 900 + gap * 2)
    #expect(zip(three, three.dropFirst()).allSatisfy { $1.minX - $0.maxX == gap })
    #expect(BrowserSplitPaneLayout.frames(
        in: bounds, count: 1, orientation: .vertical, fractions: nil, flipped: false,
    ) == [bounds])
}

@Test func verticalSplitPanesRunTopToBottomInBothCoordinateSystems() {
    let gap = BrowserSplitPaneLayout.paneGap
    let bounds = CGRect(x: 0, y: 0, width: 800, height: 600 + gap)
    let unflipped = BrowserSplitPaneLayout.frames(
        in: bounds, count: 2, orientation: .vertical, fractions: nil, flipped: false,
    )
    #expect(unflipped[0] == CGRect(x: 0, y: 300 + gap, width: 800, height: 300))
    #expect(unflipped[1] == CGRect(x: 0, y: 0, width: 800, height: 300))
    let flipped = BrowserSplitPaneLayout.frames(
        in: bounds, count: 2, orientation: .vertical, fractions: nil, flipped: true,
    )
    #expect(flipped[0] == CGRect(x: 0, y: 0, width: 800, height: 300))
    #expect(flipped[1] == CGRect(x: 0, y: 300 + gap, width: 800, height: 300))
}

@Test func dividerDragMovesOnlyItsNeighborsAndKeepsAMinimumPane() throws {
    let gap = BrowserSplitPaneLayout.paneGap
    let minimum = BrowserSplitPaneLayout.minimumPaneLength
    // Three panes of 300 pt with two gaps.
    let length: CGFloat = 900 + gap * 2
    let dragged = try #require(BrowserSplitPaneLayout.fractions(
        movingDivider: 0, to: 360 + gap / 2, length: length, count: 3, fractions: nil,
    ))
    #expect(abs(dragged[0] - 360 / 900) < 1e-9)
    #expect(abs(dragged[1] - 240 / 900) < 1e-9)
    #expect(abs(dragged[2] - 1 / 3) < 1e-9, "The far pane keeps its size")
    let clamped = try #require(BrowserSplitPaneLayout.fractions(
        movingDivider: 1, to: 0, length: length, count: 3, fractions: dragged,
    ))
    #expect(abs(clamped[1] * 900 - minimum) < 1e-9, "A pane stops at the minimum length")
    #expect(abs(clamped.reduce(0, +) - 1) < 1e-9)
    #expect(BrowserSplitPaneLayout.fractions(movingDivider: 2, to: 10, length: length, count: 3, fractions: nil) == nil)
    let frames = BrowserSplitPaneLayout.frames(
        in: CGRect(x: 0, y: 0, width: length, height: 500), count: 3, orientation: .horizontal,
        fractions: dragged, flipped: false,
    )
    #expect(frames[0].width == 360)
    #expect(frames[1].minX == 360 + gap)
}

@Test func dividersCoverTheGapsInBothOrientations() {
    let gap = BrowserSplitPaneLayout.paneGap
    let outset = BrowserSplitPaneLayout.dividerHitOutset
    let horizontal = BrowserSplitPaneLayout.frames(
        in: CGRect(x: 0, y: 0, width: 1000 + gap, height: 600), count: 2, orientation: .horizontal,
        fractions: nil, flipped: false,
    )
    #expect(BrowserSplitPaneLayout.dividerFrames(between: horizontal, orientation: .horizontal) == [
        CGRect(x: 500 - outset, y: 0, width: gap + outset * 2, height: 600),
    ])
    let vertical = BrowserSplitPaneLayout.frames(
        in: CGRect(x: 0, y: 0, width: 800, height: 600 + gap), count: 2, orientation: .vertical,
        fractions: nil, flipped: false,
    )
    #expect(BrowserSplitPaneLayout.dividerFrames(between: vertical, orientation: .vertical) == [
        CGRect(x: 0, y: 300 - outset, width: 800, height: gap + outset * 2),
    ])
    let bounds = CGRect(x: 0, y: 0, width: 800, height: 606)
    #expect(BrowserSplitPaneLayout.axisPosition(
        of: CGPoint(x: 10, y: 100), in: bounds, orientation: .vertical, flipped: false,
    ) == 506)
    #expect(BrowserSplitPaneLayout.axisPosition(
        of: CGPoint(x: 10, y: 100), in: bounds, orientation: .vertical, flipped: true,
    ) == 100)
}

@Test func thePagePartOfAPaneSitsBelowItsBar() {
    let bar = BrowserSplitPaneLayout.paneBarHeight
    let pane = CGRect(x: 10, y: 20, width: 400, height: 300)
    #expect(BrowserSplitPaneLayout.webContentFrame(forPaneFrame: pane, flipped: false, developer: true)
        == CGRect(x: 10, y: 20, width: 400, height: 260))
    #expect(BrowserSplitPaneLayout.webContentFrame(forPaneFrame: pane, flipped: true, developer: true)
        == CGRect(x: 10, y: 60, width: 400, height: 260))
    #expect(BrowserSplitPaneLayout.webContentFrame(forPaneFrame: pane, flipped: true)
        == CGRect(x: 10, y: 20 + bar, width: 400, height: 300 - bar))
    #expect(BrowserSplitPaneLayout.webContentFrame(forPaneFrame: pane, flipped: false)
        == CGRect(x: 10, y: 20, width: 400, height: 300 - bar))
}

@Test func dividerSnapsToEqualNeighborsAndDoubleClickEqualizesThem() throws {
    let gap = BrowserSplitPaneLayout.paneGap
    let snap = BrowserSplitPaneLayout.equalSnapDistance
    let length = 1000 + gap
    let near = try #require(BrowserSplitPaneLayout.fractions(
        movingDivider: 0, to: 500 + snap - 1 + gap / 2, length: length, count: 2, fractions: [0.3, 0.7],
    ))
    #expect(near == [0.5, 0.5], "Within the snap distance the neighbors become equal")
    let far = try #require(BrowserSplitPaneLayout.fractions(
        movingDivider: 0, to: 500 + snap + 10 + gap / 2, length: length, count: 2, fractions: nil,
    ))
    #expect(abs(far[0] * 1000 - (500 + snap + 10)) < 1e-9)
    let three = try #require(BrowserSplitPaneLayout.equalizingNeighbors(
        ofDivider: 1, count: 3, fractions: [0.5, 0.1, 0.4],
    ))
    #expect(three == [0.5, 0.25, 0.25], "Only the divider's neighbors change")
    #expect(BrowserSplitPaneLayout.equalizingNeighbors(ofDivider: 2, count: 3, fractions: nil) == nil)
}

// MARK: - BrowserSplitViewPersistenceTests

@Test func aDraggedPaneLandsOnThePaneWithTheNearestCenter() {
    let row = [
        CGRect(x: 0, y: 0, width: 400, height: 600),
        CGRect(x: 408, y: 0, width: 200, height: 600),
        CGRect(x: 616, y: 0, width: 384, height: 600),
    ]
    #expect(BrowserSplitPaneLayout.paneIndex(at: CGPoint(x: 404, y: 10), in: row, orientation: .horizontal) == 1)
    #expect(BrowserSplitPaneLayout.paneIndex(at: CGPoint(x: -50, y: 10), in: row, orientation: .horizontal) == 0)
    #expect(BrowserSplitPaneLayout.paneIndex(at: CGPoint(x: 2000, y: 10), in: row, orientation: .horizontal) == 2)
    let stack = [CGRect(x: 0, y: 0, width: 800, height: 300), CGRect(x: 0, y: 308, width: 800, height: 292)]
    #expect(BrowserSplitPaneLayout.paneIndex(at: CGPoint(x: 10, y: 500), in: stack, orientation: .vertical) == 1)
    #expect(BrowserSplitPaneLayout.paneIndex(at: CGPoint(x: 10, y: 500), in: [], orientation: .vertical) == nil)
}

@Test func pageDropEdgesUseTheirZoneSizes() {
    let page = CGRect(x: 0, y: 0, width: 900, height: 600)
    #expect(BrowserSplitPaneLayout.pageDropEdge(at: CGPoint(x: 79, y: 300), in: page) == .leading)
    #expect(BrowserSplitPaneLayout.pageDropEdge(at: CGPoint(x: 81, y: 300), in: page) == nil, "At most 80 pt wide")
    #expect(BrowserSplitPaneLayout.pageDropEdge(at: CGPoint(x: 850, y: 300), in: page) == .trailing)
    #expect(BrowserSplitPaneLayout.pageDropEdge(at: CGPoint(x: 450, y: 49), in: page) == .top)
    #expect(BrowserSplitPaneLayout.pageDropEdge(at: CGPoint(x: 450, y: 560), in: page) == .bottom)
    #expect(
        BrowserSplitPaneLayout.pageDropEdge(at: CGPoint(x: 10, y: 40), in: page) == .leading,
        "The relatively closer edge wins",
    )
    let narrow = CGRect(x: 0, y: 0, width: 150, height: 600)
    #expect(
        BrowserSplitPaneLayout.pageDropEdge(at: CGPoint(x: 55, y: 300), in: narrow) == nil,
        "A third of a narrow pane",
    )
    #expect(BrowserSplitPaneLayout.pageDropPreview(for: .bottom, in: page) == CGRect(
        x: 0,
        y: 300,
        width: 900,
        height: 300,
    ))
}

@Test func splitGroupDecodingToleratesUnknownValuesAndOldSnapshots() throws {
    let group = try JSONDecoder().decode(
        BrowserTabSplitGroupSessionSnapshot.self,
        from: Data(#"{"id":"g","tabIDs":["a","b"],"orientation":"diagonal","fractions":[1,2,3],"focusedTabID":"z"}"#
            .utf8),
    )
    #expect(group.orientation == .horizontal)
    #expect(group.fractions == nil)
    #expect(group.focusedTabID == nil)
    let legacy = try JSONDecoder().decode(
        BrowserTabSessionSnapshot.self,
        from: Data(#"{"version":4,"tabs":[{"urlString":"https://a.example","placement":"temporary"}]}"#.utf8),
    )
    #expect(legacy.splitGroups == nil)
    let encoded = try JSONEncoder().encode(splitStoreSnapshot(ids: ["a", "b"], groups: [group]))
    #expect(try JSONDecoder().decode(BrowserTabSessionSnapshot.self, from: encoded).splitGroups == [group])
}

@Test func sqliteSplitGroupsSurviveRestartAndForeignWritersKeepThem() throws {
    let harness = try SplitStoreHarness()
    defer { harness.cleanup() }
    let group = BrowserTabSplitGroupSessionSnapshot(
        id: "g", tabIDs: ["a", "c"], orientation: .vertical, fractions: [0.4, 0.6], focusedTabID: "c",
    )
    do {
        let store = try harness.store()
        store.saveSnapshot(splitStoreSnapshot(ids: ["a", "b", "c"], groups: [group]))
        // A writer without split state, such as a remote projection, keeps groups.
        store.saveRemoteProjectionSnapshot(splitStoreSnapshot(ids: ["a", "b", "c"], groups: nil))
    }
    let reopened = try harness.store()
    #expect(reopened.loadSnapshot()?.splitGroups == [group])
    // A member deleted elsewhere leaves the group; one pane is not a split.
    reopened.saveRemoteProjectionSnapshot(splitStoreSnapshot(ids: ["a", "b"], groups: nil))
    #expect(try harness.store().loadSnapshot()?.splitGroups == nil)
}

@Test func sqliteSplitOnlyEditsQueueNoSyncMutations() throws {
    let harness = try SplitStoreHarness()
    defer { harness.cleanup() }
    let store = try harness.store()
    let plain = splitStoreSnapshot(ids: ["a", "b"], groups: [])
    store.saveSnapshot(plain)
    try store.bindSyncOwner(harness.owner)
    let pending = try store.pendingSyncMutations(for: harness.owner)
    let split = splitStoreSnapshot(ids: ["a", "b"], groups: [.init(id: "g", tabIDs: ["a", "b"])])
    store.saveSnapshot(split)
    #expect(try store.pendingSyncMutations(for: harness.owner) == pending)
    #expect(store.loadSnapshot()?.splitGroups == split.splitGroups)
    store.saveSnapshot(plain)
    #expect(try store.pendingSyncMutations(for: harness.owner) == pending)
    #expect(store.loadSnapshot()?.splitGroups == nil)
}

@Test func sqliteMigrationAddsSplitGroupsToAnExistingProfile() throws {
    let harness = try SplitStoreHarness()
    defer { harness.cleanup() }
    let original = splitStoreSnapshot(ids: ["a", "b"], groups: nil)
    try harness.store().saveSnapshot(original)
    let database = try DatabaseQueue(path: harness.databaseURL.path)
    try database.write { db in
        try db.execute(sql: "DROP TABLE browser_tab_split_groups")
        try db.execute(sql: "DELETE FROM grdb_migrations WHERE identifier = 'addTabSplitGroups'")
    }
    let upgraded = try harness.store()
    #expect(upgraded.loadSnapshot() == original)
    let split = splitStoreSnapshot(ids: ["a", "b"], groups: [.init(id: "g", tabIDs: ["b", "a"])])
    upgraded.saveSnapshot(split)
    #expect(try harness.store().loadSnapshot() == split)
}

// MARK: - SplitStoreHarness

private struct SplitStoreHarness {
    // MARK: Internal

    let directory: URL
    let owner: BrowserSyncOwner

    var databaseURL: URL { directory.appendingPathComponent("test.sqlite") }

    init() throws {
        self.directory = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("split-store-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        self.owner = try BrowserSyncOwner(baseURL: #require(URL(string: "https://sync.example")), userID: "owner")
    }

    func store() throws -> BrowserSQLiteSessionStore { try BrowserSQLiteSessionStore(databaseURL: databaseURL) }
    func cleanup() { try? FileManager.default.removeItem(at: directory) }
}

private func splitStoreSnapshot(
    ids: [String],
    groups: [BrowserTabSplitGroupSessionSnapshot]?,
) -> BrowserTabSessionSnapshot {
    BrowserTabSessionSnapshot(
        spaces: [BrowserSpaceSessionSnapshot(id: "space", title: "Work", systemImageName: "briefcase")],
        tabs: ids.map { BrowserTabSessionSnapshotTab(id: $0, urlString: "https://\($0).example", spaceID: "space") },
        splitGroups: groups,
    )
}
