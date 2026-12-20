// BrowserDeveloperMode.swift

import Foundation

// MARK: - BrowserDeveloperModeHosts

/// Sites in Developer Mode. Local servers start in it until they are turned off.
struct BrowserDeveloperModeHosts: Codable, Equatable {
    static let defaultHosts: Set = ["localhost", "127.0.0.1"]

    var enabled = Set<String>()
    var disabledDefaults = Set<String>()

    func isEnabled(host: String) -> Bool {
        enabled.contains(host) || (Self.defaultHosts.contains(host) && !disabledDefaults.contains(host))
    }

    mutating func set(_ on: Bool, host: String) {
        if on {
            disabledDefaults.remove(host)
            if !Self.defaultHosts.contains(host) {
                enabled.insert(host)
            }
        } else {
            enabled.remove(host)
            if Self.defaultHosts.contains(host) {
                disabledDefaults.insert(host)
            }
        }
    }
}

// MARK: - BrowserDeveloperReloadBehavior

/// What Reload does on a site in Developer Mode.
enum BrowserDeveloperReloadBehavior: String, CaseIterable {
    case reload
    case ignoreCache
    case clearCookies
}
