// BrowserUserScripts.swift

import Combine
import CryptoKit
import Foundation

// MARK: - BrowserUserScripts

/// The person's userscripts: `<config>/scripts/*.user.js`, read by the core. CEF pages run them from one
/// generated extension, loaded into every profile but incognito; WebKit pages add them as user scripts; Chrome
/// engine pages run them as each document starts, and Ladybird pages once each document has loaded.
/// A change in the folder applies at once: the extension reloads and the next document runs the new code.
@MainActor final class BrowserUserScripts {
    /// The Chromium calls that load the extension; nil where pages don't run on Chromium.
    struct Engine {
        /// Starts loading the extension folder into a profile; false while the profile's extensions aren't up.
        var load: (_ profilePath: String, _ extensionPath: String) -> Bool
        /// The last load's `{"state", "error"}` as JSON.
        var status: (_ profilePath: String, _ extensionPath: String) -> String?
        var remove: (_ profilePath: String, _ extensionID: String) -> Void
    }

    static let shared = BrowserUserScripts()

    /// The scripts after each change, for WebKit pages.
    let changes = PassthroughSubject<[CoreUserScript], Never>()

    private(set) var scripts = [CoreUserScript]()
    private(set) var problems = [CoreUserScriptProblem]()
    /// How loading the extension went, by profile name: `loaded`, `loading`, `error: …`, `none`.
    private(set) var status = [String: String]()

    /// Where the generated extension lives: beside the engine's profiles, never in the config folder.
    private(set) var extensionURL = FileManager.default
        .temporaryDirectory
        .appendingPathComponent("OpenArc Userscripts/extension", isDirectory: true)

    var engine: Engine?

    /// The engine profiles to load the extension into: name and Chromium profile path.
    var profiles: () -> [(name: String, path: String)] = { [] }

    private var watcher: BrowserFolderWatcher?
    private var generation: UInt64 = 0
    private var lastFiles = [CoreUserScriptFile]()
    private var appliedGeneration = [String: UInt64]()
    private var hasStarted = false
    private var hasRead = false

    /// Chromium's id for the extension, from its folder's path, so lists of the person's extensions leave it out.
    var extensionID: String { Self.chromiumExtensionID(path: extensionURL.path) }

    var folderURL: URL { BrowserConfigFolder.folder("scripts") }

    /// The id Chromium gives an unpacked extension: the SHA-256 of its path, first 16 bytes, each nibble a letter
    /// from a to p.
    static func chromiumExtensionID(path: String) -> String {
        let digest = SHA256.hash(data: Data(path.utf8))
        let letters = Array("abcdefghijklmnop")
        return String(digest.prefix(16).flatMap { [letters[Int($0 >> 4)], letters[Int($0 & 0xF)]] })
    }

    func start(extensionURL: URL) {
        guard !hasStarted else { return }
        hasStarted = true
        self.extensionURL = extensionURL
        generation = UInt64(Date().timeIntervalSince1970)
        reload()
        watcher = BrowserFolderWatcher(folder: folderURL) { [weak self] in self?.reload() }
    }

    /// Reads the folder again; changes go to the pages and the engine.
    func reload() {
        let files = BrowserConfigFolder.textFiles(in: folderURL).map { CoreUserScriptFile(
            fileName: $0.name,
            contents: $0.contents,
        ) }
        guard files != lastFiles || !hasRead else { return }
        hasRead = true
        lastFiles = files
        generation += 1
        let folder = coreUserscriptsReadFolder(files: files, generation: generation)
        scripts = folder.scripts
        problems = folder.problems
        writeExtension(folder.extensionFiles)
        changes.send(scripts)
        applyToEngine()
    }

    /// Loads the current extension into each profile that hasn't got it yet, or removes it when no script runs.
    func applyToEngine() {
        guard let engine else { return }
        let hasExtension = FileManager.default
            .fileExists(atPath: extensionURL.appendingPathComponent("manifest.json").path)
        for profile in profiles() where appliedGeneration[profile.path] != generation {
            appliedGeneration[profile.path] = generation
            if hasExtension {
                load(into: profile, generation: generation, attempt: 0)
            } else {
                engine.remove(profile.path, extensionID)
                status[profile.name] = "none"
            }
        }
    }

    /// The code a page runs where no extension carries the scripts: as a document starts (the Chrome engine), or
    /// once it has loaded (Ladybird). Each checks its rules against the page's address itself.
    func pageScripts(mainFrame: Bool, documentLoaded: Bool) -> [String] {
        scripts.filter { mainFrame || !$0.mainFrameOnly }
            .map { documentLoaded ? $0.loadedSource : $0.documentStartSource }
    }

    // MARK: Installing

    /// Saves a script the `openarc` tool sent; the folder's watcher applies it.
    func install(source: String, name: String?) throws -> (CoreUserScriptInstall, URL) {
        let install = try coreUserscriptPrepareInstall(source: source, name: name)
        let url = folderURL.appendingPathComponent(install.fileName)
        try Data(source.utf8).write(to: url, options: .atomic)
        reload()
        return (install, url)
    }

    func uninstall(name: String) throws -> URL {
        reload()
        guard let fileName = coreUserscriptFileFor(scripts: scripts, name: name) else {
            throw BrowserAgentError("No installed script is called \(name). openarc scripts list shows them.")
        }
        let url = folderURL.appendingPathComponent(fileName)
        try FileManager.default.removeItem(at: url)
        reload()
        return url
    }

    private func load(into profile: (name: String, path: String), generation: UInt64, attempt: Int) {
        guard generation == self.generation else { return }
        guard let engine, engine.load(profile.path, extensionURL.path) else {
            // The profile's extension system may not be up yet.
            status[profile.name] = "loading"
            if attempt < 20 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
                    self?.load(into: profile, generation: generation, attempt: attempt + 1)
                }
            } else {
                status[profile.name] = "error: the engine didn't take the extension"
            }
            return
        }
        status[profile.name] = "loading"
        poll(profile, generation: generation, attempt: 0)
    }

    private func poll(_ profile: (name: String, path: String), generation: UInt64, attempt: Int) {
        guard generation == self.generation else { return }
        let json = engine?.status(profile.path, extensionURL.path) ?? ""
        let answer = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] ?? [:]
        let state = answer["state"] as? String ?? "none"
        switch state {
        case "loaded":
            status[profile.name] = "loaded"
        case "error":
            status[profile.name] = "error: " + (answer["error"] as? String ?? "")
        default:
            if attempt < 40 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
                    self?.poll(profile, generation: generation, attempt: attempt + 1)
                }
            }
        }
    }

    /// Writes the extension's files in place, so its path (and so its id) never changes, and removes old ones.
    private func writeExtension(_ files: [CoreGeneratedFile]) {
        let fileManager = FileManager.default
        if files.isEmpty {
            try? fileManager.removeItem(at: extensionURL)
            return
        }
        try? fileManager.createDirectory(
            at: extensionURL.appendingPathComponent("scripts"),
            withIntermediateDirectories: true,
        )
        var kept = Set<String>()
        for file in files {
            let url = extensionURL.appendingPathComponent(file.path)
            kept.insert(url.standardizedFileURL.path)
            try? Data(file.contents.utf8).write(to: url, options: .atomic)
        }
        let scriptsFolder = extensionURL.appendingPathComponent("scripts")
        for name in (try? fileManager.contentsOfDirectory(atPath: scriptsFolder.path)) ?? [] {
            let url = scriptsFolder.appendingPathComponent(name)
            if !kept.contains(url.standardizedFileURL.path) {
                try? fileManager.removeItem(at: url)
            }
        }
    }
}
