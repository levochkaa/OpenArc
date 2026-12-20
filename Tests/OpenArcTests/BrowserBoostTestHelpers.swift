// BrowserBoostTestHelpers.swift

import AppKit

extension [BrowserBoost] {
    func boost(forHost host: String) -> BrowserBoost? {
        boosts(forHost: host).first
    }

    func applicableBoost(forURLString urlString: String) -> BrowserBoost? {
        applicableBoosts(forURLString: urlString).first
    }

    mutating func updateBoost(host: String, _ change: (inout BrowserBoost) -> Void) {
        let normalized = BrowserBoost.normalizedHost(host) ?? host
        updateBoost(id: boost(forHost: normalized)?.syncID ?? UUID().uuidString, host: host, change)
    }

    mutating func removeBoost(host: String) {
        removeAll { $0.host == host }
    }
}
