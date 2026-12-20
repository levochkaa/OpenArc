// BrowserUpdateFailureTests.swift

import Foundation
import Testing

// MARK: - BrowserUpdateFailureTests

struct BrowserUpdateFailureTests {
    private static let archive = URL(string: "https://api.openarcbrowser.app/downloads/OpenArc-0.3.1-4.zip")!

    @Test func theRunningUpdaterPicksUpFeedChangesFromDesktopSettings() throws {
        let suite = "UpdateSettings.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let store = BrowserUserPreferencesStore(userDefaults: defaults)
        defaults.set("beta", forKey: "browser.settings.updateChannel")
        defaults.set("webkit", forKey: "browser.settings.updateEdition")
        store.reloadUpdateFeed()
        #expect(store.updateChannel == .beta)
        #expect(store.updateEdition == .webkit)
        defaults.set("stable", forKey: "browser.settings.updateChannel")
        defaults.set("cef", forKey: "browser.settings.updateEdition")
        store.reloadUpdateFeed()
        #expect(store.updateChannel == .stable)
        #expect(store.updateEdition == .chrome)
    }

    @Test func aBackgroundCheckReportsItsActualResult() {
        let none = NSError(domain: "SUSparkleErrorDomain", code: 1001)
        let failure = NSError(domain: NSURLErrorDomain, code: -1001)
        #expect(BrowserUpdateProgress.finished(error: none, ready: false, installing: false) == .noUpdate)
        #expect(BrowserUpdateProgress
            .finished(error: failure, ready: false, installing: false) == .failed(failure.localizedDescription))
        #expect(BrowserUpdateProgress.finished(error: nil, ready: true, installing: false) == .ready)
        #expect(BrowserUpdateProgress.finished(error: nil, ready: true, installing: true) == .installing)
        #expect(BrowserUpdateProgress.finished(error: nil, ready: false, installing: false) == .complete)
    }

    @Test func onlyErrorsInstallingADownloadedUpdateCount() {
        // Extraction, signature, validation, installation and installer-connection errors.
        for code in [3000, 3001, 3002, 4000, 4005, 4010, 4012] {
            #expect(BrowserUpdateToastState.isInstallationFailure(sparkleErrorCode: code))
        }
        // No update, appcast and download errors, a cancelled or postponed authorization, API misuse.
        for code in [1001, 1002, 2001, 4007, 4008, 5000] {
            #expect(!BrowserUpdateToastState.isInstallationFailure(sparkleErrorCode: code))
        }
    }

    @Test func aFailedInstallOffersTheFullArchiveForDownload() {
        var state = BrowserUpdateToastState()
        state.updateDownloaded(fullArchiveURL: Self.archive)
        #expect(state.toast?.action == .restart)

        let reported = state.updateFailed(sparkleErrorCode: 4005)
        #expect(reported)
        #expect(state.toast?.title == BrowserStrings.updateFailedTitle)
        #expect(state.toast?.action == .download(Self.archive))
    }

    @Test func aDeltaKeepsTheFullArchiveAndAnUnknownArchiveFallsBackToTheWebsite() {
        var state = BrowserUpdateToastState()
        state.updateDownloaded(fullArchiveURL: Self.archive)
        state.updateDownloaded(fullArchiveURL: nil)
        state.updateFailed(sparkleErrorCode: 3000)
        #expect(state.toast?.action == .download(Self.archive))

        var fresh = BrowserUpdateToastState()
        fresh.updateFailed(sparkleErrorCode: 4005)
        #expect(fresh.toast?.action == .download(BrowserUpdateToastState.downloadPageURL))
    }

    @Test func aCheckThatFindsNothingLeavesTheToastAlone() {
        var state = BrowserUpdateToastState()
        let noUpdate = state.updateFailed(sparkleErrorCode: 1001)
        #expect(!noUpdate)
        #expect(state.toast == nil)

        state.updateDownloaded(fullArchiveURL: Self.archive)
        let cancelled = state.updateFailed(sparkleErrorCode: 4007)
        #expect(!cancelled)
        #expect(state.toast?.action == .restart)
    }
}

// MARK: - BrowserIdleInstallTests

struct BrowserIdleInstallTests {
    @Test func idleInstallWaitsForDownloadsAndMediaAcrossTheCoreBridge() {
        var state = CoreIdleInstallState(updateReady: true, idleSeconds: 59, mediaActive: false, downloadsActive: false)
        #expect(!coreIdleInstallDue(state: state))
        state.idleSeconds = 60
        #expect(coreIdleInstallDue(state: state))
        state.downloadsActive = true
        #expect(!coreIdleInstallDue(state: state))
        state.downloadsActive = false
        state.mediaActive = true
        #expect(!coreIdleInstallDue(state: state))
    }
}
