// BrowserMobileSiteSearch.swift

import Foundation
import Security

/// The previous version stored one synchronizable Keychain item per shortcut.
/// Import them once when protected data is available. New changes use account sync.
enum BrowserMobileSiteSearch {
    static let catalog = coreSiteSearchDefaults()
    static let disabled = "BrowserMobileSettings.siteSearchDisabled"
    static let hidden = "BrowserMobileSettings.hiddenSites"

    static let changed = Notification.Name("BrowserMobileSiteSearch.changed")

    private static let key = "BrowserMobileSettings.customSiteSearches"

    private static var query: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: BrowserRuntimeIdentity.keychainService("OpenArc Site Search"),
            kSecAttrSynchronizable as String: true,
        ]
    }

    static func custom() -> [CoreSiteSearch] { load() ?? [] }

    static func load() -> [CoreSiteSearch]? {
        if let data = UserDefaults.standard.data(forKey: key) {
            return coreSiteSearchesRead(data: data)
        }
        var request = query
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitAll
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        guard status == errSecSuccess || status == errSecItemNotFound, let data = status == errSecItemNotFound
            ? []
            : result as? [Data] else { return nil }
        let sites = data.compactMap { coreSiteSearchesRead(data: $0)?.first }
            .filter { coreSiteSearchIsUsable(keyword: $0.keyword, urlTemplate: $0.urlTemplate) }
        UserDefaults.standard.set(coreSiteSearchesWrite(searches: sites), forKey: key)
        return sites
    }

    static func store(_ sites: [CoreSiteSearch]) {
        UserDefaults.standard.set(coreSiteSearchesWrite(searches: sites), forKey: key)
        NotificationCenter.default.post(name: changed, object: nil)
    }

    static func save(_ site: CoreSiteSearch) -> Bool {
        guard let sites = load() else { return false }
        store(sites.filter { $0.id != site.id } + [site])
        return true
    }

    static func remove(_ site: CoreSiteSearch) -> Bool {
        guard let sites = load() else { return false }
        store(sites.filter { $0.id != site.id })
        return true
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
