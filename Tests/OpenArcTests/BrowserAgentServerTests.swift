// BrowserAgentServerTests.swift

import Darwin
import Foundation
import Testing

struct BrowserAgentServerTests {
    /// A path short enough for a Unix socket's address.
    private static func socketPath() -> String {
        "/tmp/openarc-test-\(UUID().uuidString.prefix(8)).sock"
    }

    /// Sends one line to the socket at `path` and reads the answer line, or nil when nothing answers.
    private static func ask(_ path: String, _ line: String) -> String? {
        let descriptor = socket(AF_UNIX, SOCK_STREAM, 0)
        guard descriptor >= 0 else { return nil }
        defer { close(descriptor) }
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: Array(path.utf8)) }
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(descriptor, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard connected == 0 else { return nil }
        var timeout = timeval(tv_sec: 5, tv_usec: 0)
        setsockopt(descriptor, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
        let bytes = Array((line + "\n").utf8)
        guard bytes.withUnsafeBytes({ write(descriptor, $0.baseAddress, $0.count) }) == bytes.count else { return nil }
        var answer = [UInt8]()
        var byte: UInt8 = 0
        while read(descriptor, &byte, 1) == 1, byte != 0x0A {
            answer.append(byte)
        }
        return answer.isEmpty ? nil : String(decoding: answer, as: UTF8.self)
    }

    @Test func anIsolatedCopyServesASocketOfItsOwn() {
        let defaultPath = "/Users/a/Library/Application Support/OpenArc/agent.sock"
        let copy = BrowserAgentServer.socketPath(
            arguments: ["OpenArc", "--runtime-suffix=parity-gpui"],
            defaultPath: defaultPath,
        )
        #expect(copy.path == "/Users/a/Library/Application Support/OpenArc/agent-parity-gpui.sock")
        #expect(copy.chosen)
        let named = BrowserAgentServer.socketPath(
            arguments: ["OpenArc", "--runtime-suffix=x", "--agent-socket=/tmp/a.sock"],
            defaultPath: defaultPath,
        )
        #expect(named.path == "/tmp/a.sock")
        let browser = BrowserAgentServer.socketPath(arguments: ["OpenArc"], defaultPath: defaultPath)
        #expect(browser.path == defaultPath)
        #expect(!browser.chosen)
    }

    @Test func aSecondServerLeavesTheFirstOnesSocket() {
        let path = Self.socketPath()
        let first = BrowserAgentServer(path: path) { _, _ in "first" }
        let second = BrowserAgentServer(path: path) { _, _ in "second" }
        defer { first.stop() }
        #expect(first.start())
        #expect(second.start() == false)
        #expect(Self.ask(path, "{}") == "first")
        second.stop()
        #expect(FileManager.default.fileExists(atPath: path))
        #expect(Self.ask(path, "{}") == "first")
    }

    @Test func stoppingCancelsAnOutstandingRequest() async throws {
        let path = Self.socketPath()
        let started = AsyncStream<Void>.makeStream()
        let finished = AsyncStream<Bool>.makeStream()
        let server = BrowserAgentServer(path: path) { _, _ in
            started.continuation.yield()
            try? await Task.sleep(for: .seconds(3))
            finished.continuation.yield(Task.isCancelled)
            return "done"
        }
        try #require(server.start())
        defer { server.stop() }
        let client = Task.detached {
            defer { started.continuation.finish() }
            return Self.ask(path, "{}")
        }
        var requests = started.stream.makeAsyncIterator()
        try #require(await requests.next() != nil)
        server.stop()
        #expect(await client.value == nil)
        var results = finished.stream.makeAsyncIterator()
        #expect(await results.next() == true)
    }

    @Test func aServerTakesAPathNobodyServes() {
        let path = Self.socketPath()
        let gone = BrowserAgentServer(path: path) { _, _ in "gone" }
        #expect(gone.start())
        gone.stop()
        // A socket file left behind without a listener is taken over.
        #expect(FileManager.default.createFile(atPath: path, contents: nil))
        let server = BrowserAgentServer(path: path) { _, _ in "here" }
        defer { server.stop() }
        #expect(server.start())
        #expect(Self.ask(path, "{}") == "here")
    }
}
