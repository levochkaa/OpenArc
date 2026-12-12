// BrowserUpdateController.swift

import AppKit
import Combine
import Foundation
import Network
import Sparkle

// MARK: - BrowserUpdateController

@MainActor final class BrowserUpdateController: NSObject, ObservableObject {
    // MARK: Internal

    /// Sparkle is quitting the app to put the update in place; nothing should ask to stay.
    private(set) var isInstallingUpdate = false

    // MARK: Private

    private let preferencesStore: BrowserUserPreferencesStore
    private let pathQueue = DispatchQueue(label: "com.levochkaa.OpenArc.update-network-path")
    private var updaterController: SPUStandardUpdaterController?
    private var pathMonitor: NWPathMonitor?
    private var cancellables = Set<AnyCancellable>()
    private var hasStarted = false
    private var hasAppliedAutomaticUpdatePolicy = false
    private var isWiFiAvailable = false
    private var isAutomaticUpdatePolicyActive = false
    private var immediateInstallHandler: (() -> Void)?
    @Published private var toastState = BrowserUpdateToastState()

    var toast: BrowserUpdateToast? { toastState.toast }

    var automaticUpdatesEnabled: Bool {
        get { preferencesStore.automaticUpdatesEnabled }
        set { preferencesStore.automaticUpdatesEnabled = newValue }
    }

    var canCheckForUpdates: Bool {
        updaterController?.updater.canCheckForUpdates ?? false
    }

    /// Only the server can serve a second channel.
    private var updateChannel: BrowserUpdateChannel {
        BrowserHostedService.isEnabled ? preferencesStore.updateChannel : .stable
    }

    /// Like the channel, only the server serves another edition, and only one this Mac runs.
    private var updateEdition: BrowserEdition {
        let chosen = preferencesStore.updateEdition
        return BrowserHostedService.isEnabled && chosen.runsHere ? chosen : .current
    }

    private var configuredFeedURL: URL? {
        guard
            let feedURLString = Bundle.main.object(forInfoDictionaryKey: "SUFeedURL") as? String,
            let feedURL = URL(string: feedURLString),
            ["http", "https"].contains(feedURL.scheme?.lowercased() ?? "")
        else {
            return nil
        }

        return feedURL
    }

    private var selectedFeedURLString: String? {
        guard let configuredFeedURL else {
            return nil
        }

        return BrowserUpdateFeed.url(
            configured: configuredFeedURL,
            channel: updateChannel,
            edition: updateEdition,
            installed: BrowserEdition.current,
        )?.absoluteString
    }

    private var isSparkleConfigured: Bool {
        guard
            let selectedFeedURLString,
            let feedURL = URL(string: selectedFeedURLString),
            ["http", "https"].contains(feedURL.scheme?.lowercased() ?? ""),
            let publicKey = Bundle.main.object(forInfoDictionaryKey: "SUPublicEDKey") as? String
        else {
            return false
        }

        return !publicKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !publicKey.contains("$(")
    }

    init(preferencesStore: BrowserUserPreferencesStore) {
        self.preferencesStore = preferencesStore
        super.init()
        self.updaterController = SPUStandardUpdaterController(
            startingUpdater: false,
            updaterDelegate: self,
            userDriverDelegate: nil,
        )
    }

    deinit {
        pathMonitor?.cancel()
    }

    func start() {
        guard !hasStarted else {
            return
        }

        guard isSparkleConfigured else {
            NSLog("OpenArc updates disabled: missing Sparkle feed URL or public EdDSA key.")
            return
        }

        hasStarted = true
        startNetworkPathMonitor()
        observePreferences()
        applyAutomaticUpdatePolicy()

        do {
            try updaterController?.updater.start()
        } catch {
            NSLog("OpenArc updates disabled: \(error.localizedDescription)")
        }
        // After the feed's first observation, which clears the toast.
        showParityToast()
    }

    func checkForUpdates(_ sender: Any?) {
        updaterController?.checkForUpdates(sender)
    }

    func performToastAction() {
        guard let toast else { return }
        toastState.dismiss()
        switch toast.action {
        case .restart:
            guard let immediateInstallHandler else {
                updaterController?.checkForUpdates(nil)
                return
            }
            immediateInstallHandler()
        case .download(let url):
            NSWorkspace.shared.open(url)
        }
    }

    private func startNetworkPathMonitor() {
        guard pathMonitor == nil else {
            return
        }

        let monitor = NWPathMonitor()
        monitor.pathUpdateHandler = { [weak self] path in
            DispatchQueue.main.async {
                self?.handleNetworkPathChange(path)
            }
        }
        monitor.start(queue: pathQueue)
        pathMonitor = monitor
    }

    private func observePreferences() {
        preferencesStore.$automaticUpdatesEnabled
            .removeDuplicates()
            .sink { [weak self] _ in
                self?.applyAutomaticUpdatePolicy()
            }
            .store(in: &cancellables)

        preferencesStore.$updateChannel
            .removeDuplicates()
            .sink { [weak self] _ in
                self?.handleUpdateFeedChange()
            }
            .store(in: &cancellables)

        preferencesStore.$updateEdition
            .removeDuplicates()
            .dropFirst()
            .sink { [weak self] _ in
                self?.handleUpdateFeedChange()
            }
            .store(in: &cancellables)
    }

    private func handleNetworkPathChange(_ path: NWPath) {
        let isWiFiAvailable = path.status == .satisfied && path.usesInterfaceType(.wifi)
        guard self.isWiFiAvailable != isWiFiAvailable else {
            return
        }

        self.isWiFiAvailable = isWiFiAvailable
        applyAutomaticUpdatePolicy()
    }

    private func applyAutomaticUpdatePolicy() {
        let shouldActivate = preferencesStore.automaticUpdatesEnabled && isWiFiAvailable
        guard !hasAppliedAutomaticUpdatePolicy || isAutomaticUpdatePolicyActive != shouldActivate else {
            return
        }

        hasAppliedAutomaticUpdatePolicy = true
        isAutomaticUpdatePolicyActive = shouldActivate
        guard let updater = updaterController?.updater else {
            return
        }

        updater.automaticallyChecksForUpdates = shouldActivate
        updater.automaticallyDownloadsUpdates = shouldActivate

        guard shouldActivate, hasStarted, updater.canCheckForUpdates else {
            return
        }

        updater.checkForUpdatesInBackground()
    }

    private func handleUpdateFeedChange() {
        toastState.reset()
        immediateInstallHandler = nil

        guard
            hasStarted,
            isAutomaticUpdatePolicyActive,
            updaterController?.updater.canCheckForUpdates == true
        else {
            return
        }

        updaterController?.updater.checkForUpdatesInBackground()
    }

    /// A parity run's copy (`--parity-background`, script/gpui_shell/parity.py) shows the toast without an update:
    /// `OPENARC_PARITY_UPDATE_TOAST` is `ready` or `failed`.
    private func showParityToast() {
        guard CommandLine.arguments.contains("--parity-background") else { return }
        switch ProcessInfo.processInfo.environment["OPENARC_PARITY_UPDATE_TOAST"] {
        case "ready": toastState.updateDownloaded(fullArchiveURL: nil)
        case "failed": toastState.updateFailed(sparkleErrorCode: 4000)
        default: break
        }
    }

    private func showDownloadedUpdateToast(for item: SUAppcastItem) {
        toastState.updateDownloaded(fullArchiveURL: item.isDeltaUpdate ? nil : item.fileURL)
    }
}

// MARK: SPUUpdaterDelegate

extension BrowserUpdateController: SPUUpdaterDelegate {
    func feedURLString(for _: SPUUpdater) -> String? {
        selectedFeedURLString
    }

    func versionComparator(for _: SPUUpdater) -> (any SUVersionComparison)? {
        BrowserEditionVersionComparator(switchesEdition: updateEdition != .current)
    }

    func allowedChannels(for _: SPUUpdater) -> Set<String> {
        updateChannel == .beta ? ["beta"] : []
    }

    func updater(_: SPUUpdater, mayPerform updateCheck: SPUUpdateCheck) throws {
        guard updateCheck != .updates else {
            return
        }

        guard preferencesStore.automaticUpdatesEnabled, isWiFiAvailable else {
            throw NSError(
                domain: "com.levochkaa.OpenArc.updates",
                code: 1,
                userInfo: [
                    NSLocalizedDescriptionKey: "Automatic updates are paused until Wi-Fi is available.",
                ],
            )
        }
    }

    func updater(_: SPUUpdater, willInstallUpdate _: SUAppcastItem) {
        isInstallingUpdate = true
    }

    func updaterWillRelaunchApplication(_: SPUUpdater) {
        isInstallingUpdate = true
    }

    func updater(_: SPUUpdater, didDownloadUpdate item: SUAppcastItem) {
        showDownloadedUpdateToast(for: item)
    }

    func updater(_: SPUUpdater, didAbortWithError error: Error) {
        let error = error as NSError
        guard error.domain == SUSparkleErrorDomain,
              toastState.updateFailed(sparkleErrorCode: error.code) else { return }
        NSLog("OpenArc update failed: \(error.localizedDescription)")
        immediateInstallHandler = nil
    }

    func updater(
        _: SPUUpdater,
        willInstallUpdateOnQuit item: SUAppcastItem,
        immediateInstallationBlock immediateInstallHandler: @escaping () -> Void,
    ) -> Bool {
        self.immediateInstallHandler = immediateInstallHandler
        showDownloadedUpdateToast(for: item)
        return true
    }
}

// MARK: - BrowserEditionVersionComparator

/// Sparkle's version order, except that while updates install another edition than this bundle's, the chosen
/// edition's build of this same version counts as newer, so the switch comes without waiting for a release.
final class BrowserEditionVersionComparator: NSObject, SUVersionComparison {
    private let switchesEdition: Bool

    init(switchesEdition: Bool) {
        self.switchesEdition = switchesEdition
    }

    func compareVersion(_ versionA: String, toVersion versionB: String) -> ComparisonResult {
        let result = SUStandardVersionComparator.default.compareVersion(versionA, toVersion: versionB)
        return switchesEdition && result == .orderedSame ? .orderedAscending : result
    }
}
