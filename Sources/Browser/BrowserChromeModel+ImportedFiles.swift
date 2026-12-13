// BrowserChromeModel+ImportedFiles.swift

import AppKit
import ImageIO
import UniformTypeIdentifiers

// MARK: - BrowserChromeModel + Imported files

extension BrowserChromeModel {
    /// The items another browser keeps in files of its own beside its Chromium data: Boosts, link rules,
    /// shortcuts, archived tabs, Developer Mode sites and captures. Each kind the person chose comes in and adds
    /// a part to the import's result line, with what stayed behind and why. The files are only read.
    func importBrowserFiles(
        of source: BrowserBookmarkImportSource,
        items: Set<BrowserOnboardingImportItem>,
        locations: BrowserImportLocations,
        profiles: BrowserSidebarProfileChoice,
    ) async -> [String] {
        guard source == .arc, !items.isDisjoint(with: BrowserOnboardingImportItem.browserFileItems) else { return [] }
        let core = locations.core
        let read = await Task.detached(priority: .userInitiated) {
            BrowserImportedFiles(
                boosts: items.contains(.boosts) ? coreImportArcBoosts(locations: core) : nil,
                linkRules: items.contains(.linkRules) ? coreImportArcLinkRules(locations: core) : nil,
                shortcuts: items.contains(.shortcuts) ? coreImportArcShortcuts(locations: core) : nil,
                archive: items.contains(.archive) ? coreImportArcArchive(locations: core) : [],
                developerHosts: items.contains(.developerSites) ? coreImportArcDeveloperHosts(locations: core) : nil,
                captures: items.contains(.captures) ? coreImportArcCaptures(locations: core) : [],
            )
        }.value

        var parts = [String]()
        if let boosts = read.boosts {
            parts += importBoosts(boosts)
        }
        if let rules = read.linkRules {
            parts += importLinkRules(rules, profiles: profiles)
        }
        if let shortcuts = read.shortcuts {
            parts += importShortcuts(shortcuts)
        }
        if !read.archive.isEmpty, let count = await importArchivedTabs(read.archive), count > 0 {
            parts.append(BrowserStrings.onboardingImportCount(count, BrowserStrings.onboardingItemArchive))
        }
        if let hosts = read.developerHosts {
            let added = importDeveloperHosts(hosts)
            if added > 0 {
                parts.append(BrowserStrings.onboardingImportCount(added, BrowserStrings.onboardingItemDeveloperSites))
            }
        }
        if !read.captures.isEmpty {
            let added = await importCaptures(read.captures)
            if added > 0 {
                parts.append(BrowserStrings.onboardingImportCount(added, BrowserStrings.onboardingItemCaptures))
            }
        }
        return parts
    }

    /// New Boosts join the person's; one the browser brought before keeps its edits here.
    private func importBoosts(_ imported: CoreImportedBoosts) -> [String] {
        let known = Set(userPreferencesStore.boosts.map { $0.syncID.uppercased() })
        let added = imported.boosts.filter { !known.contains($0.syncId.uppercased()) }.map(BrowserBoost.init)
        guard !added.isEmpty else { return [] }
        userPreferencesStore.boosts += added
        let scripts = added.count { !$0.javaScript.isEmpty }
        let count = BrowserStrings.onboardingImportCount(added.count, BrowserStrings.onboardingItemBoosts)
        return [scripts > 0 ? BrowserStrings.importBoostsScriptsOff(count, scripts: scripts) : count]
    }

    /// Rules for a Space go to the imported Space of its title; rules already here are not added twice.
    private func importLinkRules(_ imported: CoreImportedLinkRules, profiles: BrowserSidebarProfileChoice) -> [String] {
        let profileID = profileDirectories?.windowProfile ?? BrowserProfile.defaultDirectoryName
        var skipped = Int(imported.skipped)
        var added = [BrowserLinkRoute]()
        var routes = userPreferencesStore.linkRoutes
        for rule in imported.rules {
            let destination: BrowserLinkRoute.Destination
            var spaceTitle: String?
            switch rule.destination {
            case .littleWindow:
                destination = .littleWindow
            case .space(let title, let directory):
                let folder = directory ?? BrowserProfile.defaultDirectoryName
                let matches = spaces.filter {
                    $0.title == coreTrimmedTitle(title: title) && spaceProfilesByID[$0.id] == profiles.targets[folder]
                }
                guard profiles.includes(folder), matches.count == 1, let space = matches.first else {
                    skipped += 1
                    continue
                }
                destination = .space(profileID: profileID, spaceID: space.id)
                spaceTitle = space.title
            }
            let match: BrowserLinkRoute.Match = rule.kind == .site ? .site : .contains
            guard !routes.contains(where: {
                $0.match == match && $0.pattern == rule.pattern && $0.destination == destination
            }) else { continue }
            let route = BrowserLinkRoute(
                match: match,
                pattern: rule.pattern,
                destination: destination,
                spaceTitle: spaceTitle,
            )
            routes.append(route)
            added.append(route)
        }
        if !added.isEmpty {
            userPreferencesStore.linkRoutes = routes
        }
        var parts = [String]()
        if !added.isEmpty {
            parts.append(BrowserStrings.onboardingImportCount(added.count, BrowserStrings.onboardingItemLinkRules))
        }
        if skipped > 0 {
            parts.append(BrowserStrings.importLinkRulesSkipped(skipped))
        }
        return parts
    }

    /// Each shortcut a command here has takes its key unless another command holds it.
    private func importShortcuts(_ imported: CoreImportedShortcuts) -> [String] {
        var set = 0
        var taken = 0
        for item in imported.shortcuts {
            guard let command = BrowserCommandID(rawValue: item.command) else { continue }
            let shortcut = BrowserKeyboardShortcut(item.shortcut)
            // Brought before: nothing to set again.
            guard shortcutStore.shortcut(for: command) != shortcut else { continue }
            if shortcutStore.setShortcut(shortcut, for: command) {
                set += 1
            } else {
                taken += 1
            }
        }
        var parts = [String]()
        if set > 0 {
            parts.append(BrowserStrings.onboardingImportCount(set, BrowserStrings.onboardingItemShortcuts))
        }
        if taken > 0 {
            parts.append(BrowserStrings.importShortcutsTaken(taken))
        }
        if !imported.unmapped.isEmpty {
            parts.append(BrowserStrings.importShortcutsUnmapped(imported.unmapped))
        }
        return parts
    }

    /// Archived tabs join this profile's archive; nil when it keeps none.
    private func importArchivedTabs(_ entries: [CoreTabArchiveEntry]) async -> Int? {
        guard canBrowseArchive, let store = sessionSnapshotStore as? BrowserSQLiteSessionStore,
              let added = try? await store.importArchiveEntries(entries)
        else { return nil }
        if added > 0 {
            noteArchiveChanged()
        }
        return added
    }

    /// Developer Mode's sites and the local servers turned out of it; returns how many sites came in.
    private func importDeveloperHosts(_ imported: CoreDeveloperModeHosts) -> Int {
        var hosts = userPreferencesStore.developerModeHosts
        let before = hosts.enabled.count
        hosts.enabled.formUnion(imported.enabled)
        hosts.disabledDefaults.formUnion(imported.disabledDefaults.filter { !hosts.enabled.contains($0) })
        guard hosts != userPreferencesStore.developerModeHosts else { return 0 }
        userPreferencesStore.developerModeHosts = hosts
        return hosts.enabled.count - before
    }

    /// Captures whose pictures read join the Library's; one taken at the same moment of the same page is
    /// there already.
    private func importCaptures(_ captures: [CoreImportedCapture]) async -> Int {
        guard let store = BrowserCaptureStore.shared else { return 0 }
        var known = Set(store.captures.map { "\(Int($0.createdAt.timeIntervalSince1970))|\($0.pageURL ?? "")" })
        let fresh = captures.filter { known.insert("\(Int($0.createdAt))|\($0.pageUrl ?? "")").inserted }
        let pictures = await Task.detached(priority: .userInitiated) {
            fresh.map { Self.pngData(contentsOf: URL(fileURLWithPath: $0.imagePath)) }
        }.value
        var added = 0
        for (capture, png) in zip(fresh, pictures) {
            guard let png else { continue }
            if store.save(
                png: png,
                kind: .image,
                pageURL: capture.pageUrl,
                title: capture.title,
                now: Date(timeIntervalSince1970: capture.createdAt),
            ) != nil {
                added += 1
            }
        }
        return added
    }

    /// A picture file as PNG: as it is when it is one, else drawn once through ImageIO.
    nonisolated static func pngData(contentsOf url: URL) -> Data? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        if data.starts(with: [0x89, 0x50, 0x4E, 0x47]) { return data }
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else { return nil }
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(output, UTType.png.identifier as CFString, 1, nil)
        else { return nil }
        CGImageDestinationAddImage(destination, image, nil)
        return CGImageDestinationFinalize(destination) ? output as Data : nil
    }

    // MARK: Exported Easels

    /// Easels exported from another browser (a folder or a ZIP), each pinned in the current Space; says what
    /// came of it.
    func importExportedEasels(at url: URL) async -> String {
        guard canCreateEasel else { return BrowserStrings.easelImportUnreadable }
        let path = url.path
        let now = Date().timeIntervalSinceReferenceDate
        let result = await Task.detached(priority: .userInitiated) {
            Result { try coreImportArcEasels(path: path, now: now) }
        }.value
        let easels: [CoreImportedEasel]
        switch result {
        case .success(let found): easels = found
        case .failure(CoreEaselImportError.Missing): return BrowserStrings.easelImportMissing
        case .failure: return BrowserStrings.easelImportUnreadable
        }
        for easel in easels {
            let document = BrowserEaselDocument(easel.document)
            for file in easel.files {
                easelStore.writeImage(file.data, named: file.fileName, easelID: document.id)
            }
            if let tabID = createEasel(document) {
                setUserTitleOverride(easel.title, forTabID: tabID)
            }
        }
        return BrowserStrings.easelImportResult(easels.count)
    }
}

// MARK: - BrowserImportedFiles

/// What was read off the main thread.
private struct BrowserImportedFiles {
    let boosts: CoreImportedBoosts?
    let linkRules: CoreImportedLinkRules?
    let shortcuts: CoreImportedShortcuts?
    let archive: [CoreTabArchiveEntry]
    let developerHosts: CoreDeveloperModeHosts?
    let captures: [CoreImportedCapture]
}

extension BrowserOnboardingImportItem {
    /// The items read from a browser's own files rather than its Chromium profile.
    static let browserFileItems: Set<Self> = [.boosts, .linkRules, .shortcuts, .archive, .developerSites, .captures]
}

// MARK: - BrowserEaselImportPanel

/// File ▸ Import Easel… and Settings' exported Easels row: pick an export, bring it in, say what came.
@MainActor enum BrowserEaselImportPanel {
    static func run(model: BrowserChromeModel, window: NSWindow?) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = true
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.zip, .folder]
        panel.prompt = BrowserStrings.settingsImport
        panel.message = BrowserStrings.easelImportChoose
        let finish: (NSApplication.ModalResponse) -> Void = { [weak model] response in
            guard response == .OK, let model, let url = panel.url else { return }
            Task { @MainActor in
                let result = await model.importExportedEasels(at: url)
                let alert = NSAlert()
                alert.messageText = BrowserStrings.settingsImportEasels
                alert.informativeText = result
                if let window { alert.beginSheetModal(for: window, completionHandler: nil) } else { alert.runModal() }
            }
        }
        if let window { panel.beginSheetModal(for: window, completionHandler: finish) }
        else { finish(panel.runModal()) }
    }
}
