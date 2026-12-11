// BrowserUserScripts.swift

import Combine
import CryptoKit
import Foundation

// MARK: - BrowserUserScripts

/// The person's userscripts: `<config>/scripts/*.user.js`, read by the core. WebKit pages add them as user scripts;
/// Chrome engine pages run them as each document starts, and Ladybird pages once each document has loaded. A change
/// in the folder applies at once: the next document runs the new code.
@MainActor final class BrowserUserScripts {
    static let shared = BrowserUserScripts()

    /// The scripts after each change, for WebKit pages.
    let changes = PassthroughSubject<[CoreUserScript], Never>()

    private(set) var scripts = [CoreUserScript]()
    private(set) var problems = [CoreUserScriptProblem]()

    /// Where earlier versions wrote an extension that carried the scripts into Chromium profiles, beside the engine's
    /// profiles. The folder goes, and the extension leaves each profile it was loaded into
    /// (`removeLeftoverExtension`), or its scripts would run twice on the Chrome engine.
    private(set) var extensionURL = FileManager.default
        .temporaryDirectory
        .appendingPathComponent("OpenArc Userscripts/extension", isDirectory: true)

    /// Removes an extension by id from a Chromium profile path: false while the profile's extensions aren't up, or
    /// when the profile has no such extension. Nil where Chromium does not run.
    var removeExtension: ((_ profilePath: String, _ extensionID: String) -> Bool)?

    /// The Chromium profiles: name and profile path.
    var profiles: () -> [(name: String, path: String)] = { [] }

    private var watcher: BrowserFolderWatcher?
    private var generation: UInt64 = 0
    private var lastFiles = [CoreUserScriptFile]()
    private var cleanedProfiles = Set<String>()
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
        try? FileManager.default.removeItem(at: extensionURL)
        generation = UInt64(Date().timeIntervalSince1970)
        reload()
        watcher = BrowserFolderWatcher(folder: folderURL) { [weak self] in self?.reload() }
    }

    /// Reads the folder again; changes go to the pages.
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
        changes.send(scripts)
    }

    /// Takes the extension earlier versions loaded out of each profile, once per profile and launch. A profile's
    /// extensions come up a moment after its first window, so a refusal is tried again a few times.
    func removeLeftoverExtension() {
        for profile in profiles() where cleanedProfiles.insert(profile.path).inserted {
            removeLeftoverExtension(from: profile.path, attempt: 0)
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

    private func removeLeftoverExtension(from profilePath: String, attempt: Int) {
        guard let removeExtension, !removeExtension(profilePath, extensionID), attempt < 10 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
            self?.removeLeftoverExtension(from: profilePath, attempt: attempt + 1)
        }
    }
}
