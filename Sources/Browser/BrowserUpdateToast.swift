// BrowserUpdateToast.swift

import Foundation

// MARK: - BrowserUpdateToast

struct BrowserUpdateToast: Identifiable, Equatable {
    enum Action: Equatable {
        case restart
        /// The update couldn't be installed in place, so it is downloaded to install by hand.
        case download(URL)
        /// The app on disk is already another build: start it in place of this one.
        case relaunch
    }

    static let ready = BrowserUpdateToast(
        title: BrowserStrings.updateReadyTitle,
        actionTitle: BrowserStrings.updateRestartAction,
        action: .restart,
    )

    /// The app's bundle was replaced while it runs (`BrowserBundleReplacement`): no new page starts until a
    /// relaunch into the build now on disk.
    static let replaced = BrowserUpdateToast(
        title: BrowserStrings.updateReadyTitle,
        actionTitle: BrowserStrings.updateRestartAction,
        action: .relaunch,
    )

    let id = UUID()
    let title: String
    let actionTitle: String
    let action: Action

    static func failed(download url: URL) -> BrowserUpdateToast {
        BrowserUpdateToast(
            title: BrowserStrings.updateFailedTitle,
            actionTitle: BrowserStrings.updateDownloadAction,
            action: .download(url),
        )
    }
}

// MARK: - BrowserUpdateToastState

/// Sparkle reports a failed install only to its log while updates run in the background,
/// so the toast that offered the restart offers the update's download instead.
struct BrowserUpdateToastState {
    /// Offered when the full archive of the failed update is unknown.
    static let downloadPageURL = URL(string: "https://openarcbrowser.app")!

    private(set) var isBundleReplaced = false

    private var updateToast: BrowserUpdateToast?
    private var fullArchiveURL: URL?

    /// A replaced bundle comes before anything the updater has to say: it needs no install, only a relaunch.
    var toast: BrowserUpdateToast? { isBundleReplaced ? .replaced : updateToast }

    /// Codes from Sparkle's SUErrors.h: extraction errors run from 3000 and installation errors
    /// to 4999. Cancelling the authorization prompt (4007) or postponing it (4008) is no failure.
    static func isInstallationFailure(sparkleErrorCode code: Int) -> Bool {
        (3000..<5000).contains(code) && code != 4007 && code != 4008
    }

    /// A delta has no archive to install by hand, so it keeps the full archive already known.
    mutating func updateDownloaded(fullArchiveURL: URL?) {
        if let fullArchiveURL {
            self.fullArchiveURL = fullArchiveURL
        }
        updateToast = .ready
    }

    /// Returns whether the failure was one of installing a downloaded update.
    @discardableResult mutating func updateFailed(sparkleErrorCode code: Int) -> Bool {
        guard Self.isInstallationFailure(sparkleErrorCode: code) else { return false }
        updateToast = .failed(download: fullArchiveURL ?? Self.downloadPageURL)
        fullArchiveURL = nil
        return true
    }

    mutating func bundleReplaced() {
        isBundleReplaced = true
    }

    mutating func dismiss() {
        updateToast = nil
    }

    mutating func reset() {
        updateToast = nil
        fullArchiveURL = nil
    }
}

// MARK: - BrowserUpdateProgress

enum BrowserUpdateProgress: Equatable {
    case checking, downloading, preparing, ready, installing, noUpdate, complete
    case disabled, waitingForWiFi
    case failed(String)

    var title: String {
        switch self {
        case .disabled: BrowserStrings.updateDisabled
        case .waitingForWiFi: BrowserStrings.updateWaitingForWiFi
        case .checking: BrowserStrings.updateChecking
        case .downloading: BrowserStrings.updateDownloading
        case .preparing: BrowserStrings.updatePreparing
        case .installing: BrowserStrings.updateInstalling
        case .ready: BrowserStrings.updateReadyTitle
        case .noUpdate: BrowserStrings.updateNone
        case .complete: BrowserStrings.updateFinished
        case .failed: BrowserStrings.updateFailedTitle
        }
    }

    var detail: String {
        switch self {
        case .checking, .downloading, .preparing: BrowserStrings.updateContinueDetail
        case .ready: BrowserStrings.updateReadyDetail
        case .failed(let reason): reason
        case .complete, .disabled, .installing, .noUpdate, .waitingForWiFi: ""
        }
    }

    static func finished(error: Error?, ready: Bool, installing: Bool) -> Self {
        if installing { return .installing }
        if let error = error as NSError? {
            if error.domain == "SUSparkleErrorDomain", error.code == 1001 { return .noUpdate }
            return .failed(error.localizedDescription)
        }
        return ready ? .ready : .complete
    }
}
