// main.swift

//
// `openarc`: drives a running OpenArc from a shell or an AI agent, over a local
// socket the app opens when Settings > Let agents control OpenArc is on.

import Darwin
import Foundation

// MARK: - AgentClientError

enum AgentClientError: Error, CustomStringConvertible {
    case message(String)

    var description: String {
        switch self {
        case .message(let text): text
        }
    }
}

// MARK: - AgentClient

final class AgentClient {
    private let descriptor: Int32
    private var pending = Data()
    private var nextID = 1

    init(path: String) throws {
        self.descriptor = socket(AF_UNIX, SOCK_STREAM, 0)
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard descriptor >= 0, bytes.count < MemoryLayout.size(ofValue: address.sun_path) else {
            throw AgentClientError.message("Can't use the socket at \(path).")
        }
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
        let didConnect = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(descriptor, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard didConnect == 0 else {
            throw AgentClientError.message(
                "OpenArc isn't reachable. Open it and turn on Settings > Let agents control OpenArc.",
            )
        }
    }

    deinit { close(descriptor) }

    func call(_ method: String, _ params: [String: Any] = [:]) throws -> Any {
        let id = nextID
        nextID += 1
        var params = params
        if params["session"] == nil, let session = agentSession {
            params["session"] = session
        }
        var data = try JSONSerialization.data(withJSONObject: ["id": id, "method": method, "params": params])
        data.append(0x0A)
        try data.withUnsafeBytes { buffer in
            var offset = 0
            while offset < buffer.count {
                let written = write(descriptor, buffer.baseAddress! + offset, buffer.count - offset)
                guard written > 0 else { throw AgentClientError.message("OpenArc closed the connection.") }
                offset += written
            }
        }
        var chunk = [UInt8](repeating: 0, count: 65536)
        while true {
            if let newline = pending.firstIndex(of: 0x0A) {
                let line = pending[pending.startIndex..<newline]
                let response = try JSONSerialization.jsonObject(with: Data(line)) as? [String: Any] ?? [:]
                pending.removeSubrange(pending.startIndex...newline)
                if let error = response["error"] as? String {
                    throw AgentClientError.message(error)
                }
                return response["result"] ?? NSNull()
            }
            let count = read(descriptor, &chunk, chunk.count)
            guard count > 0 else { throw AgentClientError.message("OpenArc closed the connection.") }
            pending.append(contentsOf: chunk[..<count])
        }
    }
}

/// The agent conversation this command belongs to, which keeps its own tabs (`core_agent_cli_session`).
let agentSession = coreAgentCliSession(variables: ProcessInfo.processInfo.environment)
    ?? (CommandLine.arguments.dropFirst().first == "mcp" ? UUID().uuidString : nil)

let socketPath: String = {
    if let path = ProcessInfo.processInfo.environment["OPENARC_AGENT_SOCKET"], !path.isEmpty { return path }
    return (NSHomeDirectory() as NSString).appendingPathComponent("Library/Application Support/OpenArc/agent.sock")
}()

// MARK: - Skill

func installSkill(into directory: String?) throws {
    // $HOME first, as other command line tools read it.
    let home = (ProcessInfo.processInfo.environment["HOME"].flatMap { $0.isEmpty ? nil : $0 } ?? NSHomeDirectory())
        as NSString
    let directories: [String]
    if let directory {
        directories = [(directory as NSString).expandingTildeInPath]
    } else {
        // Every agent found on this Mac: its own folder exists. Codex reads `~/.agents/skills`
        // too, so a second copy in its own folder would list the skill twice.
        let exists = { (marker: String) in FileManager.default.fileExists(atPath: home.appendingPathComponent(marker)) }
        let candidates = [
            (".agents", ".agents/skills"),
            (".claude", ".claude/skills"),
            (".codex", ".codex/skills"),
            (".cursor", ".cursor/skills"),
            (".config/opencode", ".config/opencode/skills"),
        ]
        directories = candidates.compactMap { marker, skills in
            guard exists(marker), marker != ".codex" || !exists(".agents") else { return nil }
            return home.appendingPathComponent(skills)
        }
    }
    guard !directories.isEmpty else {
        throw AgentClientError.message("No coding agent found. Pass --path <skills folder>.")
    }
    for directory in directories {
        let folder = (directory as NSString).appendingPathComponent("openarc")
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        let file = (folder as NSString).appendingPathComponent("SKILL.md")
        try Data(coreAgentCliInstalledSkill().utf8).write(to: URL(fileURLWithPath: file), options: .atomic)
        print(file)
    }
}

/// A path the app can use: the app's working folder is not the shell's.
func absolutePath(_ path: String) -> String {
    let expanded = (path as NSString).expandingTildeInPath
    if expanded.hasPrefix("/") { return (expanded as NSString).standardizingPath }
    return ((FileManager.default.currentDirectoryPath as NSString).appendingPathComponent(expanded) as NSString)
        .standardizingPath
}

// MARK: - MCP

/// The arguments with their paths made absolute: the app's working folder is not the shell's.
func absolutized(_ json: String, keys: [String]) throws -> [String: Any] {
    var arguments = try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] ?? [:]
    for key in keys {
        if let path = arguments[key] as? String {
            arguments[key] = absolutePath(path)
        } else if let paths = arguments[key] as? [String] {
            arguments[key] = paths.map(absolutePath)
        }
    }
    return arguments
}

/// The browser's answer as JSON text for the core.
func answerJSON(_ result: Any) throws -> String {
    try String(decoding: JSONSerialization.data(withJSONObject: result, options: .fragmentsAllowed), as: UTF8.self)
}

/// MCP on standard input and output. The Rust core (`agent_cli`) answers each line; the browser's socket stays here.
func runMCP() {
    var client: AgentClient?
    func send(_ line: String) {
        FileHandle.standardOutput.write(Data((line + "\n").utf8))
    }
    while let line = readLine(strippingNewline: true) {
        switch coreAgentMcpStep(line: line) {
        case .ignore:
            continue
        case .reply(let reply):
            send(reply)
        case .call(let id, let method, let arguments, let pathKeys, let showDiff):
            do {
                if client == nil {
                    client = try AgentClient(path: socketPath)
                }
                let result = try client!.call(method, absolutized(arguments, keys: pathKeys))
                try send(coreAgentMcpToolReply(id: id, result: answerJSON(result), showDiff: showDiff))
            } catch {
                // A lost connection reconnects on the next call.
                client = nil
                send(coreAgentMcpToolError(id: id, message: "\(error)"))
            }
        }
    }
}

// MARK: - Scripts

/// esbuild: `OPENARC_ESBUILD`, then `PATH`, then Homebrew's and npm's usual places, then a project's
/// `node_modules/.bin` above the script.
func findBundler(near script: String) -> String? {
    let environment = ProcessInfo.processInfo.environment
    var candidates = [String]()
    if let chosen = environment["OPENARC_ESBUILD"], !chosen.isEmpty { candidates.append(chosen) }
    for directory in (environment["PATH"] ?? "").split(separator: ":") {
        candidates.append("\(directory)/esbuild")
    }
    candidates += [
        "/opt/homebrew/bin/esbuild",
        "/usr/local/bin/esbuild",
        NSHomeDirectory() + "/.npm-global/bin/esbuild",
    ]
    var folder = (script as NSString).deletingLastPathComponent
    while folder.count > 1 {
        candidates.append((folder as NSString).appendingPathComponent("node_modules/.bin/esbuild"))
        folder = (folder as NSString).deletingLastPathComponent
    }
    return candidates.first { FileManager.default.isExecutableFile(atPath: $0) }
}

/// The script as the browser takes it: the header, then the bundle when the file needs one.
func preparedScript(at path: String) throws -> String {
    let path = absolutePath(path)
    guard let source = try? String(contentsOfFile: path, encoding: .utf8) else {
        throw AgentClientError.message("Can't read \(path).")
    }
    let plan = coreAgentCliScriptPlan(path: path, source: source)
    if let error = plan.error { throw AgentClientError.message(error) }
    guard plan.needsBundling else { return coreAgentCliScriptSource(source: source, bundled: nil) }
    guard let bundler = findBundler(near: path) else {
        throw AgentClientError.message(
            "\(path) needs bundling (TypeScript or imports), and esbuild isn't installed: brew install esbuild, or npm install -g esbuild.",
        )
    }
    let process = Process()
    process.executableURL = URL(fileURLWithPath: bundler)
    process.arguments = plan.bundlerArguments
    process.currentDirectoryURL = URL(fileURLWithPath: (path as NSString).deletingLastPathComponent)
    let output = Pipe()
    let errors = Pipe()
    process.standardOutput = output
    process.standardError = errors
    try process.run()
    let bundled = output.fileHandleForReading.readDataToEndOfFile()
    let messages = errors.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    guard process.terminationStatus == 0 else {
        throw AgentClientError.message("esbuild couldn't build \(path):\n" + String(decoding: messages, as: UTF8.self))
    }
    return coreAgentCliScriptSource(source: source, bundled: String(decoding: bundled, as: UTF8.self))
}

// MARK: - Entry

// Native apps are Cua Driver's: a separate app with its own macOS permissions, where its installer puts it.
// Never forward a browser socket request to the driver.
if CommandLine.arguments.dropFirst().first == "computer" {
    guard let driver = coreAgentCliComputerDriver() else {
        FileHandle.standardError.write(Data(coreAgentCliComputerMissing().utf8))
        exit(127)
    }
    let arguments = [driver] + CommandLine.arguments.dropFirst(2)
    let strings = arguments.map { strdup($0) } + [nil]
    strings.withUnsafeBufferPointer { buffer in
        _ = execv(driver, buffer.baseAddress!)
    }
    FileHandle.standardError.write(Data("Cannot run \(driver).\n".utf8))
    exit(127)
}

signal(SIGPIPE, SIG_IGN)
// The Rust core (`agent_cli`) reads the command line and words the output.
switch coreAgentCliCommand(arguments: Array(CommandLine.arguments.dropFirst())) {
case .print(let text):
    print(text)
case .installSkill(let path):
    do {
        try installSkill(into: path)
    } catch {
        FileHandle.standardError.write(Data("\(error)\n".utf8))
        exit(1)
    }
case .mcp:
    runMCP()
case .request(let method, let params, let json, let showDiff, let pathKeys):
    do {
        let result = try AgentClient(path: socketPath).call(method, absolutized(params, keys: pathKeys))
        try print(
            coreAgentCliOutput(method: method, result: answerJSON(result), json: json, diff: showDiff),
            terminator: "",
        )
    } catch {
        FileHandle.standardError.write(Data("\(error)\n".utf8))
        exit(1)
    }
case .writeFile(let path, let contents):
    let path = absolutePath(path)
    guard !FileManager.default.fileExists(atPath: path) else {
        FileHandle.standardError.write(Data("\(path) already exists.\n".utf8))
        exit(1)
    }
    do {
        try Data(contents.utf8).write(to: URL(fileURLWithPath: path), options: .withoutOverwriting)
        print(path)
    } catch {
        FileHandle.standardError.write(Data("\(error.localizedDescription)\n".utf8))
        exit(1)
    }
case .script(let install, let path, let name, let url, let json):
    let method = install ? "scripts.install" : "scripts.test"
    do {
        var params: [String: Any] = try ["source": preparedScript(at: path)]
        if let name { params["name"] = name }
        if let url { params["url"] = url }
        let result = try AgentClient(path: socketPath).call(method, params)
        try print(
            coreAgentCliOutput(method: method, result: answerJSON(result), json: json, diff: false),
            terminator: "",
        )
    } catch {
        FileHandle.standardError.write(Data("\(error)\n".utf8))
        exit(1)
    }
case .failure(let message):
    FileHandle.standardError.write(Data("\(message)\n".utf8))
    exit(1)
}
