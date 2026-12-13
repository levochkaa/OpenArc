// BrowserPluginHost.swift

import Darwin
import Foundation

// MARK: - BrowserPluginHost

/// One plugin's running main: `openarc-plugin-host` started from the argv the core gives for this platform's
/// sandbox, with a socket pair as its descriptor 3. Lines are newline-delimited JSON. Answers to the browser's
/// calls are matched on the reading thread, so a decide hook can be waited for without the main thread; the
/// plugin's requests and logs go to the main thread.
final class BrowserPluginHost: @unchecked Sendable {
    enum HostError: LocalizedError, CustomStringConvertible {
        case start(String)
        case stopped
        case timeout
        case plugin(String)

        var description: String {
            switch self {
            case .start(let message): message
            case .stopped: "The plugin isn't running."
            case .timeout: "The plugin didn't answer in time."
            case .plugin(let message): message
            }
        }

        var errorDescription: String? { description }
    }

    /// Accumulate one newline-delimited message. Count the delimiter even if it arrives in a later read.
    struct ReplyBuffer {
        static let limit = 8 << 20

        private var pending = Data()

        mutating func consume(_ bytes: ArraySlice<UInt8>, deliver: (Data) -> Void) -> Bool {
            var rest = bytes
            while !rest.isEmpty {
                let end = rest.firstIndex(of: 0x0A) ?? rest.endIndex
                guard end - rest.startIndex < Self.limit - pending.count else { return false }
                pending.append(contentsOf: rest[..<end])
                guard end < rest.endIndex else { break }
                deliver(pending)
                pending.removeAll(keepingCapacity: true)
                rest = rest[(end + 1)...]
            }
            return true
        }
    }

    let name: String
    /// A request from the plugin: its id, method and params as JSON text.
    var onRequest: @MainActor (_ id: Int, _ method: String, _ params: String) -> Void = { _, _, _ in }
    var onLog: @MainActor (_ level: String, _ text: String) -> Void = { _, _ in }
    var onExit: @MainActor (_ status: Int32) -> Void = { _ in }

    private let socket: Int32
    private let pid: pid_t
    private let lock = NSLock()
    private var nextCall = 1
    private var waiting = [Int: (Result<Any, HostError>) -> Void]()
    private var readyWaiters = [(Bool) -> Void]()
    private var isReady = false
    private var isClosed = false

    var isRunning: Bool {
        lock.withLock { !isClosed }
    }

    /// Starts the host. `argv[0]` is the executable.
    init(name: String, argv: [String]) throws {
        self.name = name
        var pair: [Int32] = [0, 0]
        guard socketpair(AF_UNIX, SOCK_STREAM, 0, &pair) == 0 else {
            throw HostError.start("Can't make the plugin's channel: \(String(cString: strerror(errno))).")
        }
        let (mine, theirs) = (pair[0], pair[1])
        _ = fcntl(mine, F_SETFD, FD_CLOEXEC)
        var actions: posix_spawn_file_actions_t?
        posix_spawn_file_actions_init(&actions)
        defer { posix_spawn_file_actions_destroy(&actions) }
        posix_spawn_file_actions_adddup2(&actions, theirs, 3)
        posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0)
        var attributes: posix_spawnattr_t?
        posix_spawnattr_init(&attributes)
        defer { posix_spawnattr_destroy(&attributes) }
        // Only 0, 1, 2 and the channel reach the host.
        posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_CLOEXEC_DEFAULT))
        posix_spawn_file_actions_addinherit_np(&actions, STDOUT_FILENO)
        posix_spawn_file_actions_addinherit_np(&actions, STDERR_FILENO)
        var cArguments = argv.map { strdup($0) } + [nil]
        defer { cArguments.forEach { free($0) } }
        var environment: [UnsafeMutablePointer<CChar>?] = [strdup("LANG=en_US.UTF-8"), nil]
        defer { environment.forEach { free($0) } }
        var child: pid_t = 0
        let status = posix_spawn(&child, argv[0], &actions, &attributes, &cArguments, &environment)
        close(theirs)
        guard status == 0 else {
            close(mine)
            throw HostError.start("Can't start the plugin's host: \(String(cString: strerror(status))).")
        }
        self.socket = mine
        self.pid = child
        let thread = Thread { [weak self] in self?.readLoop() }
        thread.name = "OpenArc plugin \(name)"
        thread.start()
    }

    deinit { stop() }

    /// Waits until the plugin's main has run, or `timeout` passes.
    func waitUntilReady(timeout: Duration = .seconds(5)) async -> Bool {
        await withCheckedContinuation { continuation in
            let once = BrowserPluginOnce { continuation.resume(returning: $0) }
            lock.withLock {
                if isReady || isClosed {
                    once.fire(isReady)
                } else {
                    readyWaiters.append { once.fire($0) }
                }
            }
            DispatchQueue.global().asyncAfter(deadline: .now() + timeout.seconds) { once.fire(false) }
        }
    }

    func send(_ object: [String: Any]) {
        guard var data = try? JSONSerialization.data(withJSONObject: object) else { return }
        data.append(0x0A)
        lock.withLock {
            guard !isClosed else { return }
            data.withUnsafeBytes { buffer in
                var offset = 0
                while offset < buffer.count {
                    let written = write(socket, buffer.baseAddress! + offset, buffer.count - offset)
                    if written <= 0 { break }
                    offset += written
                }
            }
        }
    }

    /// Asks the plugin (a command, a view, a decide hook) and waits for its answer.
    func call(_ message: BrowserPluginAnswer, timeout: Duration = .seconds(30)) async throws -> BrowserPluginAnswer {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<
            BrowserPluginAnswer,
            Error,
        >) in
            let once = BrowserPluginOnce<Result<Any, HostError>> { result in
                continuation.resume(with: result.map(BrowserPluginAnswer.init).mapError { $0 as Error })
            }
            let id = register { once.fire($0) }
            guard let id else { return once.fire(.failure(.stopped)) }
            var outgoing = message.value as? [String: Any] ?? [:]
            outgoing["call"] = id
            send(outgoing)
            DispatchQueue.global().asyncAfter(deadline: .now() + timeout.seconds) { [weak self] in
                self?.forget(id)
                once.fire(.failure(.timeout))
            }
        }
    }

    /// Asks and blocks the calling thread up to `timeout`: for decide hooks, which must answer before a tab opens.
    func callNow(_ payload: [String: Any], timeout: Duration) -> Any? {
        let semaphore = DispatchSemaphore(value: 0)
        let box = BrowserPluginBox()
        guard let id = register({ result in
            if case .success(let value) = result { box.value = value }
            semaphore.signal()
        }) else { return nil }
        var message = payload
        message["call"] = id
        send(message)
        if semaphore.wait(timeout: .now() + timeout.seconds) == .timedOut {
            forget(id)
            return nil
        }
        return box.value
    }

    func stop() {
        let pending: [(Result<Any, HostError>) -> Void] = lock.withLock {
            guard !isClosed else { return [] }
            isClosed = true
            shutdown(socket, SHUT_RDWR)
            kill(pid, SIGKILL)
            let all = Array(waiting.values)
            waiting.removeAll()
            return all
        }
        pending.forEach { $0(.failure(.stopped)) }
    }

    private func register(_ handler: @escaping (Result<Any, HostError>) -> Void) -> Int? {
        lock.withLock {
            guard !isClosed else { return nil }
            let id = nextCall
            nextCall += 1
            waiting[id] = handler
            return id
        }
    }

    private func forget(_ id: Int) {
        _ = lock.withLock { waiting.removeValue(forKey: id) }
    }

    private func readLoop() {
        var buffer = ReplyBuffer()
        var chunk = [UInt8](repeating: 0, count: 64 * 1024)
        while true {
            let count = read(socket, &chunk, chunk.count)
            if count <= 0 || !buffer.consume(chunk[..<count], deliver: handle) { break }
        }
        var status: Int32 = 0
        stop()
        waitpid(pid, &status, 0)
        let waiters = lock.withLock { let all = readyWaiters
            readyWaiters.removeAll()
            return all
        }
        waiters.forEach { $0(false) }
        let exit = onExit
        DispatchQueue.main.async { MainActor.assumeIsolated { exit(status) } }
    }

    private func handle(_ line: Data) {
        guard let message = (try? JSONSerialization.jsonObject(with: line)) as? [String: Any] else { return }
        if let reply = message["reply"] as? Int {
            let handler = lock.withLock { waiting.removeValue(forKey: reply) }
            if let error = message["error"] as? String {
                handler?(.failure(.plugin(error)))
            } else {
                handler?(.success(message["result"] ?? NSNull()))
            }
        } else if message["ready"] as? Bool == true {
            let waiters = lock.withLock {
                isReady = true
                let all = readyWaiters
                readyWaiters.removeAll()
                return all
            }
            waiters.forEach { $0(true) }
        } else if let text = message["log"] as? String {
            let level = message["level"] as? String ?? "log"
            let log = onLog
            DispatchQueue.main.async { MainActor.assumeIsolated { log(level, text) } }
        } else if let id = message["id"] as? Int, let method = message["method"] as? String {
            let params = message["params"]
                .flatMap { try? JSONSerialization.data(withJSONObject: $0) }
                .map { String(decoding: $0, as: UTF8.self) } ?? "{}"
            let request = onRequest
            DispatchQueue.main.async { MainActor.assumeIsolated { request(id, method, params) } }
        }
    }
}

// MARK: - BrowserPluginOnce

/// Runs its closure once, whichever of an answer, a timeout or a stop comes first.
private final class BrowserPluginOnce<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var action: ((Value) -> Void)?

    init(_ action: @escaping (Value) -> Void) { self.action = action }

    func fire(_ value: Value) {
        let action = lock.withLock { let current = self.action
            self.action = nil
            return current
        }
        action?(value)
    }
}

// MARK: - BrowserPluginAnswer

/// A JSON value from or for the plugin, handed between threads once.
struct BrowserPluginAnswer: @unchecked Sendable {
    let value: Any

    init(_ value: Any) { self.value = value }
}

// MARK: - BrowserPluginBox

private final class BrowserPluginBox: @unchecked Sendable {
    var value: Any?
}

private extension Duration {
    var seconds: Double {
        let (seconds, attoseconds) = components
        return Double(seconds) + Double(attoseconds) / 1e18
    }
}
