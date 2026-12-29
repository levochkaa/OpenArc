// BrowserMobileSettingsBackup.swift

import Foundation
import Security
import UIKit

// MARK: - BrowserMobileSettingsBackup

/// The settings a person chose, kept in the Keychain too: iOS removes an app's files and defaults with the app and
/// leaves its Keychain items, so an app installed again has its settings as it has its account. The item stays on
/// this device.
@MainActor final class BrowserMobileSettingsBackup {
    /// Where the copy is. `read` throws when the Keychain cannot answer, which is not an empty copy.
    struct Storage {
        let read: () throws -> Data?
        let write: (Data) throws -> Void
    }

    /// On every key of a setting the Settings screen and its pages write.
    static let prefix = "BrowserMobileSettings."
    /// Settings under other names, most of them the Mac's.
    static let keys: Set = [
        BrowserMobileContentBlocking.key,
        BrowserMobileSiteSettings.keepsBarKey,
        BrowserSiteDarkMode.enabledKey,
        BrowserSiteDarkMode.excludedKey,
        BrowserMobileVoiceSearchLanguages.listKey,
        BrowserMobileVoiceSearchLanguages.preferredKey,
        BrowserAppLanguage.key,
        BrowserMobileSyncSession.configurationKey,
    ]
    /// Under the prefix, but it names an installation.
    static let excluded: Set = ["BrowserMobileSettings.summaryDeviceID"]
    /// Auto-Archive's choice, "off" or a lifetime. The profile's database holds the setting; this is its copy.
    static let archivalKey = "BrowserMobileSettings.automaticArchival"
    /// Set while the restored choice waits for the new database.
    static let restoredArchivalKey = "BrowserMobileSettingsBackup.appliesArchival"
    /// Set in an installation that has looked for a copy. Without it the defaults are new.
    static let startedKey = "BrowserMobileSettingsBackup.started"

    static let shared = BrowserMobileSettingsBackup()

    // MARK: Private

    private let defaults: UserDefaults
    private let domain: String
    private let storage: Storage
    private var saved: NSDictionary?

    /// The chosen settings. A launch argument is not a choice, so this reads the app's own domain alone.
    private var settings: [String: Any] {
        (defaults.persistentDomain(forName: domain) ?? [:]).filter { Self.keeps($0.key) }
    }

    init(
        defaults: UserDefaults = .standard,
        domain: String = Bundle.main.bundleIdentifier ?? "com.levochkaa.OpenArc",
        storage: Storage = .keychain,
    ) {
        self.defaults = defaults
        self.domain = domain
        self.storage = storage
    }

    static func keeps(_ key: String) -> Bool {
        keys.contains(key) || (key.hasPrefix(prefix) && !excluded.contains(key))
    }

    /// Brings the settings back in a new installation, before anything reads them, and keeps the copy current.
    func start() {
        guard restore() else { return }
        if defaults === UserDefaults.standard, case let code = BrowserAppLanguage.selected(defaults), !code.isEmpty {
            // Foundation chose the launch's language before the restored one was there.
            BrowserAppLanguage.select(code, in: defaults)
        }
        // Whoever deletes the app leaves it first.
        NotificationCenter.default.addObserver(
            self, selector: #selector(save), name: UIApplication.willResignActiveNotification, object: nil,
        )
    }

    /// Whether the copy may be written: not while the Keychain cannot be read, or new defaults would replace it.
    @discardableResult func restore() -> Bool {
        let data: Data?
        do { data = try storage.read() } catch { return false }
        let kept = data.flatMap { try? PropertyListSerialization.propertyList(from: $0, format: nil) } as? [String: Any]
        saved = kept.map { $0 as NSDictionary }
        guard !defaults.bool(forKey: Self.startedKey) else { return true }
        let chosen = settings
        for (key, value) in kept ?? [:] where Self.keeps(key) && chosen[key] == nil {
            defaults.set(value, forKey: key)
            if key == Self.archivalKey { defaults.set(true, forKey: Self.restoredArchivalKey) }
        }
        defaults.set(true, forKey: Self.startedKey)
        return true
    }

    @objc func save() {
        let settings = settings as NSDictionary
        guard settings != saved ?? [:],
              let data = try? PropertyListSerialization.data(fromPropertyList: settings, format: .binary, options: 0),
              (try? storage.write(data)) != nil else { return }
        saved = settings
    }
}

extension BrowserMobileSettingsBackup.Storage {
    static var keychain: Self {
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: BrowserRuntimeIdentity.keychainService("OpenArc Settings"),
            kSecAttrAccount as String: "settings",
        ]
        return .init(read: {
            var query = item
            query[kSecReturnData as String] = true
            var result: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &result)
            guard status != errSecItemNotFound else { return nil }
            guard status == errSecSuccess else { throw BrowserAuthSessionStoreError.keychain(status) }
            return result as? Data
        }, write: { data in
            var status = SecItemUpdate(item as CFDictionary, [kSecValueData as String: data] as CFDictionary)
            if status == errSecItemNotFound {
                var new = item
                new[kSecValueData as String] = data
                new[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
                status = SecItemAdd(new as CFDictionary, nil)
            }
            guard status == errSecSuccess else { throw BrowserAuthSessionStoreError.keychain(status) }
        })
    }
}
