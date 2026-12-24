// BrowserMobilePageTracesTests.swift

import Foundation
import Testing
import UIKit

// MARK: - BrowserMobilePageTracesTests

/// What the app itself keeps of the sites: their icons and the tabs' pictures.
@Suite(.serialized)
@MainActor struct BrowserMobilePageTracesTests {
    // MARK: Internal

    @Test func clearingIconsKeepsOnlyThoseOfOpenPages() throws {
        let f = try TracesFixture()
        defer { f.cleanup() }
        try f.saveIcon("open.example")
        try f.saveIcon("closed.example")
        #expect(f.favicons.icon(forPage: "https://closed.example/") != nil)
        f.favicons.clear(keepingPages: ["https://www.open.example/page", "about:blank"])
        #expect(f.iconFiles == ["open.example.png"])
        #expect(f.favicons.icon(forPage: "https://closed.example/") == nil)
        #expect(f.favicons.icon(forPage: "https://open.example/") != nil)
    }

    @Test func anIconThatArrivesAfterClearingIsNotSaved() async throws {
        let f = try TracesFixture()
        defer { f.cleanup() }
        let source = f.directory.appendingPathComponent("source.png")
        try f.picture.pngData()?.write(to: source)
        f.favicons.load(forPage: "https://closed.example/", candidates: [source], fromPage: true)
        f.favicons.load(forPage: "https://open.example/", candidates: [source], fromPage: true)
        f.favicons.clear(keepingPages: ["https://open.example/"])
        #expect(await tracesEventually { f.iconFiles == ["open.example.png"] })
        try await Task.sleep(for: .milliseconds(200))
        #expect(f.iconFiles == ["open.example.png"])
        #expect(f.favicons.needsIcon(forPage: "https://closed.example/", fromPage: true), "It can load again")
    }

    @Test func aPictureStillBeingWrittenGoesWithItsTab() async throws {
        let f = try TracesFixture()
        defer { f.cleanup() }
        for index in 0..<20 {
            f.thumbnails.store(f.picture, for: "tab-\(index)")
            f.thumbnails.remove("tab-\(index)")
        }
        f.thumbnails.store(f.picture, for: "kept")
        f.thumbnails.store(f.picture, for: "private", persist: false)
        await f.thumbnails.waitForDisk()
        #expect(f.pictureFiles.count == 1)
        #expect(f.thumbnails.image(for: "tab-0") == nil && f.thumbnails.image(for: "kept") != nil)
    }

    @Test func aPrivatePictureStaysWhenTheCacheIsFullAndNeverReachesTheDisk() async throws {
        let f = try TracesFixture()
        defer { f.cleanup() }
        let thumbnails = BrowserMobileTabThumbnails(directory: f.pictures, cacheLimit: 1)
        for index in 0..<3 {
            thumbnails.store(f.picture, for: "private-\(index)", persist: false)
        }
        #expect(thumbnails.image(for: "private-0") != nil)
        await thumbnails.waitForDisk()
        await Task.yield()
        #expect((0..<3).allSatisfy { thumbnails.image(for: "private-\($0)") != nil })
        #expect(f.pictureFiles.isEmpty)
        thumbnails.remove("private-0")
        #expect(thumbnails.image(for: "private-0") == nil)
    }

    @Test func aTabsPictureGoesWhicheverWayTheTabLeaves() async throws {
        let f = try TracesFixture()
        defer { f.cleanup() }
        let profile = try MobileTabsFixture()
        defer { profile.cleanup() }
        let (workspace, engine) = profile.workspace("scene")
        workspace.thumbnails = f.thumbnails
        workspace.favicons = f.favicons
        // Left by a tab that closed while the app could not delete it.
        f.thumbnails.store(f.picture, for: "orphan")
        await workspace.restore()
        await f.thumbnails.waitForDisk()
        #expect(f.pictureFiles.isEmpty)

        var ids = [String]()
        for path in ["closed", "by-page", "elsewhere", "open"] {
            workspace.submitInNewTab("https://\(path).example/")
            let id = try #require(workspace.selectedTabID)
            ids.append(id)
            f.thumbnails.store(f.picture, for: id)
            try f.saveIcon("\(path).example")
        }
        await f.thumbnails.waitForDisk()
        #expect(f.pictureFiles.count == 4)
        workspace.closeTab(id: ids[0])
        let byPage = try #require(workspace.tabs.first { $0.id == ids[1] })
        engine.onEvent?(.closed(id: byPage.runtimeID))
        _ = profile.document.closeMobileTab(id: ids[2])
        await f.thumbnails.waitForDisk()
        #expect(workspace.tabs.contains { $0.id == ids[3] })
        #expect(f.pictureFiles.count == 1)

        f.thumbnails.store(f.picture, for: "orphan")
        await workspace.clearPageTraces()
        #expect(f.pictureFiles.count == 1)
        #expect(f.iconFiles == ["open.example.png"])
        #expect(await workspace.shutdown())
    }
}

// MARK: - TracesFixture

@MainActor private final class TracesFixture {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent("PageTraces-\(UUID())")
    let favicons: BrowserMobileFavicons
    let thumbnails: BrowserMobileTabThumbnails
    let picture = UIGraphicsImageRenderer(size: CGSize(width: 20, height: 20)).image { context in
        UIColor.systemRed.setFill()
        context.fill(CGRect(x: 0, y: 0, width: 20, height: 20))
    }

    private let icons: URL
    let pictures: URL

    var iconFiles: [String] { files(icons) }
    var pictureFiles: [String] { files(pictures) }

    init() throws {
        self.icons = directory.appendingPathComponent("Favicons")
        self.pictures = directory.appendingPathComponent("TabThumbnails")
        self.favicons = BrowserMobileFavicons(directory: icons)
        self.thumbnails = BrowserMobileTabThumbnails(directory: pictures)
        try FileManager.default.createDirectory(at: icons, withIntermediateDirectories: true)
    }

    func saveIcon(_ host: String) throws {
        try #require(picture.pngData()).write(to: icons.appendingPathComponent(host + ".png"))
    }

    func cleanup() { try? FileManager.default.removeItem(at: directory) }

    private func files(_ url: URL) -> [String] {
        ((try? FileManager.default.contentsOfDirectory(atPath: url.path)) ?? []).sorted()
    }
}

@MainActor private func tracesEventually(_ condition: () -> Bool) async -> Bool {
    for _ in 0..<500 where !condition() {
        try? await Task.sleep(for: .milliseconds(10))
    }
    return condition()
}
