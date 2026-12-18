// BrowserGPUIUpdates.swift

import Combine
import Foundation

// MARK: - BrowserGPUIUpdates

/// Sparkle for the GPUI shell. The shell runs in this process
/// (`BrowserGPUIShellMain.mm`) but is built without Swift, so its macOS layer
/// (`Desktop/openarc-native/shim/openarc_native_updates_mac.m`) finds this
/// class by its Objective-C name. It runs the AppKit interface's own
/// `BrowserUpdateController`: the same feed, channel, edition and Wi-Fi
/// policy, and the same toast, which the shell draws above its dock.
@MainActor @objc(OpenArcUpdates) final class BrowserGPUIUpdates: NSObject {
    /// Whether a tab of the shell plays media or records, which the shell reports every few seconds: a downloaded
    /// update waits for it before installing while the computer is idle.
    @objc static var mediaActive = false
    /// Whether a download of the shell is under way, which the relaunch would cut off.
    @objc static var downloading = false

    private static var controller: BrowserUpdateController?
    private static var observation: AnyCancellable?

    private static var feedObservation: AnyCancellable?

    /// Sparkle is quitting the app to put the update in place.
    @objc static var isInstallingUpdate: Bool {
        controller?.isInstallingUpdate ?? false
    }

    /// Whether the app was replaced on disk while it runs: the shell's crash page then offers the relaunch.
    @objc static var bundleReplaced: Bool {
        BrowserBundleReplacement.shared.check()
        return BrowserBundleReplacement.shared.isReplaced
    }

    /// The toast's Automatic Updates checkbox and Settings' switch.
    @objc static var automaticUpdatesEnabled: Bool {
        get { controller?.automaticUpdatesEnabled ?? true }
        set { controller?.automaticUpdatesEnabled = newValue }
    }

    /// Starts the updater, as the Mac app does once its window shows;
    /// `changed` gets the toast's title and action title, or nils without one,
    /// now and on the main thread each time it changes.
    @objc(startWithChanged:) static func start(changed: @escaping (String?, String?) -> Void) {
        guard controller == nil else { return }
        let preferences = BrowserUserPreferencesStore()
        // The shell writes Settings directly to standard defaults, outside the Swift store.
        feedObservation = NotificationCenter.default
            .publisher(
                for: UserDefaults.didChangeNotification,
                object: UserDefaults.standard,
            )
            .receive(on: DispatchQueue.main)
            .sink { [weak preferences] _ in preferences?.reloadUpdateFeed() }
        let controller = BrowserUpdateController(preferencesStore: preferences)
        Self.controller = controller
        controller.isMediaActive = { Self.mediaActive }
        controller.hasActiveDownloads = { Self.downloading }
        // objectWillChange comes before the change: the toast is read after it.
        observation = controller.objectWillChange
            .receive(on: DispatchQueue.main)
            .sink { _ in
                MainActor.assumeIsolated {
                    let toast = Self.controller?.toast
                    changed(toast?.title, toast?.actionTitle)
                }
            }
        controller.start()
        changed(controller.toast?.title, controller.toast?.actionTitle)
    }

    /// The toast's button: restart into the downloaded update, or open its download.
    @objc static func performToastAction() {
        controller?.performToastAction()
    }

    /// OpenArc ▸ Check for Updates…, with Sparkle's own window.
    @objc static func checkForUpdates() {
        guard let controller else {
            BrowserUpdateController.showUnavailable()
            return
        }
        controller.checkForUpdates(nil)
    }
}
