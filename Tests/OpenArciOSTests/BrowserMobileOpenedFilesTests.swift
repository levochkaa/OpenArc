// BrowserMobileOpenedFilesTests.swift

import Foundation
import Testing
import UIKit
import WebKit

// MARK: - BrowserMobileOpenedFilesTests

@Suite(.serialized)
@MainActor struct BrowserMobileOpenedFilesTests {
    // MARK: Internal

    @Test func anAddressNamesOneFileOfOneFolder() throws {
        let id = UUID()
        let address = try #require(BrowserMobileOpenedFiles.address(id: id, name: "Отчёт 1 #2?.pdf"))
        let text = address.absoluteString
        #expect(text.hasPrefix("openarc-file://\(id.uuidString.lowercased())/"))
        #expect(BrowserMobileOpenedFiles.name(of: text) == "Отчёт 1 #2?.pdf")
        #expect(BrowserMobileOpenedFiles.name(of: text + "#page=2") == "Отчёт 1 #2?.pdf")
        let root = URL(fileURLWithPath: "/files")
        #expect(BrowserMobileOpenedFiles.fileURL(for: address, in: root)?.path
            == "/files/\(id.uuidString.lowercased())/Отчёт 1 #2?.pdf")
        #expect(BrowserMobileSession.tabURL(text) == address)
        #expect(BrowserMobileSession.allowedURL(text) == nil, "Links and popups never open it")
        #expect(!BrowserMobileOtherAppAddress.matches(address))
        let base = "openarc-file://\(id.uuidString)"
        for wrong in [
            base, base + "/", base + "/..", base + "/a/b.txt", base + "/..%2Fa.txt", base + "/%00.txt",
            "openarc-file://host/a.txt", "file:///a.txt", "https://example.com/a.txt",
        ] {
            #expect(!BrowserMobileOpenedFiles.isAddress(wrong), "\(wrong)")
        }
    }

    @Test func aCopyKeepsTheNameAndGetsAnEndingWhenItHasNone() async throws {
        let files = try TestFiles()
        defer { files.cleanup() }
        let page = try files.source("Page.HTML", "<title>Page</title>")
        let kept = try await BrowserMobileOpenedFiles.take(page, in: files.store)
        #expect(BrowserMobileOpenedFiles.name(of: kept.absoluteString) == "Page.HTML")
        let copy = try #require(BrowserMobileOpenedFiles.fileURL(for: kept, in: files.store))
        #expect(try String(contentsOf: copy, encoding: .utf8) == "<title>Page</title>")
        #expect(FileManager.default.fileExists(atPath: page.path), "A file opened in place stays")

        let log = try files.source("app.log", "line")
        let text = try await BrowserMobileOpenedFiles.take(log, inPlace: false, in: files.store)
        #expect(BrowserMobileOpenedFiles.name(of: text.absoluteString) == "app.log")
        #expect(BrowserMobileOpenedFiles.contentType(of: "app.log") == "text/plain")
        #expect(!FileManager.default.fileExists(atPath: log.path), "The inbox copy goes")

        let named = try await BrowserMobileOpenedFiles.take(page, name: "Saved page", in: files.store)
        #expect(BrowserMobileOpenedFiles.name(of: named.absoluteString) == "Saved page.html")

        let archive = try files.source("a.zip", "PK")
        await #expect(throws: (any Error).self) {
            try await BrowserMobileOpenedFiles.take(archive, in: files.store)
        }
        await #expect(throws: (any Error).self) {
            try await BrowserMobileOpenedFiles.take(files.directory, name: "a.txt", in: files.store)
        }
    }

    @Test func unusedCopiesGoAndNewOnesStay() async throws {
        let files = try TestFiles()
        defer { files.cleanup() }
        let source = try files.source("a.txt", "a")
        let kept = try await BrowserMobileOpenedFiles.take(source, in: files.store)
        let unused = try await BrowserMobileOpenedFiles.take(source, in: files.store)
        let exists = { (url: URL) in
            BrowserMobileOpenedFiles.fileURL(for: url, in: files.store)
                .map { FileManager.default.fileExists(atPath: $0.path) }
        }
        BrowserMobileOpenedFiles.keepOnly([], madeBefore: .distantPast, in: files.store)
        #expect(exists(kept) == true && exists(unused) == true)
        BrowserMobileOpenedFiles.keepOnly([kept.absoluteString], madeBefore: .distantFuture, in: files.store)
        #expect(exists(kept) == true && exists(unused) == false)
        BrowserMobileOpenedFiles.remove(kept.absoluteString, in: files.store)
        #expect(exists(kept) == false)
    }

    @Test func utf8TextSaysSoAndOtherTextDoesNot() {
        let encoding = BrowserMobileOpenedFileLoader.textEncoding
        #expect(encoding(Data("Привет".utf8), "text/plain") == "utf-8")
        #expect(encoding(Data("plain".utf8), "text/html") == nil)
        #expect(encoding(Data([0xCF, 0xF0, 0xE8]), "text/plain") == nil)
        #expect(encoding(Data("Привет".utf8), "application/pdf") == nil)
    }

    @Test func aFileOpensInATabThatStaysOnTheDevice() async throws {
        let f = try MobileTabsFixture()
        defer { f.cleanup() }
        let files = try TestFiles()
        defer { files.cleanup() }
        let scene = f.workspace("scene")
        let workspace = scene.workspace
        let source = try files.source("Notes.txt", "notes")

        // Handed over while the window still restores its tabs.
        async let opening: Void = workspace.openFileFromAnotherApp(source, inPlace: true)
        await workspace.restore()
        await opening
        let tab = try #require(workspace.selectedTab)
        #expect(tab.fileName == "Notes.txt" && tab.title == "Notes.txt" && tab.state.error == nil)
        #expect(workspace.openedLinkCount == 1 && !workspace.isOpeningLink)
        #expect(workspace.tabs.count == 1, "It takes the blank tab's place")
        #expect(BrowserMobilePhoneViewController.displayAddress(tab.urlString) == "Notes.txt")
        #expect(workspace.pinTab(id: tab.id) == nil)
        #expect(BrowserMobilePhoneSettingsViewController.exportedURLs(workspace.tabs) == nil)

        workspace.duplicateTab(id: tab.id)
        #expect(workspace.tabs.count == 2 && workspace.selectedTab?.fileName == "Notes.txt")
        f.document.flushMobileTabSync()
        #expect(try f.queuedOperations().isEmpty, "A file never syncs")

        let copy = try #require(BrowserMobileOpenedFiles.url(tab.urlString)
            .flatMap { BrowserMobileOpenedFiles.fileURL(for: $0) })
        let duplicate = try #require(workspace.selectedTabID)
        let archives = try [tab.id, duplicate].map { try #require(workspace.closeTab(id: $0)) }
        await f.document.removeUnusedFiles(madeBefore: .distantFuture)
        #expect(FileManager.default.fileExists(atPath: copy.path), "The archive still leads to it")
        #expect(await f.document.deleteArchivedTab(id: archives[0]))
        #expect(FileManager.default.fileExists(atPath: copy.path))
        #expect(await f.document.deleteArchivedTab(id: archives[1]))
        #expect(!FileManager.default.fileExists(atPath: copy.path), "Nothing leads to it anymore")

        try await workspace.openFileFromAnotherApp(files.source("a.zip", "PK"), inPlace: true)
        #expect(workspace.openedFileFailureCount == 1 && workspace.openedLinkCount == 1)
        #expect(await workspace.shutdown())
    }

    @Test func aPrivateFileGoesWithItsTab() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let files = try TestFiles()
        defer { files.cleanup() }
        let workspace = f.workspace("scene").workspace
        await workspace.restore()
        let url = try await BrowserMobileOpenedFiles.take(files.source("a.txt", "a"))
        workspace.openFile(url, isPrivate: true)
        let tab = try #require(workspace.selectedTab)
        #expect(tab.isPrivate && tab.title == "a.txt")
        let copy = try #require(BrowserMobileOpenedFiles.fileURL(for: url))
        #expect(FileManager.default.fileExists(atPath: copy.path))
        workspace.closeTab(id: tab.id)
        #expect(!FileManager.default.fileExists(atPath: copy.path))
        #expect(await workspace.shutdown())
    }

    @Test func webKitShowsAFileAndKeepsOthersFromIt() async throws {
        let files = try TestFiles()
        defer { files.cleanup() }
        let secret = try await BrowserMobileOpenedFiles.take(files.source("secret.txt", "Секрет"), in: files.store)
        let page = try await BrowserMobileOpenedFiles.take(files.source("page.html", """
        <title>Страница</title><p id=t>Текст</p><script>
        fetch('\(secret.absoluteString)').then(r => r.text()).then(t => window.read = t, () => window.read = 'refused')
        </script>
        """), in: files.store)
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.setURLSchemeHandler(
            BrowserMobileOpenedFileLoader(directory: files.store), forURLScheme: BrowserMobileOpenedFiles.scheme,
        )
        let webView = WKWebView(frame: CGRect(x: 0, y: 0, width: 320, height: 480), configuration: configuration)
        webView.load(URLRequest(url: page))
        try await wait { try await webView.evaluateJavaScript("window.read") as? String == "refused" }
        #expect(webView.title == "Страница" && webView.url == page)
        webView.load(URLRequest(url: secret))
        try await wait { try await webView.evaluateJavaScript("document.body.innerText") as? String == "Секрет" }

        webView.loadHTMLString(
            "<iframe src='\(secret.absoluteString)' onload='window.done = 1'></iframe>",
            baseURL: nil,
        )
        try await wait {
            try await webView.evaluateJavaScript("document.querySelectorAll('iframe').length") as? Int == 1
        }
        let text = try? await webView.evaluateJavaScript(
            "document.querySelector('iframe').contentDocument?.body?.innerText ?? ''",
        ) as? String
        #expect(text != "Секрет")
    }

    // MARK: Private

    private func wait(_ condition: () async throws -> Bool) async throws {
        for _ in 0..<200 {
            if await (try? condition()) == true { return }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        Issue.record("Timed out")
    }
}

// MARK: - TestFiles

private struct TestFiles {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent("OpenedFiles-\(UUID())")

    var store: URL { directory.appendingPathComponent("store") }

    init() throws { try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true) }

    func source(_ name: String, _ text: String) throws -> URL {
        let url = directory.appendingPathComponent(name)
        try Data(text.utf8).write(to: url)
        return url
    }

    func cleanup() { try? FileManager.default.removeItem(at: directory) }
}
