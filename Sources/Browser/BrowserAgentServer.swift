// BrowserAgentServer.swift

import Darwin
import Foundation
import os

// MARK: - BrowserAgentServer

/// Serves one JSON request per line on a Unix socket only this user can open.
/// Nothing listens on the network.
final class BrowserAgentServer: @unchecked Sendable {
    /// Connected clients, so stopping ends their connections too.
    private struct Clients {
        var accepting = false
        var tasks = [Int32: Task<Void, Never>]()
    }

    // MARK: Internal

    private static let log = Logger(subsystem: "com.levochkaa.OpenArc", category: "agent")

    static var defaultSocketPath: String {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("OpenArc/agent.sock").path
    }

    let path: String

    /// Answers one line from the client whose process is the second argument.
    private let handler: @Sendable (String, pid_t) async -> String
    private let queue = DispatchQueue(label: "com.levochkaa.OpenArc.agent-server")
    private var listener: Int32 = -1
    /// The socket file this server made, so stopping removes no other app's.
    private var socketInode: ino_t?
    private var source: DispatchSourceRead?
    private let clients = OSAllocatedUnfairLock(initialState: Clients())

    init(
        path: String = BrowserAgentServer.defaultSocketPath,
        handler: @escaping @Sendable (String, pid_t) async -> String,
    ) {
        self.path = path
        self.handler = handler
    }

    deinit { stop() }

    /// The socket a launch serves: `--agent-socket=<path>`, else one of its own for a copy started with
    /// `--runtime-suffix`, so an isolated copy never goes near the person's, else the browser's own. `chosen` says
    /// it is not the browser's own, which leaves the shell's `openarc` with the browser.
    static func socketPath(
        arguments: [String],
        defaultPath: String = BrowserAgentServer.defaultSocketPath,
    ) -> (path: String, chosen: Bool) {
        if let argument = arguments.first(where: { $0.hasPrefix("--agent-socket=") }) {
            return (String(argument.dropFirst("--agent-socket=".count)), true)
        }
        if let suffix = BrowserRuntimeIdentity.suffix(arguments: arguments) {
            let directory = (defaultPath as NSString).deletingLastPathComponent
            return ((directory as NSString).appendingPathComponent("agent-\(suffix).sock"), true)
        }
        return (defaultPath, false)
    }

    // MARK: Private

    private static func address(_ path: String) -> sockaddr_un? {
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        let capacity = MemoryLayout.size(ofValue: address.sun_path)
        guard bytes.count < capacity else { return nil }
        withUnsafeMutableBytes(of: &address.sun_path) { buffer in
            buffer.copyBytes(from: bytes)
        }
        return address
    }

    /// The process on the other end of a connected socket.
    private static func peerID(_ client: Int32) -> pid_t {
        var pid: pid_t = 0
        var size = socklen_t(MemoryLayout<pid_t>.size)
        guard getsockopt(client, SOL_LOCAL, LOCAL_PEERPID, &pid, &size) == 0 else { return 0 }
        return pid
    }

    /// Whether a process answers on the socket at `path` now.
    private static func isServed(_ path: String) -> Bool {
        let descriptor = socket(AF_UNIX, SOCK_STREAM, 0)
        guard descriptor >= 0, var address = address(path) else { return false }
        defer { close(descriptor) }
        return withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(descriptor, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        } == 0
    }

    private static func inode(_ path: String) -> ino_t? {
        var status = stat()
        return stat(path, &status) == 0 ? status.st_ino : nil
    }

    private static func serve(
        client: Int32, peer: pid_t, handler: @Sendable (String, pid_t) async -> String,
    ) async {
        var pending = Data()
        var buffer = [UInt8](repeating: 0, count: 65536)
        while true {
            let count = read(client, &buffer, buffer.count)
            guard count > 0 else { break }
            pending.append(contentsOf: buffer[..<count])
            while let newline = pending.firstIndex(of: 0x0A) {
                let line = String(decoding: pending[pending.startIndex..<newline], as: UTF8.self)
                pending.removeSubrange(pending.startIndex...newline)
                guard !Task.isCancelled else { return }
                let response = await handler(line, peer) + "\n"
                let bytes = Array(response.utf8)
                var offset = 0
                while offset < bytes.count {
                    let written = bytes[offset...].withUnsafeBytes { write(client, $0.baseAddress, $0.count) }
                    guard written > 0 else { break }
                    offset += written
                }
            }
        }
    }

    /// Opens the socket. A path another app already serves stays that app's: taking it over would cut its agents
    /// off, so the server does not start.
    @discardableResult func start() -> Bool {
        let directory = (path as NSString).deletingLastPathComponent
        try? FileManager.default.createDirectory(atPath: directory, withIntermediateDirectories: true)
        if Self.isServed(path) {
            let served = path
            Self.log.error("Another app serves agents at \(served, privacy: .public); this one does not.")
            return false
        }
        unlink(path)
        let descriptor = socket(AF_UNIX, SOCK_STREAM, 0)
        guard descriptor >= 0, var address = Self.address(path) else { return false }
        // Only this user may connect, from the moment the path exists.
        let previousMask = umask(0o177)
        let didBind = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                bind(descriptor, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        umask(previousMask)
        guard didBind == 0, listen(descriptor, 8) == 0 else {
            close(descriptor)
            return false
        }
        listener = descriptor
        socketInode = Self.inode(path)
        let source = DispatchSource.makeReadSource(fileDescriptor: descriptor, queue: queue)
        clients.withLock { $0.accepting = true }
        source.setEventHandler { [weak self] in self?.acceptClient(on: descriptor) }
        source.setCancelHandler { close(descriptor) }
        source.resume()
        self.source = source
        return true
    }

    func stop() {
        source?.cancel()
        source = nil
        if listener >= 0 {
            // Another server may have taken the path since; its socket stays.
            if let socketInode, Self.inode(path) == socketInode {
                unlink(path)
            }
            listener = -1
            socketInode = nil
        }
        // A request may be suspended on approval even after its socket closes.
        let tasks = clients.withLock { clients in
            clients.accepting = false
            for client in clients.tasks.keys {
                shutdown(client, SHUT_RDWR)
            }
            return Array(clients.tasks.values)
        }
        for task in tasks {
            task.cancel()
        }
    }

    private func acceptClient(on listener: Int32) {
        let client = accept(listener, nil, nil)
        guard client >= 0 else { return }
        var noSigPipe: Int32 = 1
        setsockopt(client, SOL_SOCKET, SO_NOSIGPIPE, &noSigPipe, socklen_t(MemoryLayout<Int32>.size))
        let handler = handler
        let peer = Self.peerID(client)
        let clients = clients
        clients.withLock { state in
            guard state.accepting else {
                close(client)
                return
            }
            state.tasks[client] = Task.detached {
                defer {
                    clients.withLock { _ = $0.tasks.removeValue(forKey: client) }
                    close(client)
                }
                await Self.serve(client: client, peer: peer, handler: handler)
            }
        }
    }
}
