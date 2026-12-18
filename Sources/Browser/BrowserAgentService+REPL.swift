// BrowserAgentService+REPL.swift

import Foundation

// MARK: - BrowserAgentREPL

/// One sandboxed interpreter, owned by the agent session, independent of the selected document.
@MainActor final class BrowserAgentREPL {
    let host: BrowserPluginHost
    let caller: BrowserAgentCaller?
    var busy = false
    var action: Task<Void, Never>?
    var image: String?
    var profile: String?

    init(caller: BrowserAgentCaller?) throws {
        guard let url = Bundle.main.url(forResource: "openarc-plugin-host", withExtension: nil, subdirectory: "bin")
        else { throw BrowserAgentError("This build has no JavaScript host.") }
        self.caller = caller
        self.host = try BrowserPluginHost(name: "agent", argv: coreAgentReplLaunchCommand(host: url.path))
    }

    deinit { host.stop() }

    func stop() {
        action?.cancel()
        host.stop()
    }
}

extension BrowserAgentService {
    func stopREPLs() {
        for name in sessions.keys {
            sessions[name]?.repl?.stop()
            sessions[name]?.repl = nil
        }
    }

    func repl(_ params: [String: Any]) async throws -> [String: Any] {
        guard let name = session(params) else {
            throw BrowserAgentError("Set OPENARC_SESSION once for this conversation, then run openarc repl again.")
        }
        if let previous = sessions[name]?.repl {
            guard previous.caller?.key == Self.caller?.key else {
                throw BrowserAgentError("Another caller owns this REPL. Use a different OPENARC_SESSION.")
            }
            guard !previous.busy else { throw BrowserAgentError("This session is already running JavaScript.") }
        }
        if params["reset"] as? Bool == true {
            sessions[name]?.repl?.stop()
            sessions[name]?.repl = nil
            if params["code"] == nil { return ["text": "REPL reset. Tabs unchanged."] }
        }
        let code = try requiredString(params, "code")
        guard code.utf8.count <= 128 * 1024 else { throw BrowserAgentError("Limit REPL code to 128 KiB.") }
        if sessions[name]?.repl == nil {
            guard sessions.values.compactMap(\.repl).count < 8 else {
                throw BrowserAgentError("Eight REPLs are active. Reset an unused session first.")
            }
            let interpreter = try BrowserAgentREPL(caller: Self.caller)
            connect(interpreter, name: name)
            sessions[name]?.repl = interpreter
        }
        guard let interpreter = sessions[name]?.repl else { throw BrowserAgentError("No agent session.") }
        interpreter.profile = params["profile"] as? String
        interpreter.busy = true
        let host = interpreter.host
        defer {
            interpreter.profile = nil
            interpreter.busy = false
            interpreter.image = nil
        }
        do {
            let response = try await withTaskCancellationHandler {
                try await host.call(BrowserPluginAnswer(["code": code]), timeout: .seconds(90))
            } onCancel: { host.stop() }
            var result = response.value as? [String: Any] ?? [:]
            result["data"] = interpreter.image
            return result
        } catch BrowserPluginHost.HostError.plugin(let message) {
            throw BrowserAgentError(message)
        } catch {
            interpreter.stop()
            if sessions[name]?.repl === interpreter { sessions[name]?.repl = nil }
            throw BrowserAgentError("JavaScript host stopped or timed out. Its REPL was reset.")
        }
    }

    private func connect(_ interpreter: BrowserAgentREPL, name: String) {
        interpreter.host.onRequest = { [weak self, weak interpreter] id, method, arguments in
            guard let self, let interpreter, sessions[name]?.repl === interpreter, interpreter.busy else { return }
            interpreter.action = Task {
                await Self.$caller.withValue(interpreter.caller) {
                    do {
                        let value = try await self.replAction(method, arguments, name, interpreter)
                        var answer: [String: Any] = ["id": id, "result": value]
                        if Self.encode(answer).utf8.count > 1024 * 1024 {
                            answer = ["id": id, "error": "Result too large. Narrow the selection to 1 MiB."]
                        }
                        interpreter.host.send(answer)
                    } catch {
                        let message = (error as? BrowserAgentError)?.message ?? error.localizedDescription
                        interpreter.host.send(["id": id, "error": message])
                    }
                }
            }
        }
    }

    /// The host is untrusted. Bind the target here and never forward arbitrary commands or files.
    private func replAction(
        _ method: String, _ arguments: String, _ name: String, _ interpreter: BrowserAgentREPL,
    ) async throws -> Any {
        try Task.checkCancellation()
        guard sessions[name]?.repl === interpreter, interpreter.host.isRunning,
              var params = try JSONSerialization.jsonObject(with: Data(arguments.utf8)) as? [String: Any]
        else { throw BrowserAgentError("The REPL is no longer active.") }
        params["session"] = name
        params["profile"] = interpreter.profile
        params["path"] = nil
        params["urls"] = nil
        if method == "tabs" {
            let tabs = try await handle(method: method, params: params) as? [[String: Any]] ?? []
            return tabs.filter { $0["yours"] as? Bool == true }
        }
        switch method {
        case "open": break
        case "back", "check", "choose", "click", "close", "dblclick", "eval", "fill", "find", "form",
             "forward", "hover", "mouse", "navigate", "press", "read", "reload", "screenshot", "scroll", "snapshot",
             "type", "uncheck", "use", "wait":
            let (_, tab) = try target(params)
            guard sessions[name]?.owned.contains(tab.id) == true else {
                throw BrowserAgentError("The REPL only controls this agent's own background tabs.")
            }
            params["tab"] = tab.id
        default: throw BrowserAgentError("That action is unavailable in the REPL.")
        }
        if method == "screenshot" {
            params["includeData"] = true
            var result = try await screenshot(params, save: false)
            interpreter.image = result.removeValue(forKey: "data") as? String
            return result
        }
        return try await handle(method: method, params: params)
    }
}
