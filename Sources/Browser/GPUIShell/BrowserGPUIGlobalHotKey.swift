// BrowserGPUIGlobalHotKey.swift

import AppKit

// MARK: - BrowserGPUIGlobalHotKey

/// New Small Window's shortcut from any app (Settings ▸ Links), for the GPUI shell. The shell is built without
/// Swift, so its macOS layer (`Desktop/openarc-native/shim/openarc_native_mac.m`) finds this class by its
/// Objective-C name. The switch and the command's shortcut are read from the defaults, which the shell's Settings
/// write, and again whenever the defaults change: the key is held while the switch is on, moves with a changed
/// shortcut and goes when the switch turns off.
@MainActor @objc(OpenArcGlobalHotKey) final class BrowserGPUIGlobalHotKey: NSObject {
    /// `BrowserUserPreferencesStore.opensLittleWindowFromAnyApp`'s key.
    static let enabledKey = "browser.settings.opensLittleWindowFromAnyApp"

    private static var hotKey: BrowserGlobalHotKey?
    /// The shortcut asked for last, whether or not the system gave it: another app may hold the combination.
    private static var wanted: BrowserKeyboardShortcut?
    private static var handler: (() -> Void)?
    private static var observation: (any NSObjectProtocol)?

    /// Whether the key is held now.
    @objc static var isRegistered: Bool {
        hotKey != nil
    }

    /// `handler` opens the small window's launcher; it runs on the main thread each time the key is pressed.
    @objc(configureWithHandler:) static func configure(handler: @escaping () -> Void) {
        self.handler = handler
        if observation == nil {
            observation = NotificationCenter.default.addObserver(
                forName: UserDefaults.didChangeNotification,
                object: nil,
                queue: .main,
            ) { _ in
                MainActor.assumeIsolated { refresh() }
            }
        }
        refresh()
    }

    /// The shortcut to hold: the command's while the switch is on, in a browser's launch. An installed web app's
    /// launch has no small windows of its own.
    static func shortcutToHold(
        enabled: Bool,
        shortcut: BrowserKeyboardShortcut,
        arguments: [String],
    ) -> BrowserKeyboardShortcut? {
        guard enabled, shortcut.isAssigned, !arguments.contains(where: { $0.hasPrefix("--web-app-bundle=") })
        else { return nil }
        return shortcut
    }

    private static func refresh() {
        let shortcut = shortcutToHold(
            enabled: UserDefaults.standard.bool(forKey: enabledKey),
            shortcut: BrowserShortcutStore().shortcut(for: .newLittleWindow),
            arguments: ProcessInfo.processInfo.arguments,
        )
        guard shortcut != wanted else { return }
        wanted = shortcut
        // The old key goes before the new one is asked for.
        hotKey = nil
        if let shortcut {
            hotKey = BrowserGlobalHotKey.make(for: shortcut) { handler?() }
        }
    }
}
