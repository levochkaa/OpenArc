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

    /// Whether a tab plays media, records the camera, microphone or screen, or has a video in Picture in Picture:
    /// a downloaded update waits for it to stop before it installs while the computer is idle.
    var isMediaActive: () -> Bool = { false }
    /// Whether a download is under way, which the relaunch would cut off: the update waits for it too.
    var hasActiveDownloads: () -> Bool = { false }
    /// Starts the app now on disk in place of this process, for a bundle replaced while it runs.
    var relaunch: () -> Void = { BrowserUpdateController.relaunchFromDisk() }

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
    private var immediateInstallHandler: (() -> Void)? {
        didSet { scheduleIdleInstall() }
    }

    private let idleMonitor = BrowserIdleMonitor()
    private var idleInstallTimer: Timer?
    @Published private var toastState = BrowserUpdateToastState()

    private var startError: String?
    private var statusAlert: NSAlert?
    private var progress = BrowserUpdateProgress.checking
    private var pendingFeedCheck = false

    var toast: BrowserUpdateToast? { toastState.toast }

    var automaticUpdatesEnabled: Bool {
        get { preferencesStore.automaticUpdatesEnabled }
        set { preferencesStore.automaticUpdatesEnabled = newValue }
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

    private var automaticCheckPause: BrowserUpdateProgress? {
        if !preferencesStore.automaticUpdatesEnabled { return .disabled }
        return isWiFiAvailable ? nil : .waitingForWiFi
    }

    init(preferencesStore: BrowserUserPreferencesStore) {
        self.preferencesStore = preferencesStore
        super.init()
        self.updaterController = SPUStandardUpdaterController(
            startingUpdater: false,
            updaterDelegate: self,
            userDriverDelegate: nil,
        )
        idleMonitor.onChange = { [weak self] in self?.scheduleIdleInstall() }
        followBundleReplacement()
    }

    deinit {
        pathMonitor?.cancel()
    }

    static func showUnavailable(_ detail: String? = nil) {
        let alert = NSAlert()
        alert.messageText = BrowserStrings.updateUnavailable
        alert.informativeText = detail ?? BrowserStrings.updateUnavailableDetail
        alert.runModal()
    }

    /// Reopens the app once this process has quit, with this launch's arguments, and asks it to quit as the
    /// system does, which both interfaces answer (AppKit's delegate, the GPUI shell's quit event).
    static func relaunchFromDisk() {
        let waiter = Process()
        waiter.executableURL = URL(fileURLWithPath: "/bin/sh")
        let arguments = Array(CommandLine.arguments.dropFirst())
        let open = arguments.contains("--no-activate") ? "/usr/bin/open -g -n" : "/usr/bin/open -n"
        waiter.arguments = [
            "-c",
            "pid=$1; app=$2; shift 2; while kill -0 \"$pid\" 2>/dev/null; do sleep 0.2; done; "
                + "exec \(open) \"$app\" --args \"$@\"",
            "sh",
            String(ProcessInfo.processInfo.processIdentifier),
            Bundle.main.bundlePath,
        ] + arguments
        do {
            try waiter.run()
        } catch {
            NSLog("OpenArc relaunch: \(error)")
        }
        NSRunningApplication.current.terminate()
    }

    func start() {
        guard !hasStarted else {
            return
        }

        guard isSparkleConfigured else {
            NSLog("OpenArc updates disabled: missing Sparkle feed URL or public EdDSA key.")
            return
        }

        startNetworkPathMonitor()
        observePreferences()
        applyAutomaticUpdatePolicy()

        do {
            try updaterController?.updater.start()
            hasStarted = true
        } catch {
            startError = error.localizedDescription
            NSLog("OpenArc updates disabled: \(error.localizedDescription)")
        }
        showParityToast()
    }

    func checkForUpdates(_ sender: Any?) {
        guard hasStarted, let updaterController else {
            Self.showUnavailable(startError)
            return
        }
        // Sparkle can bring a visible update window forward, but ignores a manual check
        // during a silent session. Show that session without starting a second one.
        if updaterController.updater.canCheckForUpdates, !isInstallingUpdate {
            dismissStatus()
            updaterController.checkForUpdates(sender)
        } else {
            showStatus(isInstallingUpdate ? .installing : progress)
        }
    }

    func performToastAction() {
        guard let toast else { return }
        if toast.action == .relaunch {
            // Nothing asks to stay, as for an update's own relaunch; the toast stays until the app is gone.
            isInstallingUpdate = true
            relaunch()
            return
        }
        toastState.dismiss()
        switch toast.action {
        case .relaunch: break
        case .restart:
            guard let immediateInstallHandler else {
                checkForUpdates(nil)
                return
            }
            self.immediateInstallHandler = nil
            immediateInstallHandler()
        case .download(let url):
            NSWorkspace.shared.open(url)
        }
    }

    /// A bundle replaced under the running app shows the toast that relaunches into it; the disk is read again
    /// when the app comes forward, since an app moved away whole renames no folder the watch sees.
    private func followBundleReplacement() {
        let replacement = BrowserBundleReplacement.shared
        replacement.onReplaced = { [weak self] in self?.toastState.bundleReplaced() }
        replacement.start()
        if replacement.isReplaced { toastState.bundleReplaced() }
        NotificationCenter.default
            .publisher(for: NSApplication.didBecomeActiveNotification)
            .sink { _ in MainActor.assumeIsolated { _ = BrowserBundleReplacement.shared.check() } }
            .store(in: &cancellables)
    }

    private func showStatus(_ status: BrowserUpdateProgress, bringForward: Bool = true) {
        let alert = statusAlert ?? NSAlert()
        if statusAlert == nil {
            let button = alert.addButton(withTitle: BrowserStrings.webKitDialogOK)
            button.target = self
            button.action = #selector(dismissStatus)
            statusAlert = alert
        }
        alert.messageText = status.title
        alert.informativeText = status.detail
        alert.layout()
        if bringForward { alert.window.makeKeyAndOrderFront(nil) }
    }

    @objc private func dismissStatus() {
        statusAlert?.window.orderOut(nil)
        statusAlert = nil
    }

    private func report(_ status: BrowserUpdateProgress) {
        progress = status
        if statusAlert?.window.isVisible == true { showStatus(status, bringForward: false) }
    }

    /// A downloaded update installs and relaunches the app while the computer is idle (the screen saver, a locked
    /// screen, sleeping displays) and nothing plays, as its toast's Restart would; otherwise it waits for the quit.
    /// The core decides (`idle_install`); while an update waits and the computer is idle, it asks again every few
    /// seconds, so media that stops lets the install go.
    private func scheduleIdleInstall() {
        guard immediateInstallHandler != nil, idleMonitor.idleSince != nil, !isInstallingUpdate else {
            idleInstallTimer?.invalidate()
            idleInstallTimer = nil
            return
        }
        installIfIdle()
        guard immediateInstallHandler != nil, idleInstallTimer == nil else { return }
        let timer = Timer(timeInterval: coreIdleInstallCheckSeconds(), repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.installIfIdle() }
        }
        timer.tolerance = 2
        RunLoop.main.add(timer, forMode: .common)
        idleInstallTimer = timer
    }

    private func installIfIdle() {
        guard let immediateInstallHandler, !isInstallingUpdate else { return }
        let state = CoreIdleInstallState(
            updateReady: true,
            idleSeconds: idleMonitor.idleSince.map { Date().timeIntervalSince($0) },
            mediaActive: isMediaActive(),
            downloadsActive: hasActiveDownloads(),
        )
        guard coreIdleInstallDue(state: state) else { return }
        NSLog("OpenArc installs the downloaded update while the computer is idle.")
        idleInstallTimer?.invalidate()
        idleInstallTimer = nil
        toastState.dismiss()
        self.immediateInstallHandler = nil
        immediateInstallHandler()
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
        // @Published emits before the store changes. Read the new values on the next main turn.
        preferencesStore.$automaticUpdatesEnabled
            .removeDuplicates()
            .dropFirst()
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.applyAutomaticUpdatePolicy() }
            .store(in: &cancellables)

        preferencesStore.$updateChannel
            .combineLatest(preferencesStore.$updateEdition)
            .dropFirst()
            .receive(on: DispatchQueue.main)
            .map { [weak self] _ in self?.selectedFeedURLString }
            .removeDuplicates()
            .sink { [weak self] _ in self?.handleUpdateFeedChange() }
            .store(in: &cancellables)
    }

    private func handleNetworkPathChange(_ path: NWPath) {
        // Checks of the update flow on a wired machine (`OPENARC_TEST_UPDATES_ANY_NETWORK`) take any network.
        let anyNetwork = ProcessInfo.processInfo.environment["OPENARC_TEST_UPDATES_ANY_NETWORK"] == "1"
        let isWiFiAvailable = path.status == .satisfied && (anyNetwork || path.usesInterfaceType(.wifi))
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
        // Sparkle owns an already staged installation. Keep its restart action until it finishes.
        guard immediateInstallHandler == nil, !isInstallingUpdate else { return }
        toastState.reset()
        guard hasStarted, isAutomaticUpdatePolicyActive, let updater = updaterController?.updater else { return }
        pendingFeedCheck = updater.sessionInProgress
        if !pendingFeedCheck { updater.checkForUpdatesInBackground() }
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
        progress = .checking
        guard updateCheck != .updates else {
            return
        }

        if let pause = automaticCheckPause {
            throw NSError(
                domain: "com.levochkaa.OpenArc.updates",
                code: 1,
                userInfo: [
                    NSLocalizedDescriptionKey: pause.title,
                ],
            )
        }
    }

    func updater(_: SPUUpdater, willDownloadUpdate _: SUAppcastItem, with _: NSMutableURLRequest) {
        report(.downloading)
    }

    func updater(_: SPUUpdater, didFinishUpdateCycleFor _: SPUUpdateCheck, error: (any Error)?) {
        let retry = pendingFeedCheck && immediateInstallHandler == nil && !isInstallingUpdate
        pendingFeedCheck = false
        if retry {
            // Sparkle retains the previous driver through its scheduling pass.
            report(.checking)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
                guard let self, let updater = updaterController?.updater, !updater.sessionInProgress,
                      immediateInstallHandler == nil, !isInstallingUpdate else { return }
                if let pause = automaticCheckPause {
                    report(pause)
                } else {
                    updater.checkForUpdatesInBackground()
                }
            }
        } else if let error = error as NSError?, error.domain == "com.levochkaa.OpenArc.updates",
                  let pause = automaticCheckPause
        {
            report(pause)
        } else {
            report(.finished(error: error, ready: toast?.action == .restart, installing: isInstallingUpdate))
        }
    }

    func updater(_: SPUUpdater, willInstallUpdate _: SUAppcastItem) {
        report(.installing)
        isInstallingUpdate = true
    }

    func updaterWillRelaunchApplication(_: SPUUpdater) {
        isInstallingUpdate = true
    }

    func updater(_: SPUUpdater, didDownloadUpdate item: SUAppcastItem) {
        report(.preparing)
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
        showDownloadedUpdateToast(for: item)
        report(.ready)
        self.immediateInstallHandler = immediateInstallHandler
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
