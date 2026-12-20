// BrowserMobileSiteSearch.swift

import Foundation
import Security

/// Each shortcut is a separate synchronizable item, so adding one on an
/// offline phone doesn't overwrite additions from an iPad. Built-in sites
/// stay in the core. Only user-created entries and edits go to Keychain.
enum BrowserMobileSiteSearch {
    static let catalog = coreSiteSearchDefaults()
    static let disabled = "BrowserMobileSettings.siteSearchDisabled"
    static let hidden = "BrowserMobileSettings.hiddenSites"

    private static var query: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: BrowserRuntimeIdentity.keychainService("OpenArc Site Search"),
            kSecAttrSynchronizable as String: true,
        ]
    }

    static func custom() -> [CoreSiteSearch] {
        var request = query
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitAll
        var result: CFTypeRef?
        guard SecItemCopyMatching(request as CFDictionary, &result) == errSecSuccess,
              let data = result as? [Data] else { return [] }
        return data.compactMap { coreSiteSearchesRead(data: $0)?.first }
            .filter { coreSiteSearchIsUsable(keyword: $0.keyword, urlTemplate: $0.urlTemplate) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    static func save(_ site: CoreSiteSearch) -> Bool {
        var request = query
        request[kSecAttrAccount as String] = site.id
        let data = coreSiteSearchesWrite(searches: [site])
        let status = SecItemUpdate(request as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        guard status == errSecItemNotFound else { return status == errSecSuccess }
        request[kSecValueData as String] = data
        request[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlocked
        return SecItemAdd(request as CFDictionary, nil) == errSecSuccess
    }

    static func remove(_ site: CoreSiteSearch) -> Bool {
        var request = query
        request[kSecAttrAccount as String] = site.id
        let status = SecItemDelete(request as CFDictionary)
        return status == errSecSuccess || status == errSecItemNotFound
    }

    static func builtIns(excluding custom: [CoreSiteSearch], defaults: UserDefaults) -> [CoreSiteSearch] {
        let hidden = Set(defaults.stringArray(forKey: hidden) ?? [])
        let shortcuts = Set(custom.map { coreSiteSearchNormalizedKeyword(keyword: $0.keyword) })
        let templates = Set(custom.map(\.urlTemplate))
        return catalog.filter {
            !hidden.contains($0.keyword) && !shortcuts.contains($0.keyword) && !templates.contains($0.urlTemplate)
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    static func enabled(_ defaults: UserDefaults = .standard) -> [CoreSiteSearch] {
        guard !defaults.bool(forKey: disabled) else { return [] }
        let sites = custom()
        return sites + builtIns(excluding: sites, defaults: defaults)
    }

    static func match(_ text: String, sites: [CoreSiteSearch]) -> CoreSiteSearch? {
        if let index = coreSiteSearchMatch(query: text, searches: sites) { return sites[Int(index)] }
        let prefix = coreSiteSearchNormalizedKeyword(keyword: text)
        guard prefix.count >= 2 else { return nil }
        return sites.first { $0.name.lowercased().hasPrefix(prefix) }
    }
}
