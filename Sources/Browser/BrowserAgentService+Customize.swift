// BrowserAgentService+Customize.swift

import Foundation

/// `openarc scripts`, `openarc themes` and `openarc plugins` from the command line.
extension BrowserAgentService {
    func plugins(_ method: String, _ params: [String: Any]) async throws -> Any {
        let plugins = BrowserPlugins.shared
        switch method {
        case "plugins.list":
            plugins.reload()
            return [
                "folder": plugins.folderURL.path,
                "plugins": plugins.plugins.map { plugin -> [String: Any] in
                    let manifest = plugin.manifest
                    return [
                        "name": plugin.name,
                        "title": manifest?.title ?? plugin.name,
                        "version": manifest?.version ?? "",
                        "enabled": plugins.isEnabled(plugin.name),
                        "running": plugins.isRunning(plugin.name),
                        "problem": plugin.problem ?? NSNull(),
                        "commands": manifest?.commands.map(\.name) ?? [],
                        "toolbar": manifest?.toolbar.map(\.id) ?? [],
                        "hooks": manifest?.hooks ?? [],
                        "consent": manifest.map { corePluginConsentLines(manifest: $0) } ?? [],
                        "lastToast": plugins.lastToast[plugin.name] ?? NSNull(),
                        "log": Array((plugins.logs[plugin.name] ?? []).suffix(20)),
                    ]
                },
            ]
        case "plugins.enable":
            let name = try requiredString(params, "name")
            try await plugins.enable(name)
            return ["enabled": name, "running": plugins.isRunning(name)]
        case "plugins.disable":
            let name = try requiredString(params, "name")
            plugins.disable(name)
            return ["disabled": name]
        case "plugins.run":
            let result = try await plugins.run(
                plugin: requiredString(params, "name"),
                command: requiredString(params, "command"),
            )
            return ["result": result]
        default:
            throw BrowserAgentError("Unknown command \(method). Run `openarc plugins help`.")
        }
    }

    func themes(_ method: String, _ params: [String: Any]) throws -> [String: Any] {
        let themes = BrowserChromeThemes.shared
        switch method {
        case "themes.list":
            themes.reload()
        case "themes.use":
            try themes.choose(params["name"] as? String)
        default:
            throw BrowserAgentError("Unknown command \(method). Run `openarc themes help`.")
        }
        // What the sidebar draws with now, so a check can see the theme took.
        let applied: [String: Any] = [
            "rowHeight": BrowserChromeLayout.sidebarRowHeight,
            "rowRadius": BrowserChromeLayout.sidebarRowCornerRadius,
            "rowFontSize": BrowserChromeLayout.sidebarRowFontSize,
            "hidden": BrowserChromeTheme.current.hiddenParts.sorted(),
        ]
        return [
            "folder": themes.themesFolder.path,
            "themes": themes.available,
            "active": themes.active?.name ?? NSNull(),
            "chosen": themes.chosenName ?? NSNull(),
            "problems": themes.problems,
            "applied": applied,
        ]
    }

    func scripts(_ method: String, _ params: [String: Any]) async throws -> [String: Any] {
        let scripts = BrowserUserScripts.shared
        switch method {
        case "scripts.list":
            scripts.reload()
            return [
                "folder": scripts.folderURL.path,
                "scripts": scripts.scripts.map(Self.describe),
                "problems": scripts.problems.map { ["file": $0.fileName, "message": $0.message] },
                "status": scripts.status,
            ]
        case "scripts.install":
            let (install, url) = try scripts.install(
                source: requiredString(params, "source"),
                name: params["name"] as? String,
            )
            // The engine reports its load a moment later.
            try? await Task.sleep(for: .milliseconds(800))
            return [
                "name": install.name,
                "slug": install.slug,
                "path": url.path,
                "warnings": install.warnings,
                "status": scripts.status,
            ]
        case "scripts.uninstall":
            let url = try scripts.uninstall(name: requiredString(params, "name"))
            return ["path": url.path, "status": scripts.status]
        case "scripts.test":
            return try await testScript(params)
        default:
            throw BrowserAgentError("Unknown command \(method). Run `openarc scripts help`.")
        }
    }

    private static func describe(_ script: CoreUserScript) -> [String: Any] {
        [
            "slug": script.slug,
            "name": script.name,
            "version": script.version,
            "file": script.fileName,
            "runAt": script.runAt,
            "world": script.isolatedWorld ? "isolated" : "page",
            "patterns": script.patterns,
            "warnings": script.warnings,
        ]
    }

    /// Opens the address in a background tab, runs the script's code once there and closes the tab again.
    private func testScript(_ params: [String: Any]) async throws -> [String: Any] {
        let source = try requiredString(params, "source")
        guard let address = (params["url"] as? String) ?? coreUserscriptTestUrl(source: source) else {
            throw BrowserAgentError("The script's @match has wildcards in its host; pass --url <address> to try it on.")
        }
        let warnings = try coreUserscriptPrepareInstall(source: source, name: nil).warnings
        let opened = try await handle(method: "open", params: ["url": address, "background": true]) as? [String: Any]
        guard let tabID = opened?["tab"] as? String else { throw BrowserAgentError("The test tab didn't open.") }
        defer { closeTestTab(tabID) }
        let model = try window([:])
        let answer = try await run(model, tabID, script: coreUserscriptTestHarness(source: source)) as? [String: Any]
        let url = model.tabs.first { $0.id == tabID }?.urlString ?? address
        return [
            "url": url,
            "ran": answer != nil,
            "matches": coreUserscriptRunsOn(source: source, url: url),
            "logs": answer?["logs"] as? [String] ?? [],
            "errors": answer?["errors"] as? [String] ?? [],
            "warnings": warnings,
        ]
    }

    private func closeTestTab(_ tabID: String) {
        for model in models() where model.tabs.contains(where: { $0.id == tabID }) {
            model.closeTab(id: tabID)
        }
    }
}
