// BrowserMobilePrivacy.swift

import UIKit
import WebKit

// MARK: - BrowserMobileFilter

enum BrowserMobileFilter: String, CaseIterable {
    case annoyances, mobileAds, tracking, banners, dns, badware, scams, gambling, extra, adult

    var key: String { "BrowserMobileSettings.filter." + rawValue }
    var title: String {
        switch self {
        case .annoyances: String(mobile: "Hide Overlays and Widgets")
        case .mobileAds: String(mobile: "Mobile Ads")
        case .tracking: String(mobile: "Extra Tracking Protection")
        case .banners: String(mobile: "App Banners")
        case .dns: String(mobile: "DNS Ad Blocking")
        case .badware: String(mobile: "Malware")
        case .scams: String(mobile: "Scam and Fake Sites")
        case .gambling: String(mobile: "Gambling")
        case .extra: "uBlock Origin"
        case .adult: String(mobile: "Open Adult Sites Privately")
        }
    }

    var source: URL {
        // AdGuard's own copy on GitHub. Its list server refuses networks that ask a few times in a row.
        let adguard = "https://raw.githubusercontent.com/AdguardTeam/FiltersRegistry/master/platforms/extension/ublock/filters/"
        let raw = "https://raw.githubusercontent.com/"
        let url =
            switch self {
            case .annoyances: adguard + "14_optimized.txt"
            case .mobileAds: adguard + "11.txt"
            case .tracking: raw + "uBlockOrigin/uAssets/master/filters/privacy.txt"
            case .banners: adguard + "20.txt"
            case .dns: adguard + "15_optimized.txt"
            case .extra: raw + "uBlockOrigin/uAssets/master/filters/filters.txt"
            case .badware: raw + "uBlockOrigin/uAssets/master/filters/badware.txt"
            case .scams: raw + "hagezi/dns-blocklists/main/adblock/fake.txt"
            case .gambling: raw + "StevenBlack/hosts/master/alternates/gambling-only/hosts"
            case .adult: raw + "StevenBlack/hosts/master/alternates/porn-only/hosts"
            }
        return URL(string: url)!
    }

    func enabled(_ defaults: UserDefaults = .standard) -> Bool {
        // On until the person decides.
        defaults.object(forKey: key) as? Bool ?? (self == .annoyances)
    }
}

// MARK: - BrowserMobilePrivacy

@MainActor final class BrowserMobilePrivacy {
    typealias Filter = BrowserMobileFilter

    static let shared = BrowserMobilePrivacy()
    static let popups = "BrowserMobileSettings.blockPopups"
    static let https = "BrowserMobileSettings.httpsOnly"
    static let changed = Notification.Name("BrowserMobilePrivacy.changed")

    /// How long a downloaded list stays fresh.
    private static let lifetime: TimeInterval = 86400
    private nonisolated static let hostFileName = "openarc-private-domains.txt"

    private(set) var failed = Set<Filter>()

    /// The saved adult list is being read, so whether a site is on it is not known yet.
    private(set) var isReadingAdultList = false

    private var tasks = [Filter: Task<Void, Never>]()
    private var lists = [Filter: [WKContentRuleList]]()
    private var adultHosts = Set<String>()
    /// What waits for that answer.
    private var waiting = [@MainActor () -> Void]()
    /// How many downloads of a list failed in a row, and the next try of each.
    private var failures = [Filter: Int]()
    private var retries = [Filter: Task<Void, Never>]()
    private let fetch: (URLRequest) async throws -> (Data, URLResponse)
    private let retryDelay: TimeInterval
    /// The preferences `start` read, for the checks on coming to the foreground.
    private var startedDefaults: UserDefaults?

    /// The saved adult list, where the system does not delete it to free space.
    private let hostFile: URL
    /// Where earlier versions saved it.
    private let cachedHostFile: URL

    init(
        retryDelay: TimeInterval = 60,
        directory: URL = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("OpenArc", isDirectory: true),
        cachesDirectory: URL = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0],
        fetch: ((URLRequest) async throws -> (Data, URLResponse))? = nil,
    ) {
        let session = URLSession(configuration: .ephemeral)
        self.fetch = fetch ?? { try await session.data(for: $0) }
        self.retryDelay = retryDelay
        self.hostFile = directory.appendingPathComponent(Self.hostFileName)
        self.cachedHostFile = cachesDirectory.appendingPathComponent(Self.hostFileName)
        NotificationCenter.default.addObserver(
            self, selector: #selector(enteredForeground), name: UIApplication.willEnterForegroundNotification,
            object: nil,
        )
    }

    static func enabled(
        _ key: String,
        defaults: UserDefaults = .standard,
    ) -> Bool { defaults.object(forKey: key) as? Bool ?? true }

    nonisolated static func matches(_ host: String, domains: Set<String>) -> Bool {
        var name = host.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()[...]
        while let dot = name.firstIndex(of: ".") {
            if domains.contains(String(name)) { return true }
            name = name[name.index(after: dot)...]
        }
        return false
    }

    nonisolated static func hosts(_ source: String) -> Set<String> {
        Set(source.split(whereSeparator: \.isNewline).compactMap { line in
            let parts = line.split(maxSplits: 2, whereSeparator: \.isWhitespace)
            guard parts.count >= 2, parts[0] == "0.0.0.0", parts[1].contains("."),
                  parts[1] != "0.0.0.0" else { return nil }
            return parts[1].lowercased()
        })
    }

    /// A single filter can emit several WebKit rules. Keep each compiled
    /// list below WebKit's limit and repeat exceptions in every partition.
    nonisolated static func parts(_ source: String, limit: Int = 40000) -> [String] {
        let lines = source.split(whereSeparator: \.isNewline)
        guard lines.count > limit else { return [source] }
        var exemptions = [Substring]()
        var filters = [Substring]()
        for line in lines {
            if line.hasPrefix("@@") || line.contains("#@#") {
                exemptions.append(line)
            } else if !line.hasPrefix("!") {
                filters.append(line)
            }
        }
        return stride(from: 0, to: filters.count, by: limit).map { start in
            (filters[start..<min(start + limit, filters.count)] + exemptions).joined(separator: "\n")
        }
    }

    /// The time before a list that failed to download `failures` times in a
    /// row is tried again: twice as long each time, at most an hour.
    nonisolated static func retryInterval(first: TimeInterval, failures: Int) -> TimeInterval {
        min(first * pow(2, Double(max(failures - 1, 0))), 3600)
    }

    /// The adult list saved at `file`, moved there from `old` first when only
    /// an earlier version's copy exists.
    private nonisolated static func savedHosts(at file: URL, movedFrom old: URL) -> Set<String>? {
        let files = FileManager.default
        if !files.fileExists(atPath: file.path), files.fileExists(atPath: old.path) {
            try? files.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? files.moveItem(at: old, to: file)
            excludeFromBackup(file)
        }
        return (try? String(contentsOf: file, encoding: .utf8)).map(hosts)
    }

    private nonisolated static func saveHosts(_ data: Data, at file: URL) throws {
        try FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true,
        )
        try data.write(to: file, options: .atomic)
        excludeFromBackup(file)
    }

    /// The list can be downloaded again, so it takes no room in a backup.
    private nonisolated static func excludeFromBackup(_ file: URL) {
        var file = file
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? file.setResourceValues(values)
    }

    private static func identifier(_ filter: Filter) -> String { "openarc.mobile.2." + filter.rawValue }

    /// Whether the list is compiled and blocks on pages.
    func isApplied(_ filter: Filter) -> Bool { lists[filter]?.isEmpty == false }

    func loading(_ filter: Filter) -> Bool { tasks[filter] != nil }

    func apply(to controller: WKUserContentController, settings: BrowserContentBlockingSettings, url: String?) {
        let active = url.map(settings.enabledKinds(forURLString:)) ?? settings.enabledKinds
        for (filter, list) in lists {
            if filter == .annoyances {
                // The one list here with a switch of its own on each site.
                if let url, !settings.blocksAnnoyances(urlString: url) { continue }
            } else {
                let group: BrowserFilterListKind = filter == .tracking ? .trackers : .ads
                if settings.blocks(group), !active.contains(group) { continue }
            }
            for part in list {
                controller.add(part)
            }
        }
    }

    func shouldOpenPrivately(_ url: URL) -> Bool {
        guard !adultHosts.isEmpty, let host = url.host?.lowercased() else { return false }
        return Self.matches(host, domains: adultHosts)
    }

    /// Runs `action` once `shouldOpenPrivately` can answer: at once, unless the
    /// saved list is still being read. A list that was never downloaded is not waited for.
    func whenAdultListIsRead(_ action: @escaping @MainActor () -> Void) {
        if isReadingAdultList {
            waiting.append(action)
        } else {
            action()
        }
    }

    func start(_ defaults: UserDefaults, force: Bool = false) {
        startedDefaults = defaults
        for filter in Filter.allCases where filter.enabled(defaults) {
            load(filter, defaults: defaults, force: force)
        }
    }

    func set(_ filter: Filter, on: Bool, defaults: UserDefaults) {
        defaults.set(on, forKey: filter.key)
        failed.remove(filter)
        if on { load(filter, defaults: defaults)
            return
        }
        tasks.removeValue(forKey: filter)?.cancel()
        retries.removeValue(forKey: filter)?.cancel()
        failures[filter] = nil
        lists[filter] = nil
        if filter == .adult {
            adultHosts = []
            finishReadingAdultList()
        }
        notify()
    }

    private func finishReadingAdultList() {
        isReadingAdultList = false
        let actions = waiting
        waiting = []
        for action in actions {
            action()
        }
    }

    /// The app may stay in memory for days: lists that failed to download or
    /// grew old are fetched when it comes back.
    @objc private func enteredForeground() {
        guard let defaults = startedDefaults else { return }
        for filter in Filter.allCases where filter.enabled(defaults) {
            let last = defaults.object(forKey: Self.identifier(filter)) as? Date
            if failed.contains(filter) || last.map({ Date().timeIntervalSince($0) >= Self.lifetime }) ?? true {
                load(filter, defaults: defaults)
            }
        }
    }

    private func retryLater(_ filter: Filter, defaults: UserDefaults) {
        let count = (failures[filter] ?? 0) + 1
        failures[filter] = count
        let delay = Self.retryInterval(first: retryDelay, failures: count)
        retries[filter]?.cancel()
        retries[filter] = Task { [weak self] in
            try? await Task.browserSleep(for: .seconds(delay))
            guard !Task.isCancelled, let self, filter.enabled(defaults) else { return }
            retries[filter] = nil
            load(filter, defaults: defaults)
        }
    }

    private func notify() {
        BrowserWebKitContentRules.shared.changes.send()
        NotificationCenter.default.post(name: Self.changed, object: nil)
    }

    private func load(_ filter: Filter, defaults: UserDefaults, force: Bool = false) {
        guard tasks[filter] == nil else { return }
        retries.removeValue(forKey: filter)?.cancel()
        let id = Self.identifier(filter)
        if filter == .adult, adultHosts.isEmpty { isReadingAdultList = true }
        tasks[filter] = Task {
            defer {
                if !Task.isCancelled {
                    tasks[filter] = nil
                    notify()
                }
            }
            if filter == .adult {
                let (file, old) = (hostFile, cachedHostFile)
                // A link that opened the app waits for this.
                let saved = await Task
                    .detached(priority: .userInitiated) { Self.savedHosts(at: file, movedFrom: old) }
                    .value
                // Turned off meanwhile: what waited already went on.
                guard !Task.isCancelled else { return }
                if let saved { adultHosts = saved }
                finishReadingAdultList()
            }
            guard let store = WKContentRuleListStore.default() else { failed.insert(filter)
                return
            }
            if filter != .adult {
                let count = defaults.integer(forKey: id + ".count")
                if (1...32).contains(count) {
                    var cached = [WKContentRuleList]()
                    for index in 0..<count {
                        guard !Task.isCancelled,
                              let part = try? await store.contentRuleList(forIdentifier: id + ".\(index)")
                        else { break }
                        cached.append(part)
                    }
                    if !Task.isCancelled, cached.count == count { lists[filter] = cached }
                }
            }
            guard !Task.isCancelled else { return }
            // OpenArc's own rules compiled into the list; an update of the app may bring others.
            let fixes = filter == .annoyances ? coreContentBlockingAnnoyancesFixes() : nil
            if !force, filter == .adult ? !adultHosts.isEmpty : lists[filter] != nil,
               defaults.string(forKey: id + ".fixes") == fixes,
               let last = defaults.object(forKey: id) as? Date, Date().timeIntervalSince(last) < Self.lifetime
            {
                return
            }
            do {
                var request = URLRequest(url: filter.source)
                request.timeoutInterval = 40
                let (data, response) = try await fetch(request)
                try Task.checkCancellation()
                guard (response as? HTTPURLResponse)?.statusCode == 200, response.url?.scheme == "https",
                      (1024...16_000_000).contains(data.count),
                      let raw = String(data: data, encoding: .utf8) else { throw URLError(.badServerResponse) }
                if filter == .adult {
                    let hosts = await Task.detached(priority: .utility) { Self.hosts(raw) }.value
                    try Task.checkCancellation()
                    guard !hosts.isEmpty else { throw URLError(.cannotParseResponse) }
                    adultHosts = hosts
                    try Self.saveHosts(data, at: hostFile)
                } else {
                    let parts = await Task.detached(priority: .utility) {
                        let text =
                            switch filter {
                            case .gambling: Self.hosts(raw).map { "||" + $0 + "^" }.joined(separator: "\n")
                            default: raw + (fixes ?? "")
                            }
                        return Self.parts(text)
                    }.value
                    var compiled = [WKContentRuleList]()
                    for (index, part) in parts.enumerated() {
                        try Task.checkCancellation()
                        let json = await Task.detached(priority: .utility) {
                            BrowserContentRuleListCompiler.encodedJSON(forListText: part)
                        }.value
                        try Task.checkCancellation()
                        guard json != "[]", let list = try await store.compileContentRuleList(
                            forIdentifier: id + ".\(index)", encodedContentRuleList: json,
                        ) else { throw URLError(.cannotParseResponse) }
                        compiled.append(list)
                    }
                    try Task.checkCancellation()
                    guard !compiled.isEmpty else { throw URLError(.cannotParseResponse) }
                    lists[filter] = compiled
                    defaults.set(compiled.count, forKey: id + ".count")
                    defaults.set(fixes, forKey: id + ".fixes")
                }
                defaults.set(Date(), forKey: id)
                failed.remove(filter)
                failures[filter] = nil
            } catch {
                guard !Task.isCancelled else { return }
                failed.insert(filter)
                retryLater(filter, defaults: defaults)
            }
        }
        NotificationCenter.default.post(name: Self.changed, object: nil)
    }
}
