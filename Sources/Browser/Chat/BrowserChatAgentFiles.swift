// BrowserChatAgentFiles.swift

import CryptoKit
import Darwin
import Foundation

// MARK: - BrowserChatAgentFiles

/// The chat's own folder, apart from any other pi the person runs: `~/Library/Application Support/OpenArc/Chat`
/// (`Chat-<suffix>` for a copy started with `--runtime-suffix`). The agent keeps its settings, sign-in and
/// conversations there, and works in its `Files` folder.
struct BrowserChatAgentFiles {
    // MARK: Internal

    /// The account shown in Settings, kept beside the sign-in, which holds no name.
    struct Account: Codable, Equatable {
        var email: String?
    }

    static let openAIProvider = "openai"
    /// The model and reasoning level a new installation starts with; the agent keeps the person's own choice after.
    static let defaultModelID = "gpt-6.2-sol"
    static let defaultThinkingLevel = "medium"

    static var current: BrowserChatAgentFiles {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let suffix = BrowserRuntimeIdentity.suffix(arguments: ProcessInfo.processInfo.arguments)
        return BrowserChatAgentFiles(root: support.appendingPathComponent(
            "OpenArc/" + (suffix.map { "Chat-\($0)" } ?? "Chat"),
            isDirectory: true,
        ))
    }

    let root: URL

    /// pi's configuration folder (`--agent-dir`).
    var agentDirectory: URL {
        root.appendingPathComponent("Agent", isDirectory: true)
    }

    var sessionsDirectory: URL {
        root.appendingPathComponent("Conversations", isDirectory: true)
    }

    /// Where the agent's commands run and its files go.
    var workDirectory: URL {
        root.appendingPathComponent("Files", isDirectory: true)
    }

    /// The person's own skills for the chat, in the config folder next to their userscripts.
    var skillsDirectory: URL {
        BrowserConfigFolder.url.appendingPathComponent("skills", isDirectory: true)
    }

    /// The browser's socket for this window of the app's chats.
    var socketPath: String {
        // A socket path is short (104 bytes); the temporary folder keeps it short for any home folder.
        // Named by the folder, the same in every launch, so a new start replaces a socket left by a crash.
        let digest = SHA256.hash(data: Data(root.path.utf8)).prefix(6).map { String(format: "%02x", $0) }.joined()
        let name = "openarc-chat-\(getuid())-\(digest).sock"
        return (NSTemporaryDirectory() as NSString).appendingPathComponent(name)
    }

    var authFile: URL {
        agentDirectory.appendingPathComponent("auth.json")
    }

    var settingsFile: URL {
        agentDirectory.appendingPathComponent("settings.json")
    }

    /// Present while Fast is on.
    var fastModeFile: URL {
        agentDirectory.appendingPathComponent("openarc-fast")
    }

    /// The models the model menu lists, when the person changed them.
    var shownModelsFile: URL {
        root.appendingPathComponent("models.json")
    }

    var accountFile: URL {
        root.appendingPathComponent("account.json")
    }

    var indexFile: URL {
        root.appendingPathComponent("chats.json")
    }

    /// Whether the agent holds a ChatGPT sign-in.
    var isSignedIn: Bool {
        (readJSON(authFile)[Self.openAIProvider] as? [String: Any])?["refresh"] is String
    }

    var account: Account? {
        guard isSignedIn, let data = try? Data(contentsOf: accountFile) else { return nil }
        return try? JSONDecoder().decode(Account.self, from: data)
    }

    func makeDirectories() {
        for directory in [agentDirectory, sessionsDirectory, workDirectory] {
            try? FileManager.default.createDirectory(
                at: directory,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700],
            )
        }
    }

    /// The UUID OpenAI knows this installation by: the agent's own `deviceId` setting, made here when missing so
    /// the sign-in and the agent agree on it.
    func deviceID() throws -> UUID {
        makeDirectories()
        var settings = readJSON(settingsFile)
        if let value = settings["deviceId"] as? String, let id = UUID(uuidString: value) {
            return id
        }
        let id = UUID()
        settings["deviceId"] = id.uuidString.lowercased()
        try writeJSON(settings, to: settingsFile)
        return id
    }

    /// Gives the agent its starting model and reasoning level, unless it already keeps a model of its own.
    func writeDefaultModel() throws {
        makeDirectories()
        var settings = readJSON(settingsFile)
        if let kept = settings["defaultModel"] as? String {
            let provider = settings["defaultProvider"] as? String ?? Self.openAIProvider
            guard !BrowserChatModelList.supported(provider: provider, id: kept) else { return }
        } else {
            settings["defaultThinkingLevel"] = Self.defaultThinkingLevel
        }
        settings["defaultProvider"] = Self.openAIProvider
        settings["defaultModel"] = Self.defaultModelID
        try writeJSON(settings, to: settingsFile)
    }

    /// Makes the model and reasoning level the person picked last the ones the next chats start with.
    func saveDefaults(model: BrowserChatModelChoice?, thinkingLevel: String?) throws {
        makeDirectories()
        var settings = readJSON(settingsFile)
        if let model {
            settings["defaultProvider"] = model.provider
            settings["defaultModel"] = model.id
        }
        if let thinkingLevel {
            settings["defaultThinkingLevel"] = thinkingLevel
        }
        try writeJSON(settings, to: settingsFile)
    }

    /// Stores the sign-in where the agent reads it, keeping anything else the file holds.
    func save(_ credential: BrowserChatGPTCredential, account: Account) throws {
        makeDirectories()
        try withAuthLock {
            var auth = readJSON(authFile)
            let data = try JSONEncoder().encode(credential)
            auth[Self.openAIProvider] = try JSONSerialization.jsonObject(with: data)
            try writeJSON(auth, to: authFile)
        }
        try JSONEncoder().encode(account).write(to: accountFile, options: .atomic)
    }

    func signOut() throws {
        try withAuthLock {
            var auth = readJSON(authFile)
            guard auth.removeValue(forKey: Self.openAIProvider) != nil else { return }
            try writeJSON(auth, to: authFile)
        }
        try? FileManager.default.removeItem(at: accountFile)
    }

    /// Keep the agent's directory lock, including its 10-second stale threshold.
    func withAuthLock(_ body: () throws -> Void) throws {
        let deadline = ContinuousClock.now + .seconds(5)
        func wait() throws {
            guard ContinuousClock.now < deadline else { throw CocoaError(.fileLocking) }
            usleep(50000)
        }

        // Match ChatFiles in the core. Serialize stale checks and writes on a file that stays in place
        // even as auth.json and its lock directory are replaced.
        let gate = open(authFile.path + ".guard", O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0o600)
        guard gate >= 0 else { throw CocoaError(.fileLocking) }
        defer { close(gate) }
        while flock(gate, LOCK_EX | LOCK_NB) != 0 {
            guard errno == EWOULDBLOCK else { throw CocoaError(.fileLocking) }
            try wait()
        }

        let lock = authFile.path + ".lock"
        while mkdir(lock, 0o700) != 0 {
            guard errno == EEXIST else { throw CocoaError(.fileLocking) }
            let modified = (try? FileManager.default.attributesOfItem(atPath: lock)[.modificationDate]) as? Date
            if let modified, Date().timeIntervalSince(modified) > 10 {
                if rmdir(lock) == 0 { continue }
                guard errno == ENOENT else { throw CocoaError(.fileLocking) }
            }
            try wait()
        }
        defer { rmdir(lock) }
        try body()
    }

    // MARK: Private

    private func readJSON(_ url: URL) -> [String: Any] {
        guard let data = try? Data(contentsOf: url) else { return [:] }
        return (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
    }

    private func writeJSON(_ object: [String: Any], to url: URL) throws {
        let data = try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys])
        try data.write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }
}
