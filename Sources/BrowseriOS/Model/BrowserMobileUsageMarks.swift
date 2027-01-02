// BrowserMobileUsageMarks.swift

import UIKit

/// Tells the project's server once a UTC day that a copy was used, without saying which (docs/usage-marks.md). The
/// core decides what a mark says and when it is due.
@MainActor final class BrowserMobileUsageMarks {
    static let shared = BrowserMobileUsageMarks()

    /// The person's choice. The settings' copy in the Keychain keeps it through a new installation.
    nonisolated static let enabledKey = "BrowserMobileSettings.sendsUsageMark"
    /// What the last mark reported. It belongs to the installation, so that copy leaves it out.
    nonisolated static let stateKey = "openarc.usageMark"

    /// Where marks go: the server the app ships with. Nobody uses a debug build or a simulator's copy, so those send
    /// none unless the environment names a server to check against.
    nonisolated static var server: URL? {
        #if DEBUG || targetEnvironment(simulator)
            let server = ProcessInfo.processInfo.environment["OPENARC_SYNC_BASE_URL"]
        #else
            let server = Bundle.main.object(forInfoDictionaryKey: "OpenArcSyncBaseURL") as? String
        #endif
        guard let server, let url = URL(string: server), url.host != nil else { return nil }
        return url.appendingPathComponent("v1/usage")
    }

    /// The system makes the app's container when it installs the app, and keeps it through updates.
    private nonisolated static var containerDate: Date? {
        let home = URL(fileURLWithPath: NSHomeDirectory(), isDirectory: true)
        return try? home.resourceValues(forKeys: [.creationDateKey]).creationDate
    }

    private let defaults: UserDefaults
    private let version: String
    private let platform: String
    private let installedAt: Date?
    private let now: () -> Date
    /// Posts a mark and says whether the server took it. Nil in a copy that sends none.
    private let send: ((Data) async -> Bool)?
    private var sending: Task<Void, Never>?
    private var failedAt: Date?
    private var timer: Timer?

    init(
        defaults: UserDefaults = .standard,
        version: String = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "",
        platform: String = UIDevice.current.userInterfaceIdiom == .pad ? "ipados" : "ios",
        installedAt: Date? = BrowserMobileUsageMarks.containerDate,
        now: @escaping () -> Date = { Date() },
        send: ((Data) async -> Bool)? = BrowserMobileUsageMarks.server.map(BrowserMobileUsageMarks.post(to:)),
    ) {
        self.defaults = defaults
        self.version = version
        self.platform = platform
        self.installedAt = installedAt
        self.now = now
        self.send = send
    }

    private nonisolated static func post(to url: URL) -> (Data) async -> Bool {
        { body in
            var request = URLRequest(url: url, timeoutInterval: 30)
            request.httpMethod = "POST"
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            // The system's own names the device's version of Darwin.
            request.setValue("OpenArc", forHTTPHeaderField: "User-Agent")
            let session = URLSession(configuration: .ephemeral)
            defer { session.finishTasksAndInvalidate() }
            guard let (_, response) = try? await session.data(for: request) else { return false }
            return (200..<300).contains((response as? HTTPURLResponse)?.statusCode ?? 0)
        }
    }

    /// A window became active: looks now, and every hour while the app stays in use.
    func appeared() {
        guard send != nil else { return }
        sendIfDue()
        guard timer == nil else { return }
        timer = .scheduledTimer(withTimeInterval: coreUsageMarkCheckSeconds(), repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard UIApplication.shared.applicationState == .active else { return }
                self?.sendIfDue()
            }
        }
    }

    @discardableResult func sendIfDue() -> Task<Void, Never>? {
        guard let send, sending == nil, defaults.object(forKey: Self.enabledKey) as? Bool ?? true else { return nil }
        if let failedAt, (0..<coreUsageMarkRetrySeconds()).contains(now().timeIntervalSince(failedAt)) { return nil }
        guard let mark = coreUsageMark(
            state: defaults.string(forKey: Self.stateKey), platform: platform, version: version,
            now: now().timeIntervalSince1970, installedAt: installedAt?.timeIntervalSince1970,
        ) else { return nil }
        sending = Task {
            let isTaken = await send(Data(mark.body.utf8))
            failedAt = isTaken ? nil : now()
            if isTaken { defaults.set(mark.state, forKey: Self.stateKey) }
            sending = nil
        }
        return sending
    }
}
