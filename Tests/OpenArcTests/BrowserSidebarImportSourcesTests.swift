// BrowserSidebarImportSourcesTests.swift

import Foundation
import GRDB
import Testing

// MARK: - SidebarHome

/// A made-up home folder whose Application Support holds other browsers' files.
private struct SidebarHome {
    let url: URL

    var locations: BrowserImportLocations { BrowserImportLocations(home: url) }

    init() throws {
        self.url = FileManager.default.temporaryDirectory.appendingPathComponent("SidebarHome-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    }

    func cleanup() {
        try? FileManager.default.removeItem(at: url)
    }

    @discardableResult func write(_ contents: String, at path: String, modified: Date? = nil) throws -> URL {
        try write(Data(contents.utf8), at: path, modified: modified)
    }

    @discardableResult func write(_ data: Data, at path: String, modified: Date? = nil) throws -> URL {
        let file = locations.applicationSupport.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: file)
        if let modified {
            try FileManager.default.setAttributes([.modificationDate: modified], ofItemAtPath: file.path)
        }
        return file
    }

    /// A SQLite database at a path below Application Support.
    func database(at path: String, _ fill: (Database) throws -> Void) throws {
        let file = locations.applicationSupport.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let queue = try DatabaseQueue(path: file.path)
        try queue.write(fill)
        try queue.close()
    }
}

private typealias Node = BrowserImportedSidebar.Node

private func tab(_ url: String, _ savedTitle: String? = nil, title: String? = nil) -> Node {
    .tab(title: title, savedTitle: savedTitle, urlString: url)
}

// MARK: - Cra

/// Cra's `sidebar.json`, with made-up content in its shape.
private let craSample = """
{"version": 1,
 "spaceOrder": ["S2", "s1"],
 "favoritesContainerID": null,
 "profiles": [{"id": "aaaa-1", "name": "Work"}],
 "spaces": [
  {"id": "S1", "title": "Personal", "emoji": "🌱", "favoritesContainerID": "FAV", "pinnedContainerID": "P1",
   "todayContainerID": "T1", "theme": {"colors": ["#336699", "#FFFFFF"], "intensity": 0.5, "noise": 0.2}},
  {"id": "S2", "title": "Work", "emoji": "", "symbol": "briefcase", "favoritesContainerID": "FAV",
   "pinnedContainerID": "P2", "todayContainerID": "T2", "profileID": "AAAA-1"},
  {"id": "S3", "title": "Gone profile", "emoji": "", "pinnedContainerID": "P3", "profileID": "BBBB-2"},
  {"id": "S4", "title": "Blank window", "emoji": "", "pinnedContainerID": "P4", "standaloneWindowID": "W"}
 ],
 "items": [
  {"id": "FAV", "children": ["B1"], "data": {"container": {"_0": {"favorites": {"spaceID": "S1"}}}}},
  {"id": "B1", "parentID": "FAV", "children": [],
   "data": {"tab": {"_0": {"url": "https://mail.example/inbox/4", "savedURL": "https://mail.example/", "savedTitle": "Mail"}}}},
  {"id": "P1", "children": ["D1", "C2", "SP", "NOTE"], "data": {"container": {"_0": {"pinned": {"spaceID": "S1"}}}}},
  {"id": "D1", "parentID": "P1", "title": "Docs", "folderSymbol": "book", "children": ["C1", "D2"], "data": {"folder": {}}},
  {"id": "C1", "children": [], "title": "Spec",
   "data": {"tab": {"_0": {"url": "https://docs.example/now", "savedURL": "https://docs.example/", "savedTitle": "Docs"}}}},
  {"id": "D2", "title": "Empty", "children": [], "data": {"folder": {}}},
  {"id": "C2", "children": [], "data": {"tab": {"_0": {"url": "https://only-url.example/", "savedURL": ""}}}},
  {"id": "SP", "children": ["C3", "C4"], "data": {"split": {"_0": {"orientation": "horizontal"}}}},
  {"id": "C3", "children": [], "data": {"tab": {"_0": {"savedURL": "https://left.example/"}}}},
  {"id": "C4", "children": [], "data": {"tab": {"_0": {"savedURL": "not a url"}}}},
  {"id": "NOTE", "children": [], "data": {"easel": {"_0": {}}}},
  {"id": "P2", "children": ["C5"], "data": {"container": {"_0": {"pinned": {"spaceID": "S2"}}}}},
  {"id": "C5", "children": [], "data": {"tab": {"_0": {"savedURL": "https://work.example/"}}}},
  {"id": "T1", "children": ["C6"], "data": {"container": {"_0": {"today": {"spaceID": "S1"}}}}},
  {"id": "C6", "children": [], "data": {"tab": {"_0": {"savedURL": "https://today.example/"}}}}
 ]}
"""

@Test func craSpacesKeepTheirOrderFoldersSplitsProfilesAndSharedFavorites() throws {
    let sidebar = try BrowserImportedSidebar(craData: Data(craSample.utf8))
    #expect(sidebar.spaces.map(\.title) == ["Work", "Personal", "Gone profile"], "Blank-window Spaces stay out")
    let work = sidebar.spaces[0]
    let personal = sidebar.spaces[1]
    #expect(work.icon == "briefcase")
    #expect(work.profileDirectory == "Profile AAAA-1")
    #expect(personal.profileDirectory == nil)
    #expect(sidebar.spaces[2].profileDirectory == nil, "A profile Cra no longer lists falls back to the first")
    #expect(personal.icon == BrowserIconImage.name(emoji: "🌱"))
    #expect(personal.theme?.colors.count == 2)
    #expect(personal.theme?.intensity == 0.5)
    #expect(personal.pinned == [
        .folder(title: "Docs", icon: "book", children: [
            tab("https://docs.example/", "Docs", title: "Spec"),
            .folder(title: "Empty", icon: nil, children: []),
        ]),
        tab("https://only-url.example/"),
        tab("https://left.example/"),
    ], "Saved pages win, a split adds its tabs, and Today and unknown kinds stay out")
    #expect(sidebar.favorites == [tab("https://mail.example/", "Mail")], "A shared list comes once")
    #expect(sidebar.profileNames == ["Profile AAAA-1": "Work"])
    #expect(throws: BrowserImportedSidebar.ImportError.unreadable) {
        try BrowserImportedSidebar(craData: Data("[]".utf8))
    }
}

// MARK: - Crest

private let crestSample = """
{"defaultSpaceID": {"rawValue": "11111111-1111-1111-1111-111111111111"},
 "spaces": [
  {"id": {"rawValue": "11111111-1111-1111-1111-111111111111"},
   "profile": {"id": "aaaaaaaa-0000-0000-0000-000000000001"},
   "name": "Work", "symbol": "crest.emoji:🛠️",
   "folders": [
    {"id": {"rawValue": "F1"}, "location": "saved", "title": "Docs"},
    {"id": {"rawValue": "F2"}, "location": "saved", "title": "Specs", "parentID": {"rawValue": "F1"}, "symbol": "doc"},
    {"id": {"rawValue": "F3"}, "location": "saved", "title": "Anchored", "orderAnchorTabID": {"rawValue": "T4"}},
    {"id": {"rawValue": "F4"}, "location": "saved", "title": "Last"},
    {"id": {"rawValue": "F5"}, "location": "current", "title": "Open folder"}
   ],
   "tabs": [
    {"id": {"rawValue": "T0"}, "title": "Mail", "url": "https://mail.example/inbox", "savedURL": "https://mail.example/",
     "placement": "pinned"},
    {"id": {"rawValue": "T1"}, "title": "Home", "url": "https://home.example/", "placement": "saved",
     "customTitle": "My home"},
    {"id": {"rawValue": "T2"}, "title": "Spec", "url": "https://docs.example/spec", "placement": "saved",
     "folderID": {"rawValue": "F2"}},
    {"id": {"rawValue": "T3"}, "title": "Guide", "url": "https://docs.example/guide", "placement": "saved",
     "folderID": {"rawValue": "F1"}},
    {"id": {"rawValue": "T4"}, "title": "News", "url": "https://news.example/", "placement": "current"},
    {"id": {"rawValue": "T5"}, "title": "Board", "url": "https://board.example/", "placement": "someday"},
    {"id": {"rawValue": "T6"}, "title": "Settings", "placement": "saved", "nativeContent": {"kind": "settings"}},
    {"id": {"rawValue": "T7"}, "title": "Start", "placement": "saved"}
   ]},
  {"id": {"rawValue": "22222222-2222-2222-2222-222222222222"},
   "profile": {"id": "BBBBBBBB-0000-0000-0000-000000000002"},
   "sharedProfileID": "aaaaaaaa-0000-0000-0000-000000000001",
   "name": "Work notes", "symbol": "note.text", "branding": {"iconStyle": "simpleSymbol"}, "folders": [], "tabs": []},
  {"id": {"rawValue": "33333333-3333-3333-3333-333333333333"},
   "profile": {"id": "CCCCCCCC-0000-0000-0000-000000000003"},
   "name": "Home", "symbol": "house", "branding": {"iconStyle": "layeredCrest"}, "folders": [], "tabs": []}
 ]}
"""

private func writeCrestSession(_ json: String, in home: SidebarHome) throws {
    try home.database(at: "Crest/ControlPlane/session.sqlite") { db in
        try db.execute(sql: "CREATE TABLE checkpoint (part TEXT PRIMARY KEY, data BLOB NOT NULL)")
        try db.execute(sql: "INSERT INTO checkpoint VALUES ('journal', x'7B7D')")
        try db.execute(sql: "INSERT INTO checkpoint VALUES ('core', ?)", arguments: [Data(json.utf8)])
    }
}

@Test func crestSavedTabsBecomePinnedFoldersAndItsPinnedGridBecomesFavorites() throws {
    let home = try SidebarHome()
    defer { home.cleanup() }
    try writeCrestSession(crestSample, in: home)
    let sidebar = try BrowserImportedSidebar.load(.crest, locations: home.locations)
    #expect(sidebar.spaces.map(\.title) == ["Work", "Work notes", "Home"])
    let work = sidebar.spaces[0]
    #expect(work.icon == BrowserIconImage.name(emoji: "🛠️"))
    #expect(sidebar.spaces[1].icon == "note.text")
    #expect(sidebar.spaces[2].icon == nil, "A Space shown as a crest does not show its symbol")
    #expect(work.pinned == [
        tab("https://home.example/", "Home", title: "My home"),
        .folder(title: "Docs", icon: nil, children: [
            .folder(title: "Specs", icon: "doc", children: [tab("https://docs.example/spec", "Spec")]),
            tab("https://docs.example/guide", "Guide"),
        ]),
        tab("https://board.example/", "Board"),
        .folder(title: "Anchored", icon: nil, children: []),
        .folder(title: "Last", icon: nil, children: []),
    ], "A folder sits at its first tab; unknown placements read as saved; open tabs and native pages stay out")
    #expect(sidebar.favorites == [tab("https://mail.example/", "Mail")])
    #expect(sidebar.spaces.map(\.profileDirectory) == [
        "Crest-AAAAAAAA-0000-0000-0000-000000000001",
        "Crest-AAAAAAAA-0000-0000-0000-000000000001",
        "Crest-CCCCCCCC-0000-0000-0000-000000000003",
    ], "A Space sharing sign-ins browses in the other's profile")
    #expect(sidebar.profileNames["Crest-AAAAAAAA-0000-0000-0000-000000000001"] == "Work, Work notes")

    #expect(throws: BrowserImportedSidebar.ImportError.missing) {
        try BrowserImportedSidebar.load(
            .crest,
            locations: BrowserImportLocations(home: home.url.appendingPathComponent("elsewhere")),
        )
    }
    #expect(throws: BrowserImportedSidebar.ImportError.unreadable) {
        try BrowserImportedSidebar(crestCheckpoint: Data("{}".utf8))
    }
}

@Test func crestAndCraProfilesTakeTheNamesTheirSidebarsGiveThem() throws {
    let home = try SidebarHome()
    defer { home.cleanup() }
    try writeCrestSession(crestSample, in: home)
    try home.write("{}", at: "Crest/Chromium/Default/Preferences")
    try home.write("{}", at: "Crest/Chromium/Crest-AAAAAAAA-0000-0000-0000-000000000001/Preferences")
    try home.write("{}", at: "Crest/Chromium/Crest-CCCCCCCC-0000-0000-0000-000000000003/Preferences")
    let crest = BrowserBookmarkImportSource.crest.importProfiles(in: home.locations)
    #expect(Set(crest.map(\.name)) == ["Work, Work notes", "Home"], "Crest's Default serves private windows")

    try home.write(craSample, at: "Cra/sidebar.json")
    try home.write("{}", at: "Cra/Chromium/Default/Preferences")
    try home.write("{}", at: "Cra/Chromium/Profile AAAA-1/Preferences")
    let cra = BrowserBookmarkImportSource.cra.importProfiles(in: home.locations)
    #expect(Set(cra.map(\.name)) == ["Default", "Work"])
}

@MainActor @Test func crestSpacesGoToTheProfilesChosenForTheirFolders() throws {
    let sidebar = try BrowserImportedSidebar(crestCheckpoint: Data(crestSample.utf8))
    let f = SidebarDragFixture(temporary: ["x"])
    f.model.profileDirectories = BrowserSpaceProfileDirectories(
        windowProfile: "Default",
        profiles: { [] },
        cachePath: { "/profiles/\($0)" },
    )
    let result = f.model.importSidebar(sidebar, profiles: BrowserSidebarProfileChoice(
        skipped: ["Crest-CCCCCCCC-0000-0000-0000-000000000003"],
        targets: [:],
    ))
    #expect(result.spaceCount == 2)
    #expect(result.favoriteCount == 1)
    #expect(!f.model.spaces.contains { $0.title == "Home" }, "Its profile was left out")
    let work = try #require(f.model.spaces.first { $0.title == "Work" })
    #expect(f.model.spaceProfilesByID[work.id] == nil, "The first profile chosen fills the window's")
    let folders = f.model.pinnedTabFolders.filter { $0.spaceID == work.id }
    #expect(folders.map(\.title) == ["Docs", "Specs", "Anchored", "Last"])
}

// MARK: - Zen

private let zenSessionSample = """
{"spaces": [
   {"uuid": "{space-work}", "name": "Work", "icon": "💼",
    "theme": {"type": "gradient", "gradientColors": [{"c": [51, 102, 153], "isPrimary": true, "isCustom": true}],
              "opacity": 0.75, "texture": 0.2}},
   {"uuid": "{space-home}", "name": "Home",
    "theme": {"type": "gradient",
              "gradientColors": [{"c": [0, 0, 0], "isPrimary": true, "isCustom": false, "type": "explicit-black-white"}],
              "opacity": 0.9, "texture": 0}}
 ],
 "folders": [
   {"id": "f1", "name": "Docs", "parentId": null, "workspaceId": "{space-work}", "pinned": true, "splitViewGroup": false},
   {"id": "f2", "name": "API", "parentId": "f1", "workspaceId": "{space-work}", "pinned": true, "splitViewGroup": false},
   {"id": "sp1", "name": "", "parentId": "f1", "workspaceId": "{space-work}", "pinned": true, "splitViewGroup": true}
 ],
 "tabs": [
   {"pinned": true, "zenEssential": true, "zenWorkspace": "{space-work}",
    "entries": [{"url": "https://mail.example/", "title": "Mail"}], "index": 1},
   {"pinned": true, "zenEssential": false, "zenWorkspace": "{space-work}", "groupId": "f2", "zenIsEmpty": false,
    "entries": [{"url": "https://docs.example/current", "title": "Current"}], "index": 1,
    "_zenPinnedInitialState": {"entry": {"url": "https://docs.example/", "title": "Docs"}}},
   {"pinned": true, "zenEssential": false, "zenWorkspace": "{space-work}", "groupId": "sp1", "zenIsEmpty": false,
    "entries": [{"url": "https://split.example/", "title": "Split"}], "index": 1},
   {"pinned": true, "zenEssential": false, "zenWorkspace": "{space-work}", "groupId": "f1", "zenIsEmpty": true,
    "entries": [{"url": "about:blank", "title": ""}], "index": 1},
   {"pinned": false, "zenEssential": false, "zenWorkspace": "{space-work}",
    "entries": [{"url": "https://today.example/", "title": "Today"}], "index": 1},
   {"pinned": true, "zenEssential": false, "zenWorkspace": "{space-home}",
    "entries": [{"url": "https://news.example/", "title": "News"}], "index": 1}
 ]}
"""

private func encodeMozLz4(_ payload: Data) -> Data {
    var out = Data("mozLz40\0".utf8)
    var length = UInt32(payload.count).littleEndian
    withUnsafeBytes(of: &length) { out.append(contentsOf: $0) }
    if payload.count < 15 {
        out.append(UInt8(payload.count << 4))
    } else {
        out.append(0xF0)
        var remaining = payload.count - 15
        while remaining >= 255 {
            out.append(255)
            remaining -= 255
        }
        out.append(UInt8(remaining))
    }
    out.append(payload)
    return out
}

@Test func zenSpacesKeepFoldersSplitTabsThemesAndEssentials() throws {
    let home = try SidebarHome()
    defer { home.cleanup() }
    try home.write("""
    [Profile0]
    Name=Default (release)
    IsRelative=1
    Path=Profiles/abc.Default (release)
    """, at: "zen/profiles.ini")
    try home.write("", at: "zen/Profiles/abc.Default (release)/places.sqlite")
    try home.write(
        encodeMozLz4(Data(zenSessionSample.utf8)),
        at: "zen/Profiles/abc.Default (release)/zen-sessions.jsonlz4",
    )

    let sidebar = try BrowserImportedSidebar.load(.zen, locations: home.locations)
    #expect(sidebar.spaces.map(\.title) == ["Work", "Home"])
    #expect(sidebar.spaces[0].icon == BrowserIconImage.name(emoji: "💼"))
    #expect(sidebar.spaces[0].theme?.colors.count == 1)
    #expect(sidebar.spaces[0].profileDirectory == "abc.Default (release)")
    #expect(sidebar.spaces[1].theme == nil)
    #expect(sidebar.spaces[0].pinned == [
        .folder(title: "Docs", icon: nil, children: [
            .folder(title: "API", icon: nil, children: [tab("https://docs.example/", "Docs")]),
            tab("https://split.example/", "Split"),
        ]),
    ])
    #expect(sidebar.spaces[1].pinned == [tab("https://news.example/", "News")])
    #expect(sidebar.favorites == [tab("https://mail.example/", "Mail")])
}

@MainActor @Test func importingZenAddsItsSpacesAndSkipsDuplicates() throws {
    let home = try SidebarHome()
    defer { home.cleanup() }
    try home.write("""
    [Profile0]
    Name=Default (release)
    IsRelative=1
    Path=Profiles/abc.Default (release)
    """, at: "zen/profiles.ini")
    try home.write("", at: "zen/Profiles/abc.Default (release)/places.sqlite")
    try home.write(
        encodeMozLz4(Data(zenSessionSample.utf8)),
        at: "zen/Profiles/abc.Default (release)/zen-sessions.jsonlz4",
    )

    let f = SidebarDragFixture(temporary: ["x"])
    let before = f.model.spaces.count
    let message = f.model.importSidebarFromDisk(of: .zen, locations: home.locations)
    #expect(message == BrowserStrings.sidebarImportResult(spaces: 2, pinnedTabs: 3, folders: 2, favorites: 1))
    #expect(f.model.spaces.count == before + 2)
    #expect(f.model.importSidebarFromDisk(of: .zen, locations: home.locations)
        == BrowserStrings.sidebarImportAlreadyImported(from: "Zen"))
}
