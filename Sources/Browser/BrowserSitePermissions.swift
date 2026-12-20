// BrowserSitePermissions.swift

import AVFoundation
import CoreLocation
import Foundation
import OSLog
@preconcurrency import UserNotifications

// MARK: - BrowserSitePermissionKind

/// What a page asks for, as Chrome names it in its prompts.
enum BrowserSitePermissionKind: String, Codable, CaseIterable {
    case camera
    case microphone
    case location
    case notifications
    case clipboard
    case midi
    case windowManagement
    case localFonts
    case idleDetection
    case storageAccess
    case multipleDownloads
    case other

    // MARK: Internal

    /// Camera and microphone: OpenArc remembers the answer when a request comes as media access, which the Chrome
    /// engine never sends; Chromium remembers the answers to its own prompts.
    var isMediaCapture: Bool {
        self == .camera || self == .microphone
    }

    var title: String {
        switch self {
        case .camera: BrowserStrings.sitePermissionCamera
        case .microphone: BrowserStrings.sitePermissionMicrophone
        case .location: BrowserStrings.sitePermissionLocation
        case .notifications: BrowserStrings.sitePermissionNotifications
        case .clipboard: BrowserStrings.sitePermissionClipboard
        case .midi: BrowserStrings.sitePermissionMIDI
        case .windowManagement: BrowserStrings.sitePermissionWindowManagement
        case .localFonts: BrowserStrings.sitePermissionLocalFonts
        case .idleDetection: BrowserStrings.sitePermissionIdleDetection
        case .storageAccess: BrowserStrings.sitePermissionStorageAccess
        case .multipleDownloads: BrowserStrings.sitePermissionMultipleDownloads
        case .other: BrowserStrings.sitePermissionOther
        }
    }

    var systemImageName: String {
        switch self {
        case .camera: "video"
        case .microphone: "mic"
        case .location: "location"
        case .notifications: "bell"
        case .clipboard: "doc.on.clipboard"
        case .midi: "pianokeys"
        case .windowManagement: "macwindow.on.rectangle"
        case .localFonts: "textformat"
        case .idleDetection: "moon.zzz"
        case .storageAccess: "externaldrive"
        case .multipleDownloads: "square.and.arrow.down.on.square"
        case .other: "hand.raised"
        }
    }
}

// MARK: - BrowserSitePermissionRequest

/// A page's pending request, identified by the engine's request number.
struct BrowserSitePermissionRequest: Identifiable, Equatable {
    static let peekTabIDPrefix = "peek:"

    let id: Int
    let tabID: String
    let origin: String
    let kinds: [BrowserSitePermissionKind]
    /// Camera or microphone as a media access request, which OpenArc answers from its remembered decisions. The
    /// Chrome engine asks through its permission prompts instead.
    let isMediaAccess: Bool

    /// The Peek card or small window that asks, whose tab ID is
    /// "peek:<session>"; nil for a tab.
    var peekSessionID: Int? {
        coreSitePermissionPeekSession(tabId: tabID).map(Int.init)
    }

    /// The origin without its scheme, as prompts show it.
    var displayOrigin: String {
        coreSitePermissionDisplayOrigin(origin: origin)
    }

    /// The origin a page's permissions are kept under (`Core/openarc-core/src/site_permissions.rs`).
    static func origin(ofURLString urlString: String) -> String? {
        coreSitePermissionOrigin(url: urlString)
    }
}

// MARK: - BrowserSitePermissionDecision

/// A remembered camera or microphone answer for one origin of one profile.
struct BrowserSitePermissionDecision: Codable, Equatable {
    let profileID: String
    let origin: String
    let kind: BrowserSitePermissionKind
    let allowed: Bool

    /// The remembered answer: false when a requested kind is blocked, true
    /// when every one is allowed, nil while one has no answer. A camera and
    /// microphone request is granted whole or not at all.
    static func remembered(
        for request: BrowserSitePermissionRequest,
        profileID: String,
        in decisions: [BrowserSitePermissionDecision],
    ) -> Bool? {
        coreSitePermissionRemembered(
            requestOrigin: request.origin,
            kinds: request.kinds.map(\.core),
            profileId: profileID,
            decisions: decisions.map(\.core),
        )
    }

    static func recording(
        _ allowed: Bool,
        for request: BrowserSitePermissionRequest,
        profileID: String,
        in decisions: [BrowserSitePermissionDecision],
    ) -> [BrowserSitePermissionDecision] {
        coreSitePermissionRecording(
            allowed: allowed,
            requestOrigin: request.origin,
            kinds: request.kinds.map(\.core),
            profileId: profileID,
            decisions: decisions.map(\.core),
        ).map(BrowserSitePermissionDecision.init)
    }

    /// The decisions without the profile's answers for the origin.
    static func forgetting(
        origin: String,
        profileID: String,
        in decisions: [BrowserSitePermissionDecision],
    ) -> [BrowserSitePermissionDecision] {
        coreSitePermissionForgetting(decisions: decisions.map(\.core), profileId: profileID, origin: origin)
            .map(BrowserSitePermissionDecision.init)
    }
}

extension BrowserSitePermissionDecision {
    init(_ core: CoreSitePermissionDecision) {
        self.init(profileID: core.profileId, origin: core.origin, kind: .init(core.kind), allowed: core.allowed)
    }

    var core: CoreSitePermissionDecision {
        CoreSitePermissionDecision(profileId: profileID, origin: origin, kind: kind.core, allowed: allowed)
    }
}

extension BrowserSitePermissionKind {
    init(_ core: CoreSitePermissionKind) {
        self =
            switch core {
            case .camera: .camera
            case .microphone: .microphone
            case .location: .location
            case .notifications: .notifications
            case .clipboard: .clipboard
            case .midi: .midi
            case .windowManagement: .windowManagement
            case .localFonts: .localFonts
            case .idleDetection: .idleDetection
            case .storageAccess: .storageAccess
            case .multipleDownloads: .multipleDownloads
            case .other: .other
            }
    }

    var core: CoreSitePermissionKind {
        switch self {
        case .camera: .camera
        case .microphone: .microphone
        case .location: .location
        case .notifications: .notifications
        case .clipboard: .clipboard
        case .midi: .midi
        case .windowManagement: .windowManagement
        case .localFonts: .localFonts
        case .idleDetection: .idleDetection
        case .storageAccess: .storageAccess
        case .multipleDownloads: .multipleDownloads
        case .other: .other
        }
    }
}

// MARK: - BrowserNotificationAuthorization

/// macOS's own permission for OpenArc to show notifications, asked once
/// when the first site is allowed to.
enum BrowserNotificationAuthorization {
    /// What macOS answered.
    enum Outcome: Equatable {
        case allowed
        /// Its prompt was just answered with Don't Allow.
        case refused
        /// Turned off before, so macOS showed no prompt.
        case turnedOff
    }

    /// System Settings › Notifications, open at OpenArc.
    static var settingsURL: URL? {
        URL(string: "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id="
            + (Bundle.main.bundleIdentifier ?? ""))
    }

    static func request(completion: @escaping @Sendable (Outcome) -> Void) {
        Task {
            let center = UNUserNotificationCenter.current()
            let status = await center.notificationSettings().authorizationStatus
            notificationLog.log("macOS notification authorization status: \(status.rawValue, privacy: .public)")
            switch status {
            case .authorized,
                 .provisional:
                completion(.allowed)
            case .notDetermined:
                let granted = await (try? center.requestAuthorization(options: [.alert, .badge, .sound])) ?? false
                notificationLog.log("macOS notification prompt answered: \(granted, privacy: .public)")
                completion(granted ? .allowed : .refused)
            default:
                completion(.turnedOff)
            }
        }
    }
}

private let notificationLog = Logger(subsystem: "com.levochkaa.OpenArc", category: "Notifications")

// MARK: - BrowserMediaCaptureAuthorization

/// macOS's own permission for OpenArc to use the camera and microphone, asked
/// when a site is first allowed one. Chrome asks from its permission bubble,
/// which OpenArc's own prompt replaces, so a page would otherwise race the system prompt.
enum BrowserMediaCaptureAuthorization {
    // MARK: Internal

    @MainActor static func request(
        _ kinds: [BrowserSitePermissionKind],
        completion: @escaping @MainActor (Bool) -> Void,
    ) {
        var mediaTypes = [AVMediaType]()
        if kinds.contains(.camera) {
            mediaTypes.append(.video)
        }
        if kinds.contains(.microphone) {
            mediaTypes.append(.audio)
        }
        request(mediaTypes[...], completion: completion)
    }

    // MARK: Private

    @MainActor private static func request(
        _ mediaTypes: ArraySlice<AVMediaType>,
        completion: @escaping @MainActor (Bool) -> Void,
    ) {
        guard let mediaType = mediaTypes.first else {
            completion(true)
            return
        }
        switch AVCaptureDevice.authorizationStatus(for: mediaType) {
        case .authorized:
            request(mediaTypes.dropFirst(), completion: completion)
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: mediaType) { granted in
                Task { @MainActor in
                    if granted {
                        request(mediaTypes.dropFirst(), completion: completion)
                    } else {
                        completion(false)
                    }
                }
            }
        default:
            completion(false)
        }
    }
}

// MARK: - BrowserLocationAuthorization

/// macOS's own permission for OpenArc to use the location, asked when a site
/// is first allowed it. Chrome asks from its permission prompt,
/// which OpenArc's own prompt replaces, so a page would otherwise never get a position.
enum BrowserLocationAuthorization {
    @MainActor static func request(completion: @escaping @MainActor (Bool) -> Void) {
        LocationAuthorizationRequester.shared.request(completion: completion)
    }
}

// MARK: - LocationAuthorizationRequester

/// Private, so the Objective-C header that imports no CoreLocation never
/// sees it.
@MainActor private final class LocationAuthorizationRequester: NSObject, CLLocationManagerDelegate {
    // MARK: Internal

    static let shared = LocationAuthorizationRequester()

    // MARK: Private

    private lazy var manager: CLLocationManager = {
        let manager = CLLocationManager()
        manager.delegate = self
        return manager
    }()

    private var waitingRequests = [@MainActor (Bool) -> Void]()

    /// Nil until the user answers macOS.
    private var granted: Bool? {
        switch manager.authorizationStatus {
        case .authorizedAlways,
             .authorizedWhenInUse: true
        case .notDetermined: nil
        default: false
        }
    }

    func request(completion: @escaping @MainActor (Bool) -> Void) {
        if let granted {
            completion(granted)
            return
        }
        waitingRequests.append(completion)
        if waitingRequests.count == 1 {
            manager.requestWhenInUseAuthorization()
        }
    }

    /// Also called once when the manager starts, with the current status.
    nonisolated func locationManagerDidChangeAuthorization(_: CLLocationManager) {
        MainActor.assumeIsolated { answerWaitingRequests() }
    }

    private func answerWaitingRequests() {
        guard let granted, !waitingRequests.isEmpty else { return }
        let requests = waitingRequests
        waitingRequests = []
        for request in requests {
            request(granted)
        }
    }
}

// MARK: - BrowserGPUISiteAuthorization

/// The window has already received Allow for this origin. Keep a system denial
/// distinct from Block so the site can try again after a change in Settings.
@MainActor @objc(OpenArcSiteAuthorization) final class BrowserGPUISiteAuthorization: NSObject {
    @objc(authorize:completion:)
    static func authorize(_ names: [String], completion: @escaping @MainActor @Sendable (Bool, Bool) -> Void) {
        let kinds = names.compactMap(BrowserSitePermissionKind.init(rawValue:))
        BrowserMediaCaptureAuthorization.request(kinds) { granted in
            guard granted else { return completion(false, false) }
            let finish: @MainActor (Bool) -> Void = { allowed in
                guard allowed, kinds.contains(.notifications) else { return completion(allowed, false) }
                BrowserNotificationAuthorization.request { outcome in
                    Task { @MainActor in completion(true, outcome == .turnedOff) }
                }
            }
            if kinds.contains(.location) {
                BrowserLocationAuthorization.request(completion: finish)
            } else {
                finish(true)
            }
        }
    }
}
