// BrowserMobileAdultListTests.swift

import Foundation
import Testing
import UIKit

// MARK: - BrowserMobileAdultListTests

/// "Open Adult Sites Privately" from the first link of a launch on.
@Suite(.serialized)
@MainActor struct BrowserMobileAdultListTests {
    // MARK: Internal

    @Test func aLinkThatStartsTheAppWaitsForTheSavedList() async throws {
        let f = try AdultListFixture()
        defer { f.cleanup() }
        try f.save(to: f.directory)
        let profile = try MobileTabsFixture()
        defer { profile.cleanup() }
        let (workspace, _) = profile.workspace("scene")
        workspace.privacy = f.privacy
        await workspace.restore()
        f.privacy.start(f.defaults)
        #expect(f.privacy.isReadingAdultList)
        try workspace.openLinkFromAnotherApp(#require(URL(string: "https://www.adult.example/page")))
        #expect(workspace.isOpeningLink)
        #expect(!workspace.tabs.contains { $0.urlString.contains("adult") }, "Not opened before the list says how")
        try await until { !workspace.isOpeningLink }
        let tab = try #require(workspace.selectedTab)
        #expect(tab.isPrivate && tab.urlString == "https://www.adult.example/page")
        #expect(!profile.document.mobileTabs.contains { $0.record.urlString.contains("adult") })
        #expect(try !profile.queuedOperations().contains { String(describing: $0).contains("adult") })

        try workspace.openLinkFromAnotherApp(#require(URL(string: "https://regular.example/page")))
        #expect(workspace.selectedTab?.isPrivate == false)
        #expect(workspace.selectedTab?.urlString == "https://regular.example/page")
        #expect(await workspace.shutdown())
    }

    @Test func typedAddressesWaitForTheSavedListToo() async throws {
        let f = try AdultListFixture()
        defer { f.cleanup() }
        try f.save(to: f.directory)
        let profile = try MobileTabsFixture()
        defer { profile.cleanup() }
        let (workspace, _) = profile.workspace("scene")
        workspace.privacy = f.privacy
        await workspace.restore()
        f.privacy.start(f.defaults)
        workspace.submitInNewTab("https://adult.example/typed")
        #expect(!workspace.tabs.contains { $0.urlString.contains("adult") })
        try await until { workspace.selectedTab?.urlString == "https://adult.example/typed" }
        #expect(workspace.selectedTab?.isPrivate == true)
        #expect(await workspace.shutdown())
    }

    @Test func theListMovesOutOfCachesAndStaysOutOfBackups() async throws {
        let f = try AdultListFixture()
        defer { f.cleanup() }
        try f.save(to: f.caches)
        f.privacy.start(f.defaults)
        try await until { !f.privacy.isReadingAdultList }
        #expect(try f.privacy.shouldOpenPrivately(#require(URL(string: "https://adult.example/"))))
        #expect(!FileManager.default.fileExists(atPath: f.file(in: f.caches).path))
        let values = try f.file(in: f.directory).resourceValues(forKeys: [.isExcludedFromBackupKey])
        #expect(values.isExcludedFromBackup == true)
    }

    @Test func aListThatWasNeverDownloadedHoldsNothingBack() async throws {
        let f = try AdultListFixture()
        defer { f.cleanup() }
        f.privacy.start(f.defaults)
        var ran = false
        f.privacy.whenAdultListIsRead { ran = true }
        try await until { ran }
        #expect(!f.privacy.isReadingAdultList)
        f.privacy.whenAdultListIsRead { ran = false }
        #expect(!ran, "With nothing to read it runs at once")
    }

    @Test func aDownloadedListIsSavedForTheNextLaunch() async throws {
        let f = try AdultListFixture(downloads: true)
        defer { f.cleanup() }
        f.privacy.start(f.defaults)
        try await until { !f.privacy.loading(.adult) }
        let saved = f.file(in: f.directory)
        #expect(try String(contentsOf: saved, encoding: .utf8) == AdultListFixture.list)
        #expect(try saved.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true)
        #expect(!FileManager.default.fileExists(atPath: f.file(in: f.caches).path))
    }

    @Test func turningTheSettingOffLetsWaitingLinksGo() throws {
        let f = try AdultListFixture()
        defer { f.cleanup() }
        try f.save(to: f.directory)
        f.privacy.start(f.defaults)
        var ran = false
        f.privacy.whenAdultListIsRead { ran = true }
        #expect(!ran)
        f.privacy.set(.adult, on: false, defaults: f.defaults)
        #expect(ran && !f.privacy.isReadingAdultList)
        #expect(try !f.privacy.shouldOpenPrivately(#require(URL(string: "https://adult.example/"))))
    }

    // MARK: Private

    private func until(_ condition: () -> Bool) async throws {
        for _ in 0..<1000 where !condition() {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(condition())
    }
}

// MARK: - AdultListFixture

@MainActor private final class AdultListFixture {
    /// Long enough to pass for a download.
    static let list = "0.0.0.0 0.0.0.0\n0.0.0.0 adult.example\n"
        + (0..<60).map { "0.0.0.0 adult\($0).example\n" }.joined()

    let root = FileManager.default.temporaryDirectory.appendingPathComponent("AdultList-\(UUID())")
    let directory: URL
    let caches: URL
    let defaults: UserDefaults
    let privacy: BrowserMobilePrivacy

    private let suite = "AdultList." + UUID().uuidString

    init(downloads: Bool = false) throws {
        self.directory = root.appendingPathComponent("Support")
        self.caches = root.appendingPathComponent("Caches")
        self.defaults = try #require(UserDefaults(suiteName: suite))
        defaults.set(false, forKey: BrowserMobileFilter.annoyances.key)
        defaults.set(true, forKey: BrowserMobileFilter.adult.key)
        self.privacy = BrowserMobilePrivacy(directory: directory, cachesDirectory: caches) { request in
            guard downloads else { throw URLError(.notConnectedToInternet) }
            let response = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (Data(Self.list.utf8), response)
        }
    }

    func file(in directory: URL) -> URL { directory.appendingPathComponent("openarc-private-domains.txt") }

    func save(to directory: URL) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try Data(Self.list.utf8).write(to: file(in: directory))
    }

    func cleanup() {
        privacy.set(.adult, on: false, defaults: defaults)
        defaults.removePersistentDomain(forName: suite)
        try? FileManager.default.removeItem(at: root)
    }
}
