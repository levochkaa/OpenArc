// BrowserChatAgentProcess.swift

import Foundation

// MARK: - Response

/// A response's data, handed from the output reader to the command that waits for it, both on the main actor.
private struct Response: @unchecked Sendable {
    let object: [String: Any]
}

// MARK: - BrowserChatAgentProcess

/// One chat's agent: pi in RPC mode, a child process that reads one JSON command per line on its standard input and
/// writes responses and session events, one JSON object per line, on its standard output.
@MainActor final class BrowserChatAgentProcess {
    // MARK: Internal

    struct Launch {
        let executable: URL
        let arguments: [String]
        let environment: [String: String]
        let directory: URL
    }

    enum Failure: LocalizedError {
        case notRunning
        case command(String)

        // MARK: Internal

        var errorDescription: String? {
            switch self {
            case .notRunning: BrowserStrings.chatAgentStopped
            case .command(let message): message
            }
        }
    }

    /// Session events, extension questions and anything else that is not a response.
    var onEvent: (([String: Any]) -> Void)?
    /// The process ended; the argument is the end of what it wrote on standard error.
    var onExit: ((String) -> Void)?

    // MARK: Private

    private let launch: Launch
    private var process: Process?
    private var input: FileHandle?
    private var outputHandle: FileHandle?
    private var errorHandle: FileHandle?
    private var buffer = Data()
    private var errorTail = Data()
    private var nextID = 0
    private var pending = [String: CheckedContinuation<Response, Error>]()

    var isRunning: Bool {
        process?.isRunning == true
    }

    init(launch: Launch) {
        self.launch = launch
    }

    /// Splits a stream into records at LF only: a JSON string may hold U+2028 and U+2029, which are no boundaries.
    nonisolated static func records(in buffer: inout Data) -> [Data] {
        var records = [Data]()
        while let newline = buffer.firstIndex(of: 0x0A) {
            var record = buffer[buffer.startIndex..<newline]
            if record.last == 0x0D {
                record = record.dropLast()
            }
            if !record.isEmpty {
                records.append(Data(record))
            }
            buffer.removeSubrange(buffer.startIndex...newline)
        }
        return records
    }

    func start() throws {
        guard process == nil else { return }
        let process = Process()
        process.executableURL = launch.executable
        process.arguments = launch.arguments
        process.environment = launch.environment
        process.currentDirectoryURL = launch.directory
        let input = Pipe()
        let output = Pipe()
        let errors = Pipe()
        process.standardInput = input
        process.standardOutput = output
        process.standardError = errors
        output.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            Task { @MainActor in self?.receive(data) }
        }
        errors.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            Task { @MainActor in self?.receiveError(data) }
        }
        process.terminationHandler = { [weak self] _ in
            Task { @MainActor in self?.finish() }
        }
        try process.run()
        self.process = process
        self.input = input.fileHandleForWriting
        outputHandle = output.fileHandleForReading
        errorHandle = errors.fileHandleForReading
    }

    /// Sends a command and waits for its response's data. A response with `success: false` throws its error.
    @discardableResult func send(_ command: [String: Any]) async throws -> [String: Any] {
        guard isRunning else { throw Failure.notRunning }
        nextID += 1
        let id = "openarc-\(nextID)"
        var command = command
        command["id"] = id
        let response = try await withCheckedThrowingContinuation { continuation in
            pending[id] = continuation
            do {
                try write(command)
            } catch {
                pending[id] = nil
                continuation.resume(throwing: error)
            }
        }
        return response.object
    }

    /// Writes a record that gets no response, such as the answer to an extension's question.
    func post(_ record: [String: Any]) {
        try? write(record)
    }

    /// Closes the agent's input, which asks it to finish its work and exit; it is killed if it has not after 5 s.
    func stop() {
        guard let process else { return }
        try? input?.close()
        input = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
            if process.isRunning {
                process.terminate()
            }
        }
    }

    private func write(_ record: [String: Any]) throws {
        guard let input else { throw Failure.notRunning }
        var data = try JSONSerialization.data(withJSONObject: record)
        data.append(0x0A)
        try input.write(contentsOf: data)
    }

    private func receive(_ data: Data) {
        guard !data.isEmpty else { return }
        buffer.append(data)
        for record in Self.records(in: &buffer) {
            guard let object = try? JSONSerialization.jsonObject(with: record) as? [String: Any] else { continue }
            if object["type"] as? String == "response", let id = object["id"] as? String,
               let continuation = pending.removeValue(forKey: id)
            {
                if object["success"] as? Bool == false {
                    continuation.resume(throwing: Failure.command(object["error"] as? String ?? "?"))
                } else {
                    continuation.resume(returning: Response(object: object["data"] as? [String: Any] ?? [:]))
                }
            } else {
                onEvent?(object)
            }
        }
    }

    private func receiveError(_ data: Data) {
        errorTail.append(data)
        if errorTail.count > 8192 {
            errorTail = errorTail.suffix(8192)
        }
    }

    private func finish() {
        outputHandle?.readabilityHandler = nil
        errorHandle?.readabilityHandler = nil
        process = nil
        input = nil
        for continuation in pending.values {
            continuation.resume(throwing: Failure.notRunning)
        }
        pending.removeAll()
        onExit?(String(decoding: errorTail, as: UTF8.self))
    }
}
