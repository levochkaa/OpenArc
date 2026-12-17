// BrowserUpdateToast.swift

import Foundation

// MARK: - BrowserUpdateToast

struct BrowserUpdateToast: Identifiable, Equatable {
    enum Action: Equatable {
        case restart
        /// The update couldn't be installed in place, so it is downloaded to install by hand.
        case download(URL)
    }

    static let ready = BrowserUpdateToast(
        title: BrowserStrings.updateReadyTitle,
        actionTitle: BrowserStrings.updateRestartAction,
        action: .restart,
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
    static let downloadPageURL = URL(string: "https://openarc.su")!

    private(set) var toast: BrowserUpdateToast?

    private var fullArchiveURL: URL?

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
        toast = .ready
    }

    /// Returns whether the failure was one of installing a downloaded update.
    @discardableResult mutating func updateFailed(sparkleErrorCode code: Int) -> Bool {
        guard Self.isInstallationFailure(sparkleErrorCode: code) else { return false }
        toast = .failed(download: fullArchiveURL ?? Self.downloadPageURL)
        fullArchiveURL = nil
        return true
    }

    mutating func dismiss() {
        toast = nil
    }

    mutating func reset() {
        toast = nil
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
