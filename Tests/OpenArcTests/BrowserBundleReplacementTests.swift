// BrowserBundleReplacementTests.swift

import AppKit
import Foundation
import Testing

// MARK: - BrowserBundleReplacementTests

/// The app replaced on disk under the running process: the engine's version folder is gone, so no new page starts
/// until a relaunch, which the update toast and the crash page offer.
@Suite(.serialized)
@MainActor struct BrowserBundleReplacementTests {
    private final class FakeBundle {
        let root: URL
        let versions: URL

        init(version: String = "160.0.8195.45") throws {
            self.root = FileManager.default
                .temporaryDirectory
                .appendingPathComponent("OpenArcBundleReplacement-\(UUID().uuidString).app", isDirectory: true)
            self.versions = root.appendingPathComponent(
                "Contents/Frameworks/\(BrowserEngineChoice.frameworkName).framework/Versions",
                isDirectory: true,
            )
            try FileManager.default.createDirectory(
                at: versions.appendingPathComponent("\(version)/Helpers", isDirectory: true),
                withIntermediateDirectories: true,
            )
        }

        deinit { try? FileManager.default.removeItem(at: root) }
    }

    @Test func theEnginesVersionFolderIsTheOneItsHelpersStartFrom() throws {
        let bundle = try FakeBundle()
        let folder = try #require(BrowserBundleReplacement.engineVersionFolder(bundlePath: bundle.root.path))
        #expect(folder.standardizedFileURL == bundle.versions
            .appendingPathComponent("160.0.8195.45")
            .standardizedFileURL)
        let empty = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        #expect(BrowserBundleReplacement.engineVersionFolder(bundlePath: empty.path) == nil)
    }

    @Test func aBundleWithItsHelpersInPlaceIsNotReplaced() throws {
        let bundle = try FakeBundle()
        let replacement = BrowserBundleReplacement(
            versionFolder: BrowserBundleReplacement.engineVersionFolder(bundlePath: bundle.root.path),
        )
        var reports = 0
        replacement.onReplaced = { reports += 1 }
        #expect(!replacement.check())
        #expect(!replacement.isReplaced && reports == 0)
        // A bundle without the engine has nothing to lose.
        #expect(!BrowserBundleReplacement(versionFolder: nil).check())
    }

    /// A newer build copied over the app brings another version folder; the one the process runs from is gone.
    @Test func anotherVersionInItsPlaceIsReportedOnce() throws {
        let bundle = try FakeBundle()
        let replacement = BrowserBundleReplacement(
            versionFolder: BrowserBundleReplacement.engineVersionFolder(bundlePath: bundle.root.path),
        )
        var reports = 0
        replacement.onReplaced = { reports += 1 }
        try FileManager.default.removeItem(at: bundle.versions.appendingPathComponent("160.0.8195.45"))
        try FileManager.default.createDirectory(
            at: bundle.versions.appendingPathComponent("161.0.1.2/Helpers", isDirectory: true),
            withIntermediateDirectories: true,
        )
        #expect(replacement.check())
        #expect(replacement.isReplaced && reports == 1)
        #expect(replacement.check(), "It stays replaced")
        #expect(reports == 1)
    }

    @Test func theWatchReportsTheFolderGoingAwayWithoutACheck() async throws {
        let bundle = try FakeBundle()
        let replacement = BrowserBundleReplacement(
            versionFolder: BrowserBundleReplacement.engineVersionFolder(bundlePath: bundle.root.path),
        )
        replacement.start()
        try FileManager.default.moveItem(
            at: bundle.versions.appendingPathComponent("160.0.8195.45"),
            to: bundle.versions.appendingPathComponent("160.0.8195.45.old"),
        )
        try await waitUntil { replacement.isReplaced }
    }

    @Test func aReplacedBundlesToastRelaunchesAndOutlastsTheUpdaters() {
        var state = BrowserUpdateToastState()
        #expect(state.toast == nil)
        state.updateDownloaded(fullArchiveURL: nil)
        #expect(state.toast?.action == .restart)
        state.bundleReplaced()
        #expect(state.toast == .replaced)
        #expect(state.toast?.action == .relaunch)
        #expect(state.toast?.title == BrowserStrings.updateReadyTitle)
        #expect(state.toast?.actionTitle == BrowserStrings.updateRestartAction)
        state.dismiss()
        state.reset()
        #expect(state.toast == .replaced, "Only the relaunch ends it")
    }

    @Test func theCrashPageOffersTheRelaunchInPlaceOfItsErrorCode() throws {
        let page = BrowserSadTabView(frame: NSRect(x: 0, y: 0, width: 600, height: 400))
        page.update(errorCode: 7)
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        let code = try #require(descendants(page).compactMap { $0 as? NSTextField }.first)
        let message = try #require(descendants(page).compactMap { $0 as? NSTextView }.first)
        #expect(!code.isHidden && !page.offersRelaunch)
        page.update(errorCode: 7, bundleReplaced: true)
        #expect(page.offersRelaunch)
        #expect(code.isHidden, "No error code beside the offer")
        #expect(page.accessibilityLabel() == BrowserStrings.updateReadyTitle + "\n" + BrowserStrings
            .updateReadyDetail)
        var hasLink = false
        message.textStorage?.enumerateAttribute(.link, in: NSRange(location: 0, length: message.string.count)) {
            value, _, _ in
            if value != nil { hasLink = true }
        }
        #expect(!hasLink, "Reload would fail the same way")
    }

    private func waitUntil(_ predicate: () -> Bool) async throws {
        for _ in 0..<200 where !predicate() {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(predicate())
    }
}
