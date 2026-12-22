// BrowserDevToolsPipe.swift

import Darwin
import Foundation

/// A Chromium browser started with `--remote-debugging-pipe`: DevTools commands go to its descriptor 3 and answers
/// come from 4, each a JSON message ended by a zero byte. No port is opened, so no other process can drive it.
@MainActor final class BrowserDevToolsPipe {
    enum Failure: Error, Equatable {
        case notStarted(Int32)
        case ended
        case timedOut(String)
        case refused(String)
    }

    let processIdentifier: pid_t
    /// The session of the page the person sees: once they close it, everything asked fails.
    var page: String?

    private let input: FileHandle
    private let output: FileHandle
    private let temporaryFolder: URL
    private var buffer = Data()
    private var ended = false
    private var nextID = 0
    private var waiting = [Int: CheckedContinuation<Data, any Error>]()

    /// `temporaryFolder` is deleted once the browser has ended.
    init(executable: URL, arguments: [String], temporaryFolder: URL) throws {
        self.temporaryFolder = temporaryFolder
        let commands = Pipe()
        let answers = Pipe()
        self.input = commands.fileHandleForWriting
        self.output = answers.fileHandleForReading
        // A browser that ended must not take OpenArc with it at the next write.
        _ = fcntl(input.fileDescriptor, F_SETNOSIGPIPE, 1)
        self.processIdentifier = try Self.spawn(
            executable, arguments,
            reading: commands.fileHandleForReading.fileDescriptor, writing: answers.fileHandleForWriting.fileDescriptor,
        )
        try? commands.fileHandleForReading.close()
        try? answers.fileHandleForWriting.close()
        output.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            if data.isEmpty { handle.readabilityHandler = nil }
            Task { @MainActor in self?.receive(data) }
        }
    }

    /// Splits `buffer` at zero bytes and leaves the unfinished rest in it.
    static func messages(in buffer: inout Data) -> [Data] {
        var messages = [Data]()
        while let end = buffer.firstIndex(of: 0) {
            messages.append(Data(buffer[buffer.startIndex..<end]))
            buffer = Data(buffer[buffer.index(after: end)...])
        }
        return messages
    }

    /// The browser answers for itself in the system's privacy checks, not as a part of OpenArc: macOS looks at the
    /// responsible process for access to passkeys.
    private static func spawn(
        _ executable: URL, _ arguments: [String], reading: Int32, writing: Int32,
    ) throws -> pid_t {
        var actions: posix_spawn_file_actions_t?
        var attributes: posix_spawnattr_t?
        posix_spawn_file_actions_init(&actions)
        posix_spawnattr_init(&attributes)
        defer {
            posix_spawn_file_actions_destroy(&actions)
            posix_spawnattr_destroy(&attributes)
        }
        // Copies above 4 first, so neither end is overwritten while the other moves to its place.
        let commands = fcntl(reading, F_DUPFD_CLOEXEC, 10)
        let answers = fcntl(writing, F_DUPFD_CLOEXEC, 10)
        defer {
            Darwin.close(commands)
            Darwin.close(answers)
        }
        posix_spawn_file_actions_adddup2(&actions, commands, 3)
        posix_spawn_file_actions_adddup2(&actions, answers, 4)
        for descriptor: Int32 in 0...2 {
            posix_spawn_file_actions_addopen(&actions, descriptor, "/dev/null", O_RDWR, 0)
        }
        posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSID))
        typealias Disclaim = @convention(c) (UnsafeMutablePointer<posix_spawnattr_t?>, Int32) -> Int32
        if let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_spawnattrs_setdisclaim") {
            _ = unsafeBitCast(symbol, to: Disclaim.self)(&attributes, 1)
        }
        var argv = ([executable.path] + arguments).map { strdup($0) } + [nil]
        // The person's own settings only: nothing OpenArc was started with reaches the other browser.
        let kept = ["HOME", "USER", "LOGNAME", "PATH", "TMPDIR", "LANG", "SHELL", "__CF_USER_TEXT_ENCODING"]
        var environment = ProcessInfo.processInfo
            .environment
            .filter { kept.contains($0.key) }
            .map { strdup("\($0.key)=\($0.value)") } + [nil]
        defer {
            argv.forEach { free($0) }
            environment.forEach { free($0) }
        }
        var pid: pid_t = 0
        let status = posix_spawn(&pid, executable.path, &actions, &attributes, &argv, &environment)
        guard status == 0 else { throw Failure.notStarted(status) }
        return pid
    }

    /// Sends a command and returns its `result`.
    func send(
        _ method: String, _ parameters: [String: Any] = [:], session: String? = nil, timeout: Duration,
    ) async throws -> [String: Any] {
        guard !ended else { throw Failure.ended }
        nextID += 1
        let id = nextID
        var message: [String: Any] = ["id": id, "method": method, "params": parameters]
        message["sessionId"] = session
        let data = try JSONSerialization.data(withJSONObject: message) + [0]
        let timer = Task { [weak self] in
            try await Task.sleep(for: timeout)
            self?.finish(id, with: .failure(Failure.timedOut(method)))
        }
        defer { timer.cancel() }
        let answer = try await withCheckedThrowingContinuation { continuation in
            waiting[id] = continuation
            do { try input.write(contentsOf: data) } catch { finish(id, with: .failure(Failure.ended)) }
        }
        let object = try JSONSerialization.jsonObject(with: answer) as? [String: Any]
        if let error = object?["error"] as? [String: Any] {
            throw Failure.refused(error["message"] as? String ?? method)
        }
        return object?["result"] as? [String: Any] ?? [:]
    }

    /// Asks the browser to quit, and ends it when it does not.
    func close() {
        guard !ended else { return reap() }
        try? input.write(contentsOf: Data(#"{"id":0,"method":"Browser.close"}"#.utf8) + [0])
        end()
        reap()
    }

    private func reap() {
        let pid = processIdentifier
        let folder = temporaryFolder
        Task.detached(priority: .utility) {
            var status: Int32 = 0
            for step in 0..<100 where waitpid(pid, &status, WNOHANG) == 0 {
                if step == 50 { kill(pid, SIGTERM) }
                if step == 99 { kill(pid, SIGKILL) }
                try? await Task.sleep(for: .milliseconds(100))
            }
            try? FileManager.default.removeItem(at: folder)
        }
    }

    private func receive(_ data: Data) {
        guard !data.isEmpty else { return end() }
        buffer.append(data)
        for message in Self.messages(in: &buffer) {
            guard let object = try? JSONSerialization.jsonObject(with: message) as? [String: Any] else { continue }
            if let id = object["id"] as? Int {
                finish(id, with: .success(message))
            } else if
                object["method"] as? String == "Target.detachedFromTarget",
                let session = (object["params"] as? [String: Any])?["sessionId"] as? String, session == page
            {
                end()
            }
        }
    }

    private func finish(_ id: Int, with result: Result<Data, any Error>) {
        waiting.removeValue(forKey: id)?.resume(with: result)
    }

    private func end() {
        ended = true
        for id in Array(waiting.keys) {
            finish(id, with: .failure(Failure.ended))
        }
    }
}
