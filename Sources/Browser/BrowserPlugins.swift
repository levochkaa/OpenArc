// BrowserPlugins.swift

import Combine
import Foundation
import os
import Security

// MARK: - BrowserPlugin

/// A folder of `<config>/plugins`, read.
struct BrowserPlugin: Equatable {
    let name: String
    let folder: URL
    let manifest: CorePluginManifest?
    /// Why the plugin can't run: its manifest broke a rule, or its host failed.
    var problem: String?
}

// MARK: - BrowserPlugins

/// The person's plugins: `<config>/plugins/<name>/plugin.json` and a JavaScript main. A plugin starts only after
/// the person approved what its manifest asks for, and again after any change to that; it runs in
/// `openarc-plugin-host`, sandboxed, and everything it asks for is checked by the core against the manifest.
/// What it adds (commands, toolbar buttons, tab menu items, settings, themes, decide hooks) shows while it is on.
@MainActor final class BrowserPlugins {
    // MARK: What plugins add

    struct CommandItem {
        let plugin: CorePluginManifest
        let command: CorePluginCommand

        var key: String { "\(plugin.name)/\(command.name)" }
    }

    // MARK: Registry

    private struct Record: Codable, Equatable {
        var enabled = false
        /// The manifest's `approval_key` when the person approved it.
        var approved: String?
        var values = [String: String]()
        var toggles = [String: Bool]()
    }

    private struct Registry: Codable, Equatable {
        var plugins = [String: Record]()
    }

    static let shared = BrowserPlugins()

    static let commandURLPrefix = "openarc-plugin-command:"

    let changes = PassthroughSubject<Void, Never>()

    private(set) var plugins = [BrowserPlugin]()
    /// What the latest `ui.toast` said, by plugin, for the person and for checks.
    private(set) var lastToast = [String: String]()
    private(set) var logs = [String: [String]]()

    /// The browser windows a plugin may reach.
    var models: () -> [BrowserChromeModel] = { [] }
    /// Asks the person to approve a plugin's reach: its title and the consent lines. True when they agree.
    var askConsent: (_ plugin: CorePluginManifest, _ lines: [String]) async -> Bool = { _, _ in false }
    var showToast: (_ plugin: String, _ text: String) -> Void = { _, _ in }
    /// Shows a command's view; `refresh` asks the plugin to draw it again after an action.
    var presentView: (_ plugin: String, _ view: String, _ title: String, _ node: CorePluginNode)
        -> Void = { _, _, _, _ in
        }

    var refreshView: (_ plugin: String, _ view: String) -> Void = { _, _ in }
    /// Closes a plugin's views when it stops: they can't answer without it.
    var closeViews: (_ plugin: String) -> Void = { _ in }

    private(set) var dataURL = FileManager.default.temporaryDirectory.appendingPathComponent("OpenArc Plugins")

    private var hostURL: URL?
    private var registry = Registry()
    private var hosts = [String: BrowserPluginHost]()
    private var subscriptions = [String: Set<String>]()
    private var watcher: BrowserFolderWatcher?
    private var tabObservers = [ObjectIdentifier: AnyCancellable]()
    private var lastURLs = [String: String]()

    var folderURL: URL { BrowserConfigFolder.folder("plugins") }

    /// The plugins whose additions show: on and approved.
    var active: [CorePluginManifest] {
        plugins.filter(shouldRun).compactMap(\.manifest)
    }

    var commands: [CommandItem] {
        active.flatMap { plugin in plugin.commands.map { CommandItem(plugin: plugin, command: $0) } }
    }

    var toolbarItems: [(plugin: CorePluginManifest, item: CorePluginToolbarItem)] {
        active.flatMap { plugin in plugin.toolbar.map { (plugin, $0) } }
    }

    var tabMenuItems: [CommandItem] {
        active.flatMap { plugin in
            plugin.tabMenu.compactMap { name in
                plugin.commands.first { $0.name == name }.map { CommandItem(plugin: plugin, command: $0) }
            }
        }
    }

    /// Themes plugins offer, as `plugin:<plugin>/<id>` with their file's text.
    var themeFiles: [(name: String, contents: String)] {
        plugins.filter(shouldRun).flatMap { plugin in
            (plugin.manifest?.themes ?? []).compactMap { theme in
                let url = plugin.folder.appendingPathComponent(theme.file).standardizedFileURL
                guard url.path.hasPrefix(plugin.folder.standardizedFileURL.path + "/"),
                      let contents = try? String(contentsOf: url, encoding: .utf8)
                else { return nil }
                return ("plugin:\(plugin.name)/\(theme.id)", contents)
            }
        }
    }

    private var registryURL: URL { dataURL.appendingPathComponent("plugins.json") }

    private static func count(_ node: CorePluginNode) -> Int {
        1 + node.children.map(count).reduce(0, +)
    }

    private nonisolated static func keychainRead(service: String, account: String) -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
        ]
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let data = item as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    private nonisolated static func keychainWrite(service: String, account: String, value: String?) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(query as CFDictionary)
        guard let value, !value.isEmpty else { return }
        var add = query
        add[kSecValueData as String] = Data(value.utf8)
        SecItemAdd(add as CFDictionary, nil)
    }

    /// Reads the folder and starts the plugins that are on and approved. `host` is `openarc-plugin-host`.
    func start(dataURL: URL, host: URL?) {
        guard watcher == nil else { return }
        self.dataURL = dataURL
        hostURL = host
        loadRegistry()
        reload()
        watcher = BrowserFolderWatcher(folder: folderURL) { [weak self] in self?.reload() }
        BrowserChromeModel.decideTabOpening = { [weak self] url in self?.decide("tab.opening", url: url) }
    }

    func reload() {
        let fileManager = FileManager.default
        let names = ((try? fileManager.contentsOfDirectory(atPath: folderURL.path)) ?? [])
            .filter { !$0.hasPrefix(".") }
            .sorted()
            .prefix(64)
        var read = [BrowserPlugin]()
        for name in names {
            let folder = folderURL.appendingPathComponent(name, isDirectory: true)
            var isDirectory: ObjCBool = false
            guard fileManager.fileExists(atPath: folder.path, isDirectory: &isDirectory), isDirectory.boolValue
            else { continue }
            let manifestURL = folder.appendingPathComponent("plugin.json")
            guard let values = try? manifestURL.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]),
                  values.isRegularFile == true, (values.fileSize ?? 0) <= 1 << 20,
                  let json = try? String(contentsOf: manifestURL, encoding: .utf8)
            else {
                read.append(BrowserPlugin(name: name, folder: folder, manifest: nil, problem: "plugin.json is missing"))
                continue
            }
            do {
                let manifest = try corePluginReadManifest(folderName: name, json: json)
                read.append(BrowserPlugin(name: name, folder: folder, manifest: manifest, problem: nil))
            } catch {
                read.append(BrowserPlugin(name: name, folder: folder, manifest: nil, problem: "\(error)"))
            }
        }
        let previous = plugins
        plugins = read
        for plugin in plugins {
            let wasManifest = previous.first { $0.name == plugin.name }?.manifest
            if wasManifest != plugin.manifest, hosts[plugin.name] != nil {
                stopHost(plugin.name)
            }
            if shouldRun(plugin), hosts[plugin.name] == nil {
                startHost(plugin)
            } else if !shouldRun(plugin) {
                stopHost(plugin.name)
            }
        }
        for name in hosts.keys where !plugins.contains(where: { $0.name == name }) {
            stopHost(name)
        }
        BrowserChromeThemes.shared.pluginThemesChanged()
        changes.send()
    }

    func isEnabled(_ name: String) -> Bool {
        plugins.first { $0.name == name }.map(shouldRun) ?? false
    }

    func isRunning(_ name: String) -> Bool {
        hosts[name]?.isRunning ?? false
    }

    /// Turns a plugin on. The person approves its reach first, unless they already approved this manifest.
    func enable(_ name: String) async throws {
        guard let plugin = plugins.first(where: { $0.name == name }) else {
            throw BrowserAgentError("No plugin is called \(name). Plugins live in \(folderURL.path).")
        }
        guard let manifest = plugin.manifest else {
            throw BrowserAgentError("\(name) can't run: \(plugin.problem ?? "its manifest is unreadable").")
        }
        var record = registry.plugins[name] ?? Record()
        if record.approved != manifest.approvalKey {
            guard await askConsent(manifest, corePluginConsentLines(manifest: manifest)) else {
                throw BrowserAgentError("\(manifest.title) wasn't approved.")
            }
            record.approved = manifest.approvalKey
        }
        record.enabled = true
        registry.plugins[name] = record
        saveRegistry()
        reload()
        if let host = hosts[name] {
            _ = await host.waitUntilReady()
        }
    }

    /// Turns a plugin off: everything it added goes at once.
    func disable(_ name: String) {
        registry.plugins[name, default: Record()].enabled = false
        saveRegistry()
        reload()
    }

    /// The command bar's rows for plugin commands whose title holds the text.
    func commandSuggestions(matching query: String) -> [BrowserCommandSuggestion] {
        let wanted = query.lowercased()
        return commands.filter { wanted.isEmpty || $0.command.title.lowercased().contains(wanted) }.prefix(6).map {
            var suggestion = BrowserCommandSuggestion(
                kind: .command,
                displayText: $0.command.title,
                detailText: $0.plugin.title,
                resolvedURLString: Self.commandURLPrefix + $0.key,
            )
            suggestion.isAction = true
            suggestion.pluginSymbol = $0.command.icon ?? "puzzlepiece"
            return suggestion
        }
    }

    // MARK: Asking plugins

    /// Runs a plugin's command. A command with a view shows it; one without runs and answers.
    @discardableResult func run(plugin name: String, command commandName: String, tabID: String? = nil) async throws
        -> Any
    {
        guard let manifest = active.first(where: { $0.name == name }),
              let command = manifest.commands.first(where: { $0.name == commandName })
        else { throw BrowserAgentError("\(name) has no command \(commandName), or it is off.") }
        guard let host = hosts[name] else { throw BrowserAgentError("\(manifest.title) isn't running.") }
        _ = await host.waitUntilReady()
        var context = [String: Any]()
        if let tabID, let tab = tab(withID: tabID) {
            context["tab"] = tab
        }
        if let view = command.view {
            let node = try await render(plugin: name, view: view, context: context)
            presentView(name, view, command.title, node)
            return ["view": view, "kind": node.kind, "nodes": Self.count(node)]
        }
        return try await host.call(BrowserPluginAnswer(["command": commandName, "context": context])).value
    }

    /// Asks the plugin for its view, after running `handler` with `args` when an action was used.
    func render(
        plugin name: String,
        view: String,
        handler: String? = nil,
        args: Any? = nil,
        context: [String: Any] = [:],
    ) async throws -> CorePluginNode {
        guard let host = hosts[name] else { throw BrowserAgentError("\(name) isn't running.") }
        var payload: [String: Any] = ["view": view, "context": context]
        if let handler { payload["handler"] = handler }
        if let args { payload["args"] = args }
        let answer = try await host.call(BrowserPluginAnswer(payload)).value
        let data = try JSONSerialization.data(withJSONObject: answer, options: [.fragmentsAllowed])
        return try corePluginReadView(json: String(decoding: data, as: UTF8.self))
    }

    /// Asks every running plugin with this decide hook, in order, at most 250 ms each; the first decision wins.
    func decide(_ event: String, url: String) -> CorePluginDecision? {
        for plugin in active where plugin.hooks.contains(event) {
            guard let host = hosts[plugin.name], host.isRunning else { continue }
            let answer = host.callNow(["decide": event, "event": ["url": url]], timeout: .milliseconds(250))
            guard let answer,
                  let data = try? JSONSerialization.data(withJSONObject: answer, options: [.fragmentsAllowed])
            else { continue }
            let decision = corePluginDecision(answer: String(decoding: data, as: UTF8.self))
            if decision.kind != "none" {
                log(plugin.name, "decided \(decision.kind) for \(event) \(url)")
                return decision
            }
        }
        return nil
    }

    // MARK: Settings

    func value(_ plugin: String, _ setting: CorePluginSetting) -> Any {
        switch setting.kind {
        case "toggle": registry.plugins[plugin]?.toggles[setting.key] ?? setting.defaultOn
        case "secret": Self.keychainRead(
                service: BrowserRuntimeIdentity.keychainService("OpenArc plugin setting \(plugin)"),
                account: setting.key,
            ) ?? ""
        default: registry.plugins[plugin]?.values[setting.key] ?? setting.defaultText ?? ""
        }
    }

    func setValue(_ plugin: String, _ setting: CorePluginSetting, _ value: Any) {
        switch setting.kind {
        case "toggle": registry.plugins[plugin, default: Record()].toggles[setting.key] = value as? Bool ?? false
        case "secret": Self.keychainWrite(
                service: BrowserRuntimeIdentity.keychainService("OpenArc plugin setting \(plugin)"),
                account: setting.key,
                value: value as? String ?? "",
            )
        default: registry.plugins[plugin, default: Record()].values[setting.key] = value as? String ?? ""
        }
        saveRegistry()
    }

    private func loadRegistry() {
        guard let data = try? Data(contentsOf: registryURL),
              let decoded = try? JSONDecoder().decode(Registry.self, from: data)
        else { return }
        registry = decoded
    }

    private func saveRegistry() {
        try? FileManager.default.createDirectory(at: dataURL, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        if let data = try? encoder.encode(registry) {
            try? data.write(to: registryURL, options: .atomic)
        }
    }

    private func shouldRun(_ plugin: BrowserPlugin) -> Bool {
        guard let manifest = plugin.manifest, let record = registry.plugins[plugin.name] else { return false }
        return record.enabled && record.approved == manifest.approvalKey
    }

    private func startHost(_ plugin: BrowserPlugin) {
        guard let manifest = plugin.manifest, let main = manifest.main else { return }
        guard let hostURL else {
            setProblem(plugin.name, "openarc-plugin-host isn't in this build")
            return
        }
        do {
            let argv = try corePluginLaunchCommand(
                platform: .mac,
                request: CorePluginLaunchRequest(
                    host: hostURL.path,
                    pluginFolder: plugin.folder.resolvingSymlinksInPath().path,
                    main: main,
                    memoryMb: 128,
                ),
            )
            let host = try BrowserPluginHost(name: plugin.name, argv: argv)
            let name = plugin.name
            host.onRequest = { [weak self, weak host] id, method, params in
                guard let self, let host, host.isRunning, hosts[name] === host else { return }
                answer(host, id, method, params)
            }
            host.onLog = { [weak self] level, text in self?.log(name, "\(level): \(text)") }
            host.onExit = { [weak self, weak host] status in
                guard let self, let host, hosts[name] === host else { return }
                hosts[name] = nil
                subscriptions[name] = nil
                setProblem(name, "its host stopped (status \(status))")
                changes.send()
            }
            hosts[plugin.name] = host
            setProblem(plugin.name, nil)
        } catch {
            setProblem(plugin.name, "\(error)")
        }
    }

    private func stopHost(_ name: String) {
        if hosts[name] != nil { closeViews(name) }
        hosts.removeValue(forKey: name)?.stop()
        subscriptions[name] = nil
    }

    private func setProblem(_ name: String, _ problem: String?) {
        if let index = plugins.firstIndex(where: { $0.name == name }), plugins[index].manifest != nil {
            plugins[index].problem = problem
        }
    }

    private func log(_ name: String, _ line: String) {
        var lines = logs[name] ?? []
        lines.append(line)
        logs[name] = Array(lines.suffix(200))
    }

    // MARK: Requests

    private func answer(_ host: BrowserPluginHost, _ id: Int, _ method: String, _ params: String) {
        let name = host.name
        guard let manifest = active.first(where: { $0.name == name }) else { return }
        let verdict = corePluginCheckRequest(manifest: manifest, method: method, params: params)
        guard verdict.allowed else {
            log(name, "refused \(method): \(verdict.reason)")
            host.send(["id": id, "error": "refused: \(verdict.reason)"])
            return
        }
        let arguments = (try? JSONSerialization.jsonObject(with: Data(params.utf8))) as? [String: Any] ?? [:]
        Task { @MainActor in
            // The main actor may have stopped or replaced this host while the request was queued.
            guard hosts[name] === host, host.isRunning else { return }
            do {
                let result = try await perform(name, manifest, method, arguments)
                host.send(["id": id, "result": result])
            } catch {
                host.send(["id": id, "error": "\(error)"])
            }
        }
    }

    private func perform(
        _ name: String,
        _ manifest: CorePluginManifest,
        _ method: String,
        _ params: [String: Any],
    ) async throws -> Any {
        let key = params["key"] as? String ?? ""
        switch method {
        case "ui.toast":
            let text = String((params["text"] as? String ?? "").prefix(500))
            lastToast[name] = text
            showToast(manifest.title, text)
            return ["ok": true]
        case "ui.refresh":
            refreshView(name, params["view"] as? String ?? "")
            return ["ok": true]
        case "settings.get":
            guard let setting = manifest.settings.first(where: { $0.key == key }) else {
                throw BrowserAgentError("No setting is called \(key).")
            }
            return ["value": value(name, setting)]
        case "tabs.list":
            return allTabs()
        case "tabs.open":
            let urls = (params["urls"] as? [String] ?? []).compactMap(URL.init(string:))
            guard let model = models().first else { throw BrowserAgentError("No window is open.") }
            return ["tabs": urls.compactMap { model.openURLInBackgroundTab($0) }]
        case "tabs.group":
            let ids = params["tabs"] as? [String] ?? []
            guard let model = models()
                .first(where: { model in ids.allSatisfy { id in model.tabs.contains { $0.id == id } } }),
                let spaceID = model.tabs.first(where: { $0.id == ids.first })?.spaceID,
                model.supportsTodayFolders
            else { throw BrowserAgentError("Those tabs aren't in one window that has folders.") }
            return ["group": model.createTodayFolder(tabIDs: ids, inSpaceID: spaceID) as Any? ?? NSNull()]
        case "tabs.move":
            let ids = params["tabs"] as? [String] ?? []
            let index = params["index"] as? Int ?? 0
            guard let model = models()
                .first(where: { model in ids.allSatisfy { id in model.tabs.contains { $0.id == id } } }),
                let tab = model.tabs.first(where: { $0.id == ids.first })
            else { throw BrowserAgentError("Those tabs aren't in one window.") }
            if ids.count == 1 {
                model.moveTab(withID: tab.id, toPlacement: tab.placement, atSectionIndex: index)
            } else {
                model.moveTabs(withIDs: Set(ids), toPlacement: tab.placement, atSectionIndex: index)
            }
            return ["ok": true]
        case "state.subscribe":
            subscriptions[name] = Set(params["topics"] as? [String] ?? [])
            observeTabs()
            return ["ok": true]
        case "storage.get":
            return ["value": storage(name)[key] ?? NSNull() as Any]
        case "storage.set":
            var all = storage(name)
            all[key] = params["value"] ?? NSNull()
            try saveStorage(name, all)
            return ["ok": true]
        case "storage.delete":
            var all = storage(name)
            all[key] = nil
            try saveStorage(name, all)
            return ["ok": true]
        case "secrets.get":
            return ["value": Self.keychainRead(service: secretsService(name), account: key) as Any? ?? NSNull()]
        case "secrets.set":
            Self.keychainWrite(service: secretsService(name), account: key, value: params["value"] as? String ?? "")
            return ["ok": true]
        case "secrets.delete":
            Self.keychainWrite(service: secretsService(name), account: key, value: nil)
            return ["ok": true]
        case "net.fetch":
            return try await fetch(params, manifest: manifest)
        default:
            throw BrowserAgentError("\(method) isn't available.")
        }
    }

    /// A plugin's own Keychain items: a copy with a runtime suffix keeps its own, as its settings' secrets do.
    private func secretsService(_ name: String) -> String {
        BrowserRuntimeIdentity.keychainService("OpenArc plugin \(name)")
    }

    private func tab(withID id: String) -> [String: Any]? {
        allTabs().first { $0["id"] as? String == id }
    }

    private func allTabs() -> [[String: Any]] {
        models().enumerated().flatMap { window, model in
            model.tabs.map { tab in
                [
                    "id": tab.id,
                    "window": window,
                    "title": tab.displayTitle,
                    "url": tab.urlString,
                    "pinned": tab.placement != .temporary,
                    "active": model.currentTab?.id == tab.id,
                ] as [String: Any]
            }
        }
    }

    /// Sends tab and navigation events to the plugins that asked for them.
    private func observeTabs() {
        for model in models() where tabObservers[ObjectIdentifier(model)] == nil {
            tabObservers[ObjectIdentifier(model)] = model.$tabs
                .debounce(for: .milliseconds(100), scheduler: DispatchQueue.main)
                .sink { [weak self] _ in self?.sendTabEvents() }
        }
    }

    private func sendTabEvents() {
        let tabs = allTabs()
        var navigations = [[String: Any]]()
        for tab in tabs {
            guard let id = tab["id"] as? String, let url = tab["url"] as? String else { continue }
            if lastURLs[id] != url {
                if lastURLs[id] != nil { navigations.append(["tabId": id, "url": url, "title": tab["title"] ?? ""]) }
                lastURLs[id] = url
            }
        }
        for (name, topics) in subscriptions {
            guard let host = hosts[name] else { continue }
            if topics.contains("tabs") {
                host.send(["event": "tabs", "data": ["tabs": tabs]])
            }
            if topics.contains("navigation") {
                for navigation in navigations {
                    host.send(["event": "navigation", "data": navigation])
                }
            }
        }
    }

    // MARK: Storage, secrets, network

    private func storageURL(_ name: String) -> URL {
        dataURL.appendingPathComponent(name, isDirectory: true).appendingPathComponent("storage.json")
    }

    private func storage(_ name: String) -> [String: Any] {
        (try? Data(contentsOf: storageURL(name)))
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } ?? [:]
    }

    private func saveStorage(_ name: String, _ values: [String: Any]) throws {
        let data = try JSONSerialization.data(withJSONObject: values, options: [.fragmentsAllowed])
        guard data.count <= 2 << 20 else { throw BrowserAgentError("A plugin's storage holds at most 2 MB.") }
        try FileManager.default.createDirectory(
            at: storageURL(name).deletingLastPathComponent(),
            withIntermediateDirectories: true,
        )
        try data.write(to: storageURL(name), options: .atomic)
    }

    private func fetch(_ params: [String: Any], manifest: CorePluginManifest) async throws -> [String: Any] {
        guard let url = URL(string: params["url"] as? String ?? "") else { throw BrowserAgentError("Bad address.") }
        var request = URLRequest(url: url, timeoutInterval: 30)
        request.httpMethod = (params["method"] as? String ?? "GET").uppercased()
        for (field, value) in params["headers"] as? [String: String] ?? [:] {
            request.setValue(value, forHTTPHeaderField: field)
        }
        if let body = params["body"] as? String { request.httpBody = Data(body.utf8) }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.urlCache = nil
        let redirects = BrowserPluginRedirects(manifest: manifest)
        guard redirects.permits(request.url) else { throw BrowserAgentError("refused: outside permissions.network") }
        let session = URLSession(configuration: configuration)
        defer { session.finishTasksAndInvalidate() }
        let (data, response) = try await session.data(for: request, delegate: redirects)
        guard !redirects.refused, redirects.permits(response.url) else {
            throw BrowserAgentError("refused: outside permissions.network")
        }
        guard data.count <= 8 << 20 else { throw BrowserAgentError("The answer is over 8 MB.") }
        let http = response as? HTTPURLResponse
        var headers = [String: String]()
        for (field, value) in http?.allHeaderFields ?? [:] {
            headers["\(field)".lowercased()] = "\(value)"
        }
        return ["status": http?.statusCode ?? 0, "headers": headers, "body": String(decoding: data, as: UTF8.self)]
    }
}

// MARK: - BrowserPluginRedirects

/// One delegate per request. Returning nil stops the redirect but can still deliver a 3xx response, so the
/// caller also checks whether a redirect was refused before handing any headers or data to the plugin.
final class BrowserPluginRedirects: NSObject, URLSessionTaskDelegate {
    private let manifest: CorePluginManifest
    private let denied = OSAllocatedUnfairLock(initialState: false)

    var refused: Bool { denied.withLock { $0 } }

    init(manifest: CorePluginManifest) {
        self.manifest = manifest
    }

    func permits(_ url: URL?) -> Bool {
        guard let url, let params = try? JSONEncoder().encode(["url": url.absoluteString]) else { return false }
        return corePluginCheckRequest(
            manifest: manifest,
            method: "net.fetch",
            params: String(decoding: params, as: UTF8.self),
        ).allowed
    }

    func redirect(_ request: URLRequest) -> URLRequest? {
        guard !refused, permits(request.url) else {
            denied.withLock { $0 = true }
            return nil
        }
        return request
    }

    func urlSession(
        _: URLSession,
        task _: URLSessionTask,
        willPerformHTTPRedirection _: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping @Sendable (URLRequest?) -> Void,
    ) {
        completionHandler(redirect(request))
    }
}
