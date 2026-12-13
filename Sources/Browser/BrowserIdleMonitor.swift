// BrowserIdleMonitor.swift

import AppKit
import CoreGraphics

// MARK: - BrowserIdleMonitor

/// Whether the computer is idle, for updates that install while nobody uses it: the screen saver runs, the screen
/// is locked or the displays sleep. `idleSince` is when the latest of those began, nil while the computer is in use.
@MainActor final class BrowserIdleMonitor {
    /// What a notification says.
    private enum Signal {
        case screenSaver(Bool)
        case locked(Bool)
        case displaysAsleep(Bool)
        case test(Bool)
    }

    // MARK: Internal

    static let testIdleDidStart = "com.levochkaa.OpenArc.test.idleDidStart"
    static let testIdleDidStop = "com.levochkaa.OpenArc.test.idleDidStop"

    /// Called on the main thread when the computer becomes idle or comes back into use.
    var onChange: (() -> Void)?

    private(set) var idleSince: Date?

    // MARK: Private

    private var observers = [(NotificationCenter, NSObjectProtocol)]()
    private var isScreenSaverRunning = false { didSet { updateIdleSince() } }
    private var isLocked = false { didSet { updateIdleSince() } }
    private var areDisplaysAsleep = false { didSet { updateIdleSince() } }
    private var isTestIdle = false { didSet { updateIdleSince() } }

    private var isIdle: Bool { isScreenSaverRunning || isLocked || areDisplaysAsleep || isTestIdle }

    init() {
        self.isLocked = Self.screenIsLocked()
        let distributed = DistributedNotificationCenter.default()
        observe(distributed, "com.apple.screensaver.didstart", .screenSaver(true))
        observe(distributed, "com.apple.screensaver.didstop", .screenSaver(false))
        observe(distributed, "com.apple.screenIsLocked", .locked(true))
        observe(distributed, "com.apple.screenIsUnlocked", .locked(false))
        let workspace = NSWorkspace.shared.notificationCenter
        observe(workspace, NSWorkspace.screensDidSleepNotification.rawValue, .displaysAsleep(true))
        observe(workspace, NSWorkspace.screensDidWakeNotification.rawValue, .displaysAsleep(false))
        // Checks of the idle install post these instead of locking the computer they run on.
        if ProcessInfo.processInfo.environment["OPENARC_TEST_IDLE_NOTIFICATIONS"] == "1" {
            observe(distributed, Self.testIdleDidStart, .test(true))
            observe(distributed, Self.testIdleDidStop, .test(false))
        }
        updateIdleSince()
    }

    isolated deinit {
        for (center, token) in observers {
            center.removeObserver(token)
        }
    }

    /// The session's own record, for a screen locked before the app started.
    private static func screenIsLocked() -> Bool {
        guard let session = CGSessionCopyCurrentDictionary() as? [String: Any] else { return false }
        return (session["CGSSessionScreenIsLocked"] as? Bool) ?? false
    }

    private func observe(_ center: NotificationCenter, _ name: String, _ signal: Signal) {
        let token = center.addObserver(forName: Notification.Name(name), object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.apply(signal) }
        }
        observers.append((center, token))
    }

    private func apply(_ signal: Signal) {
        switch signal {
        case .screenSaver(let on): isScreenSaverRunning = on
        case .locked(let on): isLocked = on
        case .displaysAsleep(let on): areDisplaysAsleep = on
        case .test(let on): isTestIdle = on
        }
    }

    private func updateIdleSince() {
        let wasIdle = idleSince != nil
        guard isIdle != wasIdle else { return }
        idleSince = isIdle ? Date() : nil
        onChange?()
    }
}
