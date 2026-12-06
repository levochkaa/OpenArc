// BrowserBoostTestHelpers.swift

import AppKit

// Tests written for one Boost per site reach it by its host: the site's first Boost, or one made for it.

/// The identity a model's new Boost takes for a host until it is saved, the same each time it is asked.
@MainActor private var testBoostIDs = [String: String]()

@MainActor private func testBoostID(forHost host: String, in owner: AnyObject) -> String {
    let key = "\(ObjectIdentifier(owner).hashValue) \(host)"
    if let id = testBoostIDs[key] {
        return id
    }
    let id = UUID().uuidString
    testBoostIDs[key] = id
    return id
}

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

extension BrowserChromeModel {
    func boostTarget(forHost host: String) -> BrowserBoostTarget {
        let normalized = BrowserBoost.normalizedHost(host) ?? host
        return userPreferencesStore.boosts
            .boost(forHost: normalized)
            .map { BrowserBoostTarget(id: $0.syncID, host: $0.host) }
            ?? BrowserBoostTarget(id: testBoostID(forHost: normalized, in: userPreferencesStore), host: normalized)
    }

    func boost(forHost host: String) -> BrowserBoost {
        boost(boostTarget(forHost: host))
    }

    func updateBoost(host: String, _ change: (inout BrowserBoost) -> Void) {
        updateBoost(boostTarget(forHost: host), change)
    }

    func removeBoost(host: String) {
        for boost in userPreferencesStore.boosts.boosts(forHost: host) {
            removeBoost(id: boost.syncID)
        }
    }

    func startZapping(host: String) {
        startZapping(boostTarget(forHost: host))
    }
}

@MainActor extension BrowserBoostZapSession {
    init(tabID: String, host: String, in model: BrowserChromeModel) {
        self.init(tabID: tabID, boostID: model.boostTarget(forHost: host).id, host: host)
    }
}

extension BrowserBoostEditorViewController {
    convenience init(model: BrowserChromeModel, host: String) {
        self.init(model: model, target: model.boostTarget(forHost: host))
    }
}

extension BrowserBoostCodeViewController {
    convenience init(model: BrowserChromeModel, host: String) {
        self.init(model: model, target: model.boostTarget(forHost: host))
    }
}

extension BrowserBoostEditorPanelController {
    convenience init(model: BrowserChromeModel, host: String, parent: NSWindow) {
        self.init(model: model, target: model.boostTarget(forHost: host), parent: parent)
    }
}
