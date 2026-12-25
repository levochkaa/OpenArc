// BrowserMobileCheckServer.swift

#if DEBUG && targetEnvironment(simulator)
    import Network
    import UIKit
    import WebKit

    // MARK: - BrowserMobileCheckServer

    /// Lets `script/mobile_ui.sh` read and press this app's interface (docs/mobile-ui-checks.md). Only a Debug build in
    /// a simulator has it, and it listens only when the launch names a port and a token: one JSON request a line on
    /// 127.0.0.1, one answer a line.
    @available(iOS 16,*) @MainActor final class BrowserMobileCheckServer {
        // MARK: Internal

        static let shared = BrowserMobileCheckServer()

        // MARK: Private

        private var listener: NWListener?
        private var token = ""
        private let tree = BrowserMobileCheckTree()
        private let hands = BrowserMobileCheckHands()

        private static func describe(_ tab: BrowserMobileTab, in workspace: BrowserMobileWorkspace) -> [String: Any] {
            [
                "id": tab.id, "title": tab.title, "url": tab.urlString, "active": tab.id == workspace.selectedTabID,
                "private": tab.isPrivate,
            ]
        }

        func start(environment: [String: String] = ProcessInfo.processInfo.environment) {
            guard listener == nil, let token = environment["OPENARC_CHECK_TOKEN"], !token.isEmpty,
                  let port = environment["OPENARC_CHECK_PORT"].flatMap(UInt16.init).flatMap(NWEndpoint.Port.init)
            else { return }
            let parameters = NWParameters.tcp
            parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: port)
            // The port of the launch before may still be closing.
            parameters.allowLocalEndpointReuse = true
            guard let listener = try? NWListener(using: parameters) else { return }
            self.token = token
            self.listener = listener
            listener.newConnectionHandler = { connection in
                MainActor.assumeIsolated { BrowserMobileCheckServer.shared.accept(connection) }
            }
            listener.start(queue: .main)
        }

        private func accept(_ connection: NWConnection) {
            connection.start(queue: .main)
            read(from: connection, after: Data())
        }

        private func read(from connection: NWConnection, after rest: Data) {
            connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 20) { data, _, isComplete, error in
                MainActor.assumeIsolated {
                    let buffer = rest + (data ?? Data())
                    guard let end = buffer.firstIndex(of: 0x0A) else {
                        if isComplete || error != nil { return connection.cancel() }
                        return BrowserMobileCheckServer.shared.read(from: connection, after: buffer)
                    }
                    let line = Data(buffer[..<end])
                    let next = Data(buffer[buffer.index(after: end)...])
                    Task { @MainActor in
                        let reply = await BrowserMobileCheckServer.shared.reply(to: line)
                        connection.send(content: reply + Data([0x0A]), completion: .contentProcessed { _ in
                            MainActor.assumeIsolated {
                                BrowserMobileCheckServer.shared.read(from: connection, after: next)
                            }
                        })
                    }
                }
            }
        }

        private func reply(to line: Data) async -> Data {
            var answer = [String: Any]()
            do {
                guard let request = try JSONSerialization.jsonObject(with: line) as? [String: Any],
                      request["token"] as? String == token, let method = request["method"] as? String
                else { throw BrowserMobileCheckError("Not a request of this check.") }
                answer["result"] = try await run(method, BrowserMobileCheckParameters(request["params"]))
            } catch {
                answer["error"] = (error as? BrowserMobileCheckError)?.message ?? error.localizedDescription
            }
            return (try? JSONSerialization.data(withJSONObject: answer)) ?? Data(#"{"error":"No answer."}"#.utf8)
        }

        private func run(_ method: String, _ parameters: BrowserMobileCheckParameters) async throws -> Any {
            switch method {
            case "tree":
                return tree.read()
            case "touch":
                try await hands.touch(parameters)
            case "key":
                try await hands.press(parameters.text("key"), modifiers: parameters.texts("modifiers"))
            case "fill":
                try hands.fill(parameters.text("text"), in: tree.view(parameters.number("key")))
            case "reveal":
                try tree.reveal(parameters.number("key"))
            case "rotate":
                try await rotate(parameters.text("to"))
            case "tabs":
                let workspace = try workspace()
                return ["tabs": workspace.tabs.map { Self.describe($0, in: workspace) }]
            case "open":
                try open(parameters)
            case "close":
                guard try workspace().closeTab(id: parameters.text("tab")) != nil else {
                    throw try BrowserMobileCheckError("No tab \(parameters.text("tab")).")
                }
            case "select":
                try workspace().selectTab(id: parameters.text("tab"))
            case "navigate":
                try workspace().submit(parameters.text("url"))
            case "eval":
                return try await ["value": evaluate(parameters.text("script"))]
            default:
                throw BrowserMobileCheckError("Unknown request \(method).")
            }
            return [String: Any]()
        }

        /// The browser of the front window.
        private func workspace() throws -> BrowserMobileWorkspace {
            let browsers = tree.windows().compactMap { $0.rootViewController as? BrowserMobilePhoneViewController }
            guard let browser = browsers.first else {
                throw BrowserMobileCheckError("The browser has not opened its window yet.")
            }
            return browser.workspace
        }

        private func open(_ parameters: BrowserMobileCheckParameters) throws {
            let text = try parameters.text("url")
            guard let url = URL(string: text), url.scheme != nil else {
                throw BrowserMobileCheckError("\(text) is no address.")
            }
            try workspace().openLinkFromAnotherApp(url)
        }

        private func evaluate(_ script: String) async throws -> String {
            guard let page = tree.pages().first else { throw BrowserMobileCheckError("No page shows.") }
            let value = try await page.callAsyncJavaScript(
                "const value = await eval(script); return JSON.stringify(value === undefined ? null : value)",
                arguments: ["script": script], contentWorld: .page,
            )
            return value as? String ?? "null"
        }

        private func rotate(_ name: String) async throws {
            // A device on its left side shows its interface on the right one.
            let turns: [String: (UIDeviceOrientation, UIInterfaceOrientation)] = [
                "portrait": (.portrait, .portrait), "landscape": (.landscapeLeft, .landscapeRight),
                "landscape-left": (.landscapeLeft, .landscapeRight), "landscape-right": (
                    .landscapeRight,
                    .landscapeLeft,
                ),
            ]
            guard let (device, interface) = turns[name] else {
                throw BrowserMobileCheckError("rotate takes \(turns.keys.sorted().joined(separator: ", ")).")
            }
            guard let scene = tree.windows().first?.windowScene else { throw BrowserMobileCheckError("No window.") }
            try hands.turn(to: device)
            for _ in 0..<60
                where scene.effectiveGeometry
                    .interfaceOrientation != interface { try await Task.sleep(for: .milliseconds(50)) }
            guard scene.effectiveGeometry.interfaceOrientation == interface else {
                throw BrowserMobileCheckError("The device turned, and the window did not follow.")
            }
            // The system's own animation takes the fingers until it ends.
            try await Task.sleep(for: .milliseconds(700))
        }
    }

    // MARK: - BrowserMobileCheckError

    struct BrowserMobileCheckError: Error {
        // MARK: Internal

        let message: String

        init(_ message: String) { self.message = message }
    }

    // MARK: - BrowserMobileCheckParameters

    struct BrowserMobileCheckParameters {
        // MARK: Private

        private let values: [String: Any]

        // MARK: Internal

        init(_ value: Any?) { self.values = value as? [String: Any] ?? [:] }

        func text(_ name: String) throws -> String {
            guard let text = values[name] as? String else { throw BrowserMobileCheckError("No \(name).") }
            return text
        }

        func texts(_ name: String) -> [String] { values[name] as? [String] ?? [] }

        func number(_ name: String) throws -> Int {
            guard let number = values[name] as? Int else { throw BrowserMobileCheckError("No \(name).") }
            return number
        }

        func double(_ name: String) -> Double? { values[name] as? Double }

        /// A path a finger, each a list of points.
        func paths(_ name: String) throws -> [[CGPoint]] {
            guard let paths = values[name] as? [[[Double]]], !paths.isEmpty,
                  paths.allSatisfy({ !$0.isEmpty && $0.allSatisfy { $0.count == 2 } })
            else { throw BrowserMobileCheckError("No \(name).") }
            return paths.map { path in path.map { CGPoint(x: $0[0], y: $0[1]) } }
        }
    }
#endif
