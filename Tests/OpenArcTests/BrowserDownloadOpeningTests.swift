// BrowserDownloadOpeningTests.swift

import AppKit
import Testing

@Suite(.serialized)
@MainActor struct BrowserDownloadOpeningTests {
    // MARK: Internal

    @Test func mediaPicturesAndPDFsOpenInTheViewerAndTheRestInTheirApp() {
        func kind(_ name: String, _ engine: CoreFileViewerEngine) -> CoreFileViewerKind? {
            BrowserDownloadOpening.viewerKind(of: URL(fileURLWithPath: "/tmp/\(name)"), engine: engine)
        }
        #expect(kind("ScreenRecording.MP4", .chromium) == .video)
        #expect(kind("song.m4a", .chromium) == .audio)
        #expect(kind("photo.png", .chromium) == .image)
        #expect(kind("paper.pdf", .chromium) == .pdf)
        #expect(kind("photo.heic", .webKit) == .image)
        #expect(kind("movie.mov", .webKit) == .video)
        for name in ["Installer.dmg", "archive.zip", "Tool.app", "notes.txt", "page.html", "logo.svg"] {
            #expect(kind(name, .chromium) == nil, "\(name) opens in its app")
            #expect(kind(name, .webKit) == nil, "\(name) opens in its app")
        }
        #expect(kind("clip.mp4", .ladybird) == nil, "Ladybird shows none of them: the app opens them")
    }

    @Test func theViewersArrowsGoThroughTheFilesItShows() {
        let files = ["a.zip", "b.mp4", "c.dmg", "d.png"].map { URL(fileURLWithPath: "/tmp/\($0)") }
        let shown = BrowserDownloadOpening.viewerFiles(files, selecting: files[3], engine: .chromium)
        #expect(shown.files == [files[1], files[3]])
        #expect(shown.index == 1)
        let alone = URL(fileURLWithPath: "/tmp/e.webm")
        let added = BrowserDownloadOpening.viewerFiles(files, selecting: alone, engine: .chromium)
        #expect(added.files.last == alone)
        #expect(added.index == 2)
    }

    @Test func onlyAPlainSpacePreviews() {
        #expect(BrowserDownloadSpacePreview.isPreviewKey(keyCode: 49, modifiers: []))
        #expect(BrowserDownloadSpacePreview.isPreviewKey(keyCode: 49, modifiers: [.capsLock]))
        #expect(!BrowserDownloadSpacePreview.isPreviewKey(keyCode: 49, modifiers: [.shift]))
        #expect(!BrowserDownloadSpacePreview.isPreviewKey(keyCode: 49, modifiers: [.command]))
        #expect(!BrowserDownloadSpacePreview.isPreviewKey(keyCode: 36, modifiers: []))
    }

    @Test func spacePreviewsTheRowUnderThePointerUntilItLeaves() throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let first = folder.appendingPathComponent("a.zip")
        let second = folder.appendingPathComponent("b.dmg")
        let preview = BrowserDownloadSpacePreview.shared
        let row = NSView()
        let other = NSView()
        preview.hover(first, among: [first, second], row: row, hovered: true)
        #expect(preview.url == first)
        preview.hover(second, among: [first, second], row: other, hovered: true)
        #expect(preview.url == second, "The row the pointer came onto takes Space")
        preview.hover(first, among: [first, second], row: row, hovered: false)
        #expect(preview.url == second, "Leaving a row it already left changes nothing")
        preview.hover(second, among: [first, second], row: other, hovered: false)
        #expect(preview.url == nil)
        preview.hover(first, among: [first], row: row, hovered: true)
        #expect(!preview.previewArmed(), "A row out of any window previews nothing")
        #expect(preview.url == nil)
    }

    @Test func aLibraryDownloadRowArmsSpaceWhileHovered() throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("archive.zip")
        try Data("x".utf8).write(to: file)
        var content = BrowserLibraryRowContent(
            title: "archive.zip",
            detail: "Zip Archive",
            faviconPageURL: nil,
            fileIcon: nil,
            progress: nil,
            onOpen: {},
            menu: { BrowserNativeMenus.menu() },
        )
        content.isDownload = true
        content.fileURL = file
        content.downloadFiles = [file]
        let row = BrowserLibraryRow(content: content)
        row.frame = NSRect(x: 0, y: 0, width: 400, height: 42)
        try row.mouseEntered(with: enterExit(.mouseEntered))
        #expect(BrowserDownloadSpacePreview.shared.url == file)
        try row.mouseExited(with: enterExit(.mouseExited))
        #expect(BrowserDownloadSpacePreview.shared.url == nil)
    }

    // MARK: Private

    private func temporaryFolder() throws -> URL {
        let url = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("openarc-download-opening-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private func enterExit(_ type: NSEvent.EventType) throws -> NSEvent {
        try #require(NSEvent.enterExitEvent(
            with: type,
            location: .zero,
            modifierFlags: [],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            eventNumber: 0,
            trackingNumber: 0,
            userData: nil,
        ))
    }
}
