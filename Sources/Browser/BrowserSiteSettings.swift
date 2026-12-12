// BrowserSiteSettings.swift

import Foundation

// MARK: - BrowserSiteSettingKind

/// A per-site setting the site control center lists. Camera and microphone
/// are OpenArc's remembered answers; the others are Chromium's content
/// settings for the page.
enum BrowserSiteSettingKind: String, CaseIterable {
    /// OpenArc's own: the built-in blocker, or ads allowed on the site.
    case contentBlocking
    case camera
    case microphone
    case location
    case notifications
    case clipboard
    case popups
    case sound
    case automaticDownloads
    case midi
    case windowManagement
    case localFonts
    case idleDetection
    case autoPictureInPicture
    /// OpenArc's own: whether the site's pinned tabs show their hover preview, on sites that have one.
    case sidebarPreview
    /// OpenArc's own, not Chromium's.
    case developerMode

    // MARK: Internal

    /// Kinds whose value OpenArc stores itself.
    var isRememberedByOpenArc: Bool {
        self == .camera || self == .microphone
    }

    /// Settings of OpenArc's own features, not of the site's permissions.
    var isOpenArcFeature: Bool {
        self == .contentBlocking || self == .sidebarPreview || self == .developerMode
    }

    var permissionKind: BrowserSitePermissionKind? {
        switch self {
        case .camera: .camera
        case .microphone: .microphone
        default: nil
        }
    }

    var title: String {
        switch self {
        case .contentBlocking: BrowserStrings.siteSettingContentBlocking
        case .camera: BrowserStrings.siteSettingCamera
        case .microphone: BrowserStrings.siteSettingMicrophone
        case .location: BrowserStrings.siteSettingLocation
        case .notifications: BrowserStrings.siteSettingNotifications
        case .clipboard: BrowserStrings.siteSettingClipboard
        case .popups: BrowserStrings.siteSettingPopups
        case .sound: BrowserStrings.siteSettingSound
        case .automaticDownloads: BrowserStrings.siteSettingAutomaticDownloads
        case .midi: BrowserStrings.siteSettingMIDI
        case .windowManagement: BrowserStrings.siteSettingWindowManagement
        case .localFonts: BrowserStrings.siteSettingLocalFonts
        case .idleDetection: BrowserStrings.siteSettingIdleDetection
        case .autoPictureInPicture: BrowserStrings.siteSettingAutoPictureInPicture
        case .sidebarPreview: BrowserStrings.siteSettingSidebarPreview
        case .developerMode: BrowserStrings.siteSettingDeveloperMode
        }
    }

    var systemImageName: String {
        switch self {
        case .contentBlocking: "shield.lefthalf.filled"
        case .camera: "video"
        case .microphone: "mic"
        case .location: "location"
        case .notifications: "bell"
        case .clipboard: "doc.on.clipboard"
        case .popups: "macwindow.badge.plus"
        case .sound: "speaker.wave.2"
        case .automaticDownloads: "arrow.down.circle"
        case .midi: "pianokeys"
        case .windowManagement: "macwindow.on.rectangle"
        case .localFonts: "textformat"
        case .idleDetection: "moon.zzz"
        case .autoPictureInPicture: "pip"
        case .sidebarPreview: "rectangle.on.rectangle"
        case .developerMode: "hammer"
        }
    }

    /// The values the setting's menu offers; Chromium has no Ask for pop-ups
    /// and sound.
    var choices: [BrowserSiteSettingValue] {
        switch self {
        case .contentBlocking: [.block, .allow]
        case .developerMode,
             .sidebarPreview: [.on, .off]
        case .popups,
             .sound: [.allow, .block]
        default: [.allow, .block, .ask]
        }
    }
}

extension BrowserSiteSettingKind {
    /// A value's item in the setting's menu.
    func menuTitle(for value: BrowserSiteSettingValue) -> String {
        switch (self, value) {
        case (.contentBlocking, .block): BrowserStrings.siteSettingContentBlockingBlock
        case (.contentBlocking, .allow): BrowserStrings.siteSettingContentBlockingAllow
        default: value.menuTitle
        }
    }
}

// MARK: - BrowserSiteSettingValue

enum BrowserSiteSettingValue: String {
    case allow
    case block
    case ask
    /// The profile's default, which removes the site's own value.
    case `default`
    case on
    case off

    // MARK: Internal

    var title: String {
        switch self {
        case .allow: BrowserStrings.sitePermissionAllowedState
        case .block: BrowserStrings.sitePermissionBlockedState
        case .ask,
             .default: BrowserStrings.siteSettingAskState
        case .on: BrowserStrings.siteSettingOn
        case .off: BrowserStrings.siteSettingOff
        }
    }

    var menuTitle: String {
        switch self {
        case .allow: BrowserStrings.sitePermissionAllow
        case .block: BrowserStrings.sitePermissionBlock
        case .ask,
             .default: BrowserStrings.siteSettingAskAction
        case .on: BrowserStrings.siteSettingTurnOn
        case .off: BrowserStrings.siteSettingTurnOff
        }
    }
}

// MARK: - BrowserSiteSettingRow

struct BrowserSiteSettingRow: Equatable {
    let kind: BrowserSiteSettingKind
    let value: BrowserSiteSettingValue
}

// MARK: - BrowserChromeModel + site settings

extension BrowserChromeModel {
    /// The site's own settings, in kind order: whether the blocker works
    /// there, remembered camera and microphone answers, then Chromium's
    /// values that differ from the profile default. Empty for pages without
    /// a web origin.
    func siteSettingRows(forURLString urlString: String) -> [BrowserSiteSettingRow] {
        guard let origin = BrowserSitePermissionRequest.origin(ofURLString: urlString),
              origin.hasPrefix("http") else { return [] }
        let remembered = rememberedSitePermissions.filter { $0.origin == origin }
        let chromium = siteSettingsInEngine(forURLString: urlString)
        return BrowserSiteSettingKind.allCases.compactMap { kind in
            if let own = ownSiteSettingValue(kind, urlString: urlString) {
                return own.isEmpty ? nil : BrowserSiteSettingRow(kind: kind, value: own[0])
            }
            if let permission = kind.permissionKind {
                return remembered.last { $0.kind == permission }.map {
                    BrowserSiteSettingRow(kind: kind, value: $0.allowed ? .allow : .block)
                }
            }
            return chromium[kind].map { BrowserSiteSettingRow(kind: kind, value: $0) }
        }
    }

    /// nil for Chromium's settings. An empty list hides the row.
    private func ownSiteSettingValue(_ kind: BrowserSiteSettingKind, urlString: String) -> [BrowserSiteSettingValue]? {
        let preferences = userPreferencesStore
        let host = Self.developerModeHost(ofURLString: urlString)
        switch kind {
        case .developerMode:
            guard let host else { return [] }
            return [preferences.developerModeHosts.isEnabled(host: host) ? .on : .off]
        case .sidebarPreview:
            guard host != nil, coreSidebarPreviewKind(url: urlString) != nil else { return [] }
            return [preferences.sidebarPreviewShows(urlString: urlString) ? .on : .off]
        case .contentBlocking:
            let settings = preferences.contentBlocking
            guard settings.isEnabled, host != nil else { return [] }
            return [settings.isAllowed(urlString: urlString) ? .allow : .block]
        default:
            return nil
        }
    }

    /// Changes one of the site's settings. Ask or the default forgets a
    /// remembered camera or microphone answer.
    func setSiteSetting(
        _ kind: BrowserSiteSettingKind,
        value: BrowserSiteSettingValue,
        forURLString urlString: String,
    ) {
        if kind == .contentBlocking {
            // The app hands the change to the blocker; the page loads again, with or without its ads.
            userPreferencesStore.contentBlocking.setAllowed(value == .allow, urlString: urlString)
            objectWillChange.send()
            if currentTab?.urlString == urlString {
                reloadCurrentTab()
            }
            return
        }
        if kind == .sidebarPreview {
            setShowsSidebarPreview(value == .on, forURLString: urlString)
            return
        }
        if kind == .developerMode {
            if let host = Self.developerModeHost(ofURLString: urlString) {
                userPreferencesStore.developerModeHosts.set(value == .on, host: host)
                objectWillChange.send()
            }
            return
        }
        guard let origin = BrowserSitePermissionRequest.origin(ofURLString: urlString) else { return }
        guard let permission = kind.permissionKind else {
            setSiteSettingInEngine(kind, value: value, forURLString: urlString)
            objectWillChange.send()
            return
        }
        var decisions = sitePermissionDecisions.filter {
            !($0.profileID == profile.id && $0.origin == origin && $0.kind == permission)
        }
        if value == .allow || value == .block {
            decisions.append(BrowserSitePermissionDecision(
                profileID: profile.id,
                origin: origin,
                kind: permission,
                allowed: value == .allow,
            ))
        }
        sitePermissionDecisions = decisions
    }

    /// Chromium's page for every setting of the site.
    func openAllSiteSettings(forURLString urlString: String) {
        guard let origin = BrowserSitePermissionRequest.origin(ofURLString: urlString),
              var components = URLComponents(string: "openarc://settings/content/siteDetails")
        else { return }
        components.queryItems = [URLQueryItem(name: "site", value: origin)]
        if let url = components.url {
            openURLInNewTab(url)
        }
    }
}
