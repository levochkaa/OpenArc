// BrowserChatTests.swift

import AppKit
import CryptoKit
import Darwin
import Foundation
import Testing

// MARK: - BrowserChatGPTAuthorizationTests

struct BrowserChatGPTAuthorizationTests {
    private static func tokenResponse(
        scope: String = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
        claims: [String: Any] = ["email": "ada@example.com"],
    ) throws -> Data {
        let payload = try JSONSerialization.data(withJSONObject: claims)
            .base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
        return try JSONSerialization.data(withJSONObject: [
            "access_token": "access-1",
            "refresh_token": "refresh-1",
            "expires_in": 3600,
            "scope": scope,
            "id_token": "header.\(payload).signature",
        ])
    }

    @Test func theRequestAsksForADirectTokenForThisInstallation() throws {
        let device = try #require(UUID(uuidString: "0B6F4C1E-7A2D-4B7A-9F00-6C1D2E3F4A5B"))
        let request = BrowserChatGPTAuthorization.request(deviceID: device)
        let components = try #require(URLComponents(url: request.url, resolvingAgainstBaseURL: false))
        let query = Dictionary(uniqueKeysWithValues: (components.queryItems ?? []).map { ($0.name, $0.value ?? "") })
        #expect(components.host == "auth.openai.com")
        #expect(components.path == "/api/accounts/authorize")
        #expect(query["client_id"] == "dynamic_agent_client")
        #expect(query["agent_name_hint"] == "OpenArc")
        #expect(query["ext_agent_host_id"] == "urn:uuid:0b6f4c1e-7a2d-4b7a-9f00-6c1d2e3f4a5b")
        #expect(query["redirect_uri"] == "http://127.0.0.1:1455/auth/callback")
        #expect(query["resource"] == "https://api.openai.com/v1")
        #expect(query["scope"]?.split(separator: " ").contains("chatgpt.tokens.use.direct") == true)
        #expect(query["state"] == request.state)
        #expect(query["code_challenge_method"] == "S256")
        let digest = Data(SHA256.hash(data: Data(request.verifier.utf8)))
            .base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
        #expect(query["code_challenge"] == digest)
        #expect(BrowserChatGPTAuthorization.request(deviceID: device).state != request.state, "Every sign-in is new")
    }

    @Test func anExistingRegistrationUsesANewHostAndRejectsAnotherClient() throws {
        let device = UUID()
        let request = BrowserChatGPTAuthorization.request(deviceID: device, registeredClient: "existing")
        let items = try #require(URLComponents(url: request.url, resolvingAgainstBaseURL: false)?.queryItems)
        #expect(items.first { $0.name == "client_id" }?.value == "existing")
        #expect(!items.contains { $0.name == "agent_name_hint" })
        #expect(items.first { $0.name == "ext_agent_host_id" }?.value == "urn:uuid:" + device.uuidString.lowercased())
        let url = try #require(URL(string: "http://127.0.0.1:1455/auth/callback?code=test&state=valid"))
        #expect(try BrowserChatGPTAuthorization.callback(from: url, state: "valid", registeredClient: "existing")
            .clientID == "existing")
        #expect(throws: BrowserChatGPTAuthorization.Failure.self) {
            try BrowserChatGPTAuthorization.callback(
                from: url.appending(queryItems: [.init(name: "client_id", value: "other")]),
                state: "valid",
                registeredClient: "existing",
            )
        }
    }

    @Test func theCallbackNamesTheCodeAndTheIssuedClient() throws {
        let url = try #require(URL(string: "http://127.0.0.1:1455/auth/callback?code=abc&state=s1&client_id=app_9"))
        #expect(try BrowserChatGPTAuthorization.callback(from: url, state: "s1") == .init(
            code: "abc",
            clientID: "app_9",
        ))
        #expect(throws: BrowserChatGPTAuthorization.Failure.self) {
            try BrowserChatGPTAuthorization.callback(from: url, state: "other")
        }
        let noClient = try #require(URL(string: "http://127.0.0.1:1455/auth/callback?code=abc&state=s1"))
        #expect(throws: BrowserChatGPTAuthorization.Failure.self) {
            try BrowserChatGPTAuthorization.callback(from: noClient, state: "s1")
        }
        let denied = try #require(URL(string: "http://127.0.0.1:1455/auth/callback?error=access_denied&state=s1"))
        #expect(throws: BrowserChatGPTAuthorization.Failure.denied("access_denied")) {
            try BrowserChatGPTAuthorization.callback(from: denied, state: "s1")
        }
    }

    @Test func theCodeIsTradedWithTheVerifierForTheAPI() {
        let body = BrowserChatGPTAuthorization.tokenRequestBody(
            callback: .init(code: "c+d", clientID: "app_9"),
            verifier: "v_1",
        )
        #expect(String(decoding: body, as: UTF8.self) == "grant_type=authorization_code&client_id=app_9&code=c%2Bd"
            + "&code_verifier=v_1&redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback"
            + "&resource=https%3A%2F%2Fapi.openai.com%2Fv1")
    }

    @Test func theTokensBecomeTheAgentsCredential() throws {
        let now = Date(timeIntervalSince1970: 1000)
        let credential = try BrowserChatGPTAuthorization.credential(
            fromTokenResponse: Self.tokenResponse(),
            clientID: "app_9",
            now: now,
        )
        #expect(credential.type == "oauth")
        #expect(credential.access == "access-1")
        #expect(credential.refresh == "refresh-1")
        #expect(credential.clientId == "app_9")
        #expect(credential.expires == (1000 + 3600 - 180) * 1000, "Renewed three minutes early")
        #expect(try BrowserChatGPTAuthorization.email(fromTokenResponse: Self.tokenResponse()) == "ada@example.com")
        #expect(throws: BrowserChatGPTAuthorization.Failure.self) {
            try BrowserChatGPTAuthorization.credential(
                fromTokenResponse: Self.tokenResponse(scope: "openid profile"),
                clientID: "app_9",
            )
        }
    }
}

// MARK: - BrowserChatAgentFilesTests

struct BrowserChatAgentFilesTests {
    private static func files() -> BrowserChatAgentFiles {
        BrowserChatAgentFiles(root: FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatAgentFilesTests-\(UUID().uuidString)", isDirectory: true))
    }

    @Test func theDeviceIDIsMadeOnceAndSharedWithTheAgent() throws {
        let files = Self.files()
        defer { try? FileManager.default.removeItem(at: files.root) }
        let id = try files.deviceID()
        #expect(try files.deviceID() == id)
        let settings = try JSONSerialization.jsonObject(with: Data(contentsOf: files.settingsFile)) as? [String: Any]
        #expect(settings?["deviceId"] as? String == id.uuidString.lowercased())
    }

    @Test func signingInKeepsTheAgentsOtherCredentialsAndSigningOutRemovesOnlyChatGPT() throws {
        let files = Self.files()
        defer { try? FileManager.default.removeItem(at: files.root) }
        files.makeDirectories()
        try Data(#"{"openrouter": {"type": "api_key", "key": "k"}}"#.utf8).write(to: files.authFile)
        #expect(!files.isSignedIn)
        let credential = BrowserChatGPTCredential(
            access: "a",
            refresh: "r",
            expires: 1,
            clientId: "app_9",
            scopes: ["chatgpt.tokens.use.direct"],
        )
        try files.save(credential, account: .init(email: "ada@example.com"))
        #expect(files.isSignedIn)
        #expect(files.account?.email == "ada@example.com")
        let auth = try JSONSerialization.jsonObject(with: Data(contentsOf: files.authFile)) as? [String: Any]
        #expect((auth?["openai"] as? [String: Any])?["clientId"] as? String == "app_9")
        #expect(auth?["openrouter"] != nil)
        let permissions = try FileManager.default.attributesOfItem(atPath: files.authFile.path)[.posixPermissions]
        #expect(permissions as? Int == 0o600)
        #expect(!FileManager.default.fileExists(atPath: files.authFile.path + ".lock"), "The lock is let go")

        try files.signOut()
        #expect(!files.isSignedIn)
        #expect(files.account == nil)
        let after = try JSONSerialization.jsonObject(with: Data(contentsOf: files.authFile)) as? [String: Any]
        #expect(after?["openrouter"] != nil)
    }

    @Test func aStaleLockWithContentsIsLeftIntact() throws {
        let files = Self.files()
        defer { try? FileManager.default.removeItem(at: files.root) }
        files.makeDirectories()
        let lock = files.authFile.appendingPathExtension("lock")
        try FileManager.default.createDirectory(at: lock, withIntermediateDirectories: false)
        let marker = lock.appendingPathComponent("marker")
        try Data("keep".utf8).write(to: marker)
        try FileManager.default.setAttributes(
            [.modificationDate: Date(timeIntervalSinceNow: -30)],
            ofItemAtPath: lock.path,
        )
        #expect(throws: CocoaError(.fileLocking)) { try files.signOut() }
        #expect(try Data(contentsOf: marker) == Data("keep".utf8))
        try FileManager.default.removeItem(at: marker)
        try FileManager.default.setAttributes(
            [.modificationDate: Date(timeIntervalSinceNow: -30)],
            ofItemAtPath: lock.path,
        )
        try files.signOut()
        #expect(!FileManager.default.fileExists(atPath: lock.path))
    }

    @Test func aWriterHoldsTheGuardEvenWhenItsDirectoryLooksStale() throws {
        let files = Self.files()
        defer { try? FileManager.default.removeItem(at: files.root) }
        files.makeDirectories()
        let lock = files.authFile.path + ".lock"
        let other = open(files.authFile.path + ".guard", O_RDWR | O_CREAT | O_CLOEXEC, 0o600)
        try #require(other >= 0)
        defer { close(other) }
        #expect(throws: CocoaError(.fileWriteUnknown)) {
            try files.withAuthLock {
                try FileManager.default.setAttributes(
                    [.modificationDate: Date(timeIntervalSinceNow: -30)],
                    ofItemAtPath: lock,
                )
                let result = flock(other, LOCK_EX | LOCK_NB)
                let error = errno
                #expect(result == -1)
                #expect(error == EWOULDBLOCK)
                throw CocoaError(.fileWriteUnknown)
            }
        }
        #expect(!FileManager.default.fileExists(atPath: lock))
        #expect(flock(other, LOCK_EX | LOCK_NB) == 0)
    }

    @Test func aNewAgentStartsOnTheDefaultModelAndKeepsAChosenOne() throws {
        let files = Self.files()
        defer { try? FileManager.default.removeItem(at: files.root) }
        let id = try files.deviceID()
        try files.writeDefaultModel()
        var settings = try JSONSerialization.jsonObject(with: Data(contentsOf: files.settingsFile)) as? [String: Any]
        #expect(settings?["defaultProvider"] as? String == "openai")
        #expect(settings?["defaultModel"] as? String == "gpt-6.2-sol")
        #expect(settings?["defaultThinkingLevel"] as? String == "medium")
        #expect(settings?["deviceId"] as? String == id.uuidString.lowercased())

        // The person's last choice is kept, and a new launch leaves it.
        try files.saveDefaults(
            model: BrowserChatModelChoice(provider: "openai", id: "gpt-6.2-astra", name: "GPT-6.2 Astra"),
            thinkingLevel: "high",
        )
        try files.writeDefaultModel()
        settings = try JSONSerialization.jsonObject(with: Data(contentsOf: files.settingsFile)) as? [String: Any]
        #expect(settings?["defaultModel"] as? String == "gpt-6.2-astra")
        #expect(settings?["defaultThinkingLevel"] as? String == "high")
        #expect(settings?["deviceId"] as? String == id.uuidString.lowercased())
    }
}

// MARK: - BrowserChatTranscriptTests

struct BrowserChatTranscriptTests {
    @Test func recordsAreSplitAtLineFeedsOnly() {
        var buffer = Data("{\"a\":\"x\u{2028}y\"}\r\n{\"b\":1}\n{\"c\"".utf8)
        let records = BrowserChatAgentProcess.records(in: &buffer).map { String(decoding: $0, as: UTF8.self) }
        #expect(records == ["{\"a\":\"x\u{2028}y\"}", "{\"b\":1}"])
        #expect(String(decoding: buffer, as: UTF8.self) == "{\"c\"", "A partial record waits for its end")
    }

    @Test func aStoredConversationShowsItsMessagesAndTools() {
        let transcript = BrowserChatTranscript(messages: [
            ["role": "user", "content": "Find the train"],
            ["role": "assistant", "content": [
                ["type": "text", "text": "Looking."],
                [
                    "type": "toolCall",
                    "id": "c1",
                    "name": "mcp__openarc__browser_open",
                    "arguments": ["url": "https://www.sbb.ch/en"],
                ],
            ], "stopReason": "toolUse"],
            [
                "role": "toolResult",
                "toolCallId": "c1",
                "toolName": "mcp__openarc__browser_open",
                "content": [["type": "text", "text": "opened tab 4"]],
                "isError": false,
            ],
            ["role": "assistant", "content": [["type": "text", "text": "The 9:02 to Bern."]], "stopReason": "stop"],
        ])
        #expect(transcript.items.count == 4)
        guard case .user(_, "Find the train") = transcript.items[0],
              case .assistant(_, "Looking.", _) = transcript.items[1],
              case .tool(let tool) = transcript.items[2],
              case .assistant(_, "The 9:02 to Bern.", _) = transcript.items[3]
        else {
            Issue.record("Unexpected items: \(transcript.items)")
            return
        }
        #expect(tool.title == "\(BrowserStrings.chatToolOpen) sbb.ch/en")
        #expect(tool.state == .done)
        #expect(tool.output == "opened tab 4")
    }

    @Test func eventsStreamTheAnswerAndItsSteps() {
        var transcript = BrowserChatTranscript()
        transcript.apply(["type": "agent_start"])
        #expect(transcript.isRunning)
        transcript.apply(["type": "message_start", "message": ["role": "user", "content": "Hi"]])
        transcript.apply(["type": "message_start", "message": ["role": "assistant", "content": []]])
        transcript.apply(["type": "message_update", "assistantMessageEvent": ["type": "text_delta", "delta": "Hel"]])
        transcript.apply(["type": "message_update", "assistantMessageEvent": ["type": "text_delta", "delta": "lo"]])
        guard case .assistant(_, "Hello", _) = transcript.items.last else {
            Issue.record("No streamed text: \(transcript.items)")
            return
        }
        transcript.apply(["type": "message_end", "message": [
            "role": "assistant",
            "content": [["type": "text", "text": "Hello!"], ["type": "toolCall", "id": "c2", "name": "bash"]],
            "stopReason": "toolUse",
        ]])
        transcript.apply([
            "type": "tool_execution_start",
            "toolCallId": "c2",
            "toolName": "bash",
            "args": ["command": "ls ~/Downloads"],
        ])
        transcript.apply([
            "type": "extension_ui_request",
            "id": "q1",
            "method": "select",
            "title": "Run a command on this Mac?\nls ~/Downloads",
            "options": ["Allow", "Don't Allow"],
        ])
        let question = transcript.openQuestion
        #expect(question?.title == "Run a command on this Mac?")
        #expect(question?.detail == "ls ~/Downloads")
        transcript.answer(questionID: "q1", with: "Allow")
        #expect(transcript.openQuestion == nil)
        transcript.apply([
            "type": "tool_execution_end",
            "toolCallId": "c2",
            "toolName": "bash",
            "result": ["content": [["type": "text", "text": "a.pdf"]]],
            "isError": false,
        ])
        transcript.apply(["type": "agent_settled", "aborted": false])
        #expect(!transcript.isRunning)
        let kinds = transcript.items.map { item -> String in
            switch item {
            case .user: "user"
            case .assistant(_, let text, _): "assistant:\(text)"
            case .tool(let tool): "tool:\(tool.state)"
            case .question(let question): "question:\(question.answer ?? "-")"
            case .notice: "notice"
            }
        }
        #expect(kinds == ["user", "assistant:Hello!", "tool:done", "question:Allow"])
    }

    @Test(arguments: ["bash", "powershell"]) func shellCallsShowTheCommand(_ shell: String) {
        #expect(BrowserChatTranscript.title(toolName: shell, arguments: ["command": "echo hello"])
            == "\(BrowserStrings.chatToolCommand) echo hello")
    }

    @Test func aFileReadIsToldFromAPageRead() {
        #expect(BrowserChatTranscript.title(toolName: "read", arguments: ["path": "/tmp/notes.txt"])
            == "\(BrowserStrings.chatToolReadFile) /tmp/notes.txt")
        #expect(BrowserChatTranscript.title(toolName: "mcp__openarc__browser_read", arguments: [:])
            == BrowserStrings.chatToolReadPage)
    }

    @Test func cuaDriverCallsReadAsWorkInApps() {
        let title = { (name: String, arguments: [String: Any]) in
            BrowserChatTranscript.title(toolName: name, arguments: arguments)
        }
        #expect(title("tool_search", ["query": "windows"]) == BrowserStrings.chatToolAppsReady)
        #expect(title("mcp__computer__get_window_state", ["pid": 1]) == BrowserStrings.chatToolApps)
        #expect(title("mcp__computer__launch_app", ["name": "Notes"]) == "\(BrowserStrings.chatToolOpen) Notes")
        #expect(title("mcp__computer__hotkey", ["keys": ["cmd", "s"]]) == "\(BrowserStrings.chatToolPress) cmd+s")
        // The driver's click names no target the person would know.
        #expect(title("mcp__computer__click", ["element_token": "s1:4"]) == BrowserStrings.chatToolClick)
        #expect(title("mcp__computer__run_steps", ["steps": []]) == BrowserStrings.chatToolApp)
    }

    @Test func theChatGetsCuaDriverOnlyWhereItsInstallerPutsIt() {
        let app = "/Applications/CuaDriver.app/Contents/MacOS/cua-driver"
        let own = "/Users/me/Applications/CuaDriver.app/Contents/MacOS/cua-driver"
        #expect(BrowserChatPrompt.computerDriver(home: "/Users/me") { $0 == app } == app)
        #expect(BrowserChatPrompt.computerDriver(home: "/Users/me") { $0 == own } == own)
        #expect(BrowserChatPrompt.computerDriver(home: "/Users/me") { $0 == "/usr/local/bin/cua-driver" } == nil)
        let date = Date(timeIntervalSince1970: 0)
        let without = BrowserChatPrompt.system(workFolder: "/w", date: date, computer: false)
        #expect(without.hasSuffix(
            "reply.\n\nYou cannot see or control the other apps on the Mac. When a task needs one, tell the person "
                + "that Cua Driver, a separate app, lets the chat do that: they install it from "
                + "https://cua.ai/docs/cua-driver, then start a new chat.",
        ))
        #expect(!without.contains("mcp__computer__"))
        #expect(BrowserChatPrompt.system(workFolder: "/w", date: date, computer: true)
            .contains("reply.\n\nWith Cua Driver you can also see and control the other apps on the Mac."))
    }

    @Test func aFailedAnswerAndAnUnansweredQuestionShowAsSuch() {
        var transcript = BrowserChatTranscript()
        transcript.apply(["type": "agent_start"])
        transcript.apply(["type": "extension_ui_request", "id": "q1", "method": "confirm", "title": "Delete?"])
        #expect(transcript.openQuestion?.options == [BrowserStrings.chatAllow, BrowserStrings.chatDeny])
        transcript.apply(["type": "message_start", "message": ["role": "assistant", "content": []]])
        transcript.apply(["type": "message_end", "message": [
            "role": "assistant",
            "content": [],
            "stopReason": "error",
            "errorMessage": "429 usage limit reached",
        ]])
        transcript.apply(["type": "agent_settled", "aborted": false])
        #expect(transcript.openQuestion == nil, "The agent stopped waiting")
        #expect(transcript.items.contains { item in
            if case .notice(_, "429 usage limit reached", true) = item {
                true
            } else {
                false
            }
        })
    }
}

// MARK: - BrowserChatURLTests

struct BrowserChatURLTests {
    @Test func theAskRowsAddressCarriesItsText() {
        let ask = BrowserChatURL.askURLString(prompt: "weather in Bern & tomorrow?")
        #expect(BrowserChatURL.askPrompt(fromURLString: ask) == "weather in Bern & tomorrow?")
        #expect(BrowserChatURL.askPrompt(fromURLString: "openarc://notes/abc?ask=x") == nil)
        #expect(BrowserChatURL.askPrompt(fromURLString: "https://chat/?ask=x") == nil)
    }

    @Test func aChatIsNamedByItsFirstLine() {
        #expect(BrowserChatStore.title(from: "  Book a table\nfor two") == "Book a table")
        #expect(BrowserChatStore.title(from: "") == BrowserStrings.chatUntitled)
        let long = String(repeating: "word ", count: 20)
        let title = BrowserChatStore.title(from: long)
        #expect(title.hasSuffix("…"))
        #expect(title.count <= 61)
    }
}

// MARK: - BrowserChatSessionTests

/// A chat against a stand-in for the agent that speaks its protocol.
@MainActor struct BrowserChatSessionTests {
    private static let fakeAgent = #"""
    import json, sys
    def out(record):
        sys.stdout.write(json.dumps(record) + "\n")
        sys.stdout.flush()
    level = "medium"
    catalog_reads = 0
    for line in sys.stdin:
        command = json.loads(line)
        kind, rid = command.get("type"), command.get("id")
        def reply(data=None):
            out({"id": rid, "type": "response", "command": kind, "success": True, "data": data or {}})
        if kind == "get_messages":
            reply({"messages": [{"role": "user", "content": "Earlier"}]})
        elif kind == "get_state":
            reply({"model": {"provider": "openai", "id": "gpt-test", "name": "GPT Test"}, "thinkingLevel": level})
        elif kind == "get_available_thinking_levels":
            reply({"levels": ["off", "low", "medium", "high"]})
        elif kind == "set_thinking_level":
            level = command["level"]
            reply()
        elif kind == "get_available_models":
            catalog_reads += 1
            choices = [{"provider": "openai", "id": "gpt-test", "name": "GPT Test"}]
            if catalog_reads > 1:
                choices.append({"provider": "openai", "id": "gpt-6.3-astra", "name": "GPT-6.3 Astra"})
            reply({"models": choices})
        elif kind == "prompt":
            reply({"disposition": "started"})
            out({"type": "agent_start"})
            out({"type": "message_start", "message": {"role": "user", "content": command["message"]}})
            out({"type": "tool_execution_start", "toolCallId": "c1", "toolName": "bash", "args": {"command": "date"}})
            out({"type": "extension_ui_request", "id": "q1", "method": "select",
                 "title": "Run a command on this Mac?\ndate", "options": ["Allow", "Don't Allow"]})
        elif kind == "extension_ui_response":
            allowed = command.get("value") == "Allow"
            out({"type": "tool_execution_end", "toolCallId": "c1", "toolName": "bash", "isError": not allowed,
                 "result": {"content": [{"type": "text", "text": "Tue" if allowed else "blocked"}]}})
            out({"type": "message_start", "message": {"role": "assistant", "content": []}})
            out({"type": "message_update", "assistantMessageEvent": {"type": "text_delta", "delta": "It is Tuesday."}})
            out({"type": "message_end", "message": {"role": "assistant", "stopReason": "stop",
                 "content": [{"type": "text", "text": "It is Tuesday."}]}})
            out({"type": "agent_settled", "aborted": False})
        elif kind is not None:
            reply()
    """#

    private static func wait<T>(_ value: () -> T?) async throws -> T {
        for _ in 0..<200 {
            if let value = value() { return value }
            try await Task.sleep(for: .milliseconds(25))
        }
        throw CancellationError()
    }

    @Test func aMessageRunsToTheAnswerThroughTheAgentsQuestion() async throws {
        let folder = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatSessionTests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let script = folder.appendingPathComponent("agent.py")
        try Data(Self.fakeAgent.utf8).write(to: script)
        let session = BrowserChatSession(id: "c") {
            .init(
                executable: URL(fileURLWithPath: "/usr/bin/python3"),
                arguments: ["-I", "-u", script.path],
                environment: ["PATH": "/usr/bin:/bin"],
                directory: folder,
            )
        }
        var firstMessage: String?
        session.onFirstMessage = { firstMessage = $0 }
        var defaults = [String]()
        session.onChooseDefaults = { model, level in defaults.append("\(model?.id ?? "-") \(level ?? "-")") }

        await session.start()
        #expect(session.state == .ready)
        #expect(session.model == BrowserChatModelChoice(provider: "openai", id: "gpt-test", name: "GPT Test"))
        #expect(session.models.count == 1)
        await session.refreshCatalog()
        #expect(session.models.map(\.id) == ["gpt-test", "gpt-6.3-astra"])
        #expect(session.model?.id == "gpt-test")
        #expect(defaults.isEmpty)
        #expect(session.transcript.items.count == 1, "The stored conversation shows")

        await session.send("What day is it?")
        #expect(firstMessage == nil, "A chat with stored messages already has its name")
        let question = try await Self.wait { session.transcript.openQuestion }
        #expect(question.detail == "date")
        session.answer(question, with: "Allow")
        _ = try await Self.wait { session.transcript.isRunning ? nil : true }
        guard case .assistant(_, "It is Tuesday.", _) = session.transcript.items.last else {
            Issue.record("No answer: \(session.transcript.items)")
            return
        }
        #expect(session.thinkingLevel == "medium")
        #expect(session.thinkingLevels == ["off", "low", "medium", "high"])
        session.select(thinkingLevel: "high")
        #expect(session.thinkingLevel == "high")
        // The agent took it: a new state reads it back.
        session.select(BrowserChatModelChoice(provider: "openai", id: "gpt-other", name: "Other"))
        _ = try await Self.wait { session.model?.id == "gpt-test" && session.thinkingLevel == "high" ? true : nil }
        // Both choices become the next chats' defaults, as the agent reports them.
        _ = try await Self.wait { defaults.count == 2 ? true : nil }
        #expect(Set(defaults) == ["- high", "gpt-test high"])
        session.shutDown()
    }
}

// MARK: - BrowserChatModelTests

@MainActor struct BrowserChatModelTests {
    @Test func chatUsesTheWindowThemeUntilItFloatsOverThePage() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let store = BrowserChatStore(
            files: BrowserChatAgentFiles(root: root),
            installer: BrowserChatAgentInstaller(root: root.appendingPathComponent("Agent")),
        )
        let panel = BrowserChatPanelView(store: store)
        let background = try #require(panel.subviews.compactMap { $0 as? BrowserChromeBackgroundNSView }.first)
        let theme = BrowserSpaceTheme(key: .init(0.2, 0.4, 0.9))
        panel.setChrome(theme: theme, mode: .black, floating: true)
        #expect(!background.isHidden)
        #expect(background.mode == .black)
        #expect(panel.layer?.cornerRadius == BrowserChromeLayout.sidebarOverlayCornerRadius)
        #expect(panel.layer?.borderWidth == BrowserChromeLayout.sidebarOverlayBorderWidth)
        let toggle = try #require(panel.subviews
            .compactMap { $0 as? BrowserNativeChromeButton }
            .first { $0.accessibilityIdentifier() == "browser.chat-panel.toggle" })
        #expect(toggle.accessibilityLabel() == BrowserStrings.menuToggleChat)
        let title = try #require(panel.subviews.compactMap { $0 as? NSTextField }.first)
        let inset = BrowserChromeLayout.sidebarHoverOverlayEdgeInset
        panel.frame = NSRect(x: 0, y: inset, width: 400, height: 800 - 2 * inset)
        panel.layoutSubtreeIfNeeded()
        let previewTitle = title.frame
        let previewButton = toggle.frame
        #expect(previewTitle.midY == previewButton.midY)
        #expect(previewButton.midY == BrowserChromeLayout.browserContentEdgeInset + BrowserChromeLayout
            .pageToolbarHeight / 2)
        #expect(panel.appearance?.name == BrowserChromeColors.chromeAppearance(
            incognito: false,
            palette: theme.chromePalette,
        )?.name)
        panel.setChrome(theme: theme, mode: .black, floating: false, coveringPage: true)
        panel.frame = NSRect(x: 0, y: 0, width: 400, height: 800)
        panel.layoutSubtreeIfNeeded()
        #expect(title.frame == previewTitle)
        #expect(toggle.frame == previewButton)
        #expect(!background.isHidden)
        #expect(panel.layer?.borderWidth == 0)
        #expect(toggle.accessibilityLabel() == BrowserStrings.menuHideChat)
        panel.setChrome(theme: nil, mode: .blurred, floating: false)
        #expect(background.isHidden)
        #expect(panel.layer?.borderWidth == 0)
        #expect(panel.appearance == nil)
        #expect(toggle.accessibilityLabel() == BrowserStrings.menuHideChat)
        panel.setChrome(theme: theme, mode: .black, floating: false)
        #expect(background.isHidden)
        panel.setChrome(theme: theme, mode: .blurred, floating: false)
        #expect(background.isHidden)
        panel.setChrome(theme: theme, mode: .blurred, floating: true)
        #expect(background.plainFill == nil)
    }

    @MainActor @Test func windowThemeIsSharedBehindThePageAndChat() throws {
        let content = NSView(frame: NSRect(x: 0, y: 0, width: 1000, height: 700))
        content.addSubview(NSView())
        BrowserGPUIWindowTheme.apply(to: content, base: .black, theme: "", toward: "", progress: 0)
        let background = try #require(content.subviews.first as? BrowserChromeBackgroundNSView)
        #expect(background.plainFill == .black)
        content.setFrameSize(NSSize(width: 1300, height: 800))
        BrowserGPUIWindowTheme.apply(to: content, base: nil, theme: "", toward: "", progress: 0)
        #expect(content.subviews.count == 2)
        #expect(content.subviews.first === background)
        #expect(background.frame == content.bounds)
        #expect(background.plainFill == nil)
    }

    @Test func theChatPanelShowsBesideWhicheverTabIsOpen() throws {
        let driver = FakeBrowserTabDriver()
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserChatModelTests")))
        let model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(
                tabs: [.init(urlString: "https://example.com")],
            )),
            sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 0),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(),
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        let root = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatModelTests-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        #expect(!model.isCommandBarActionAvailable(.newChat), "No chats without the app's store")
        model.chatStore = BrowserChatStore(
            files: BrowserChatAgentFiles(root: root),
            installer: BrowserChatAgentInstaller(root: root.appendingPathComponent("Agent")),
        )
        #expect(model.isCommandBarActionAvailable(.newChat))
        #expect(!model.canAskChat, "The Ask row stays with the assistant's site until the person signs in")

        let tabCount = model.tabs.count
        model.presentCommandBar()
        #expect(model.commandBarModel.isPresented)
        #expect(model.toggleChatPanel())
        #expect(!model.commandBarModel.isPresented)
        #expect(model.isChatPanelPresented)
        let first = try #require(model.chatPanelChatID)
        #expect(model.tabs.count == tabCount, "The chat opens beside the page, not in a tab")
        #expect(model.chatPanelTitle == BrowserStrings.menuNewChat)
        #expect(model.showChatPanel(startingNewChatWith: nil))
        #expect(model.chatPanelChatID == first, "A chat nobody wrote in is reused")
        #expect(model.toggleChatPanel())
        #expect(!model.isChatPanelPresented)
        #expect(model.toggleChatPanel())
        #expect(model.chatPanelChatID == first, "Shown again, the panel has its chat")
        #expect(model.toggleChatPanel())
        model.userPreferencesStore.chatButtonShown = true
        let toolbar = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        toolbar.frame = NSRect(x: 0, y: 0, width: 900, height: 32)
        toolbar.refresh()
        toolbar.layoutSubtreeIfNeeded()
        let splitFrame = toolbar.splitButton.frame
        #expect(toolbar.chatButton.isEnabled)
        model.previewChatPanel()
        #expect(model.chatPanelPresentation == .preview)
        toolbar.refresh()
        toolbar.layoutSubtreeIfNeeded()
        #expect(toolbar.chatButton.isEnabled)
        #expect(!toolbar.chatButton.isHidden)
        #expect(toolbar.splitButton.frame == splitFrame)
        // The panel's own buttons leave a preview a preview: an earlier chat, and New Chat.
        model.showChatInPanel(id: first)
        #expect(model.chatPanelPresentation == .preview)
        model.startNewChatInPanel()
        #expect(model.chatPanelPresentation == .preview)
        #expect(model.chatPanelChatID == first, "A chat nobody wrote in is reused")
        #expect(model.toggleChatPanel())
        #expect(model.chatPanelPresentation == .pinned)
        toolbar.refresh()
        #expect(!toolbar.chatButton.isEnabled)
        #expect(model.chatPanelChatID == first)
        model.previewChatPanel()
        #expect(model.chatPanelPresentation == .pinned)
        #expect(model.toggleChatPanel())
        #expect(model.chatPanelPresentation == .hidden)
        toolbar.refresh()
        #expect(toolbar.chatButton.isEnabled)
        model.setChatPanelWidth(10000)
        #expect(model.chatPanelWidth == BrowserChromeModel.maxChatPanelWidth)
    }
}

// MARK: - BrowserChatViewTests

@MainActor struct BrowserChatViewTests {
    /// A page left the window's undo manager with a group open; typing in the field coalesced into it and threw.
    @Test func typingWhileTheWindowHoldsAnOpenUndoGroup() throws {
        let root = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatViewTests-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let files = BrowserChatAgentFiles(root: root)
        try files.save(
            BrowserChatGPTCredential(access: "a", refresh: "r", expires: 1, clientId: "c", scopes: []),
            account: .init(email: nil),
        )
        // An installed agent, as the field shows only then.
        let program = root.appendingPathComponent("Agent/pi-\(BrowserChatAgentRelease.current.version)/pi/pi")
        try FileManager.default.createDirectory(
            at: program.deletingLastPathComponent(),
            withIntermediateDirectories: true,
        )
        try Data("#!/bin/sh\n".utf8).write(to: program)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: program.path)
        let store = BrowserChatStore(
            files: files,
            installer: BrowserChatAgentInstaller(root: root.appendingPathComponent("Agent")),
        )
        let view = BrowserChatView(chatID: "probe", store: store)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 900, height: 700),
            styleMask: [.titled],
            backing: .buffered,
            defer: false,
        )
        window.contentView = view
        view.frame = try #require(window.contentView?.bounds)
        view.layoutSubtreeIfNeeded()
        #expect(view.focus())
        let windowUndo = try #require(window.undoManager)
        windowUndo.groupsByEvent = false
        windowUndo.beginUndoGrouping()
        defer { windowUndo.endUndoGrouping() }
        for character in "Open example.com" {
            let event = try #require(NSEvent.keyEvent(
                with: .keyDown,
                location: .zero,
                modifierFlags: [],
                timestamp: 0,
                windowNumber: window.windowNumber,
                context: nil,
                characters: String(character),
                charactersIgnoringModifiers: String(character),
                isARepeat: false,
                keyCode: 0,
            ))
            window.sendEvent(event)
        }
        view.layoutSubtreeIfNeeded()
        let field = try #require(window.firstResponder as? NSTextView)
        #expect(field.string == "Open example.com")
        #expect(field.undoManager !== windowUndo, "The field keeps its own history")
    }
}

// MARK: - BrowserChatPanelGeometryTests

struct BrowserChatPanelGeometryTests {
    private static func layout(_ position: BrowserSidebarPosition, chat: CGFloat?) -> BrowserWindowChromeLayout {
        BrowserWindowChromeLayout(
            windowSize: CGSize(width: 1200, height: 800),
            sidebarWidth: 240,
            isSidebarVisible: true,
            isHoverSidebarPresented: false,
            isOverlayChromeVisible: false,
            isFullscreen: false,
            showsSiteToolbar: false,
            showsBookmarksBar: false,
            extensionSidePanelWidth: nil,
            sidebarPosition: position,
            chatPanelWidth: chat,
        )
    }

    @Test func previewKeepsThePanelWidthAndLeavesThePageInPlace() {
        let inset = BrowserChromeLayout.sidebarHoverOverlayEdgeInset
        for side in [BrowserSidebarPosition.left, .right] {
            var preview = Self.layout(side, chat: 456)
            preview.isChatOverlay = true
            #expect(preview.contentFrame == Self.layout(side, chat: nil).contentFrame)
            #expect(preview.chatFrame.width == 456)
            #expect(preview.chatFrame.minY == inset)
            #expect(preview.chatFrame.maxY == 800 - inset)
            #expect(preview.chatFrame.minX == (side == .left ? 1200 - 456 - inset : inset))
            #expect(preview.hiddenChatFrame.size == preview.chatFrame.size)
            #expect(preview.chatFrame.contains(preview.chatResizeFrame), "The preview's own inner edge resizes it")
            #expect(side == .left
                ? preview.chatResizeFrame.minX == preview.chatFrame.minX
                : preview.chatResizeFrame.maxX == preview.chatFrame.maxX)
            let pinned = Self.layout(side, chat: 456)
            #expect(preview.chatFrame == pinned.chatFrame
                .offsetBy(dx: side == .left ? -inset : inset, dy: 0)
                .insetBy(dx: 0, dy: inset))
        }
    }

    @Test func theChatSitsAcrossFromTheSidebar() {
        let gap = BrowserChromeLayout.sidebarOuterPadding
        let left = Self.layout(.left, chat: 400)
        #expect(left.chatFrame == CGRect(x: 800, y: 0, width: 400, height: 800))
        #expect(left.contentFrame.maxX == left.chatFrame.minX - gap)
        #expect(left.contentFrame.minX == Self.layout(.left, chat: nil).contentFrame.minX)
        #expect(left.chatResizeFrame.maxX == left.chatFrame.minX, "The handle is on the page's side")
        #expect(left.hiddenChatFrame.minX == 1200)

        let right = Self.layout(.right, chat: 400)
        #expect(right.chatFrame.minX == 0)
        #expect(right.contentFrame.minX == 400 + gap)
        #expect(right.contentFrame.maxX == Self.layout(.right, chat: nil).contentFrame.maxX)
        #expect(right.chatResizeFrame.minX == right.chatFrame.maxX)
        #expect(right.hiddenChatFrame.maxX == 0)
        #expect(right.contentFrame.width == left.contentFrame.width)
    }
}

// MARK: - BrowserChatAgentInstallerTests

@MainActor struct BrowserChatAgentInstallerTests {
    /// A release archive laid out as pi's: `pi/pi` and a file beside it.
    private static func archive(in folder: URL) throws -> URL {
        let source = folder.appendingPathComponent("source/pi", isDirectory: true)
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: true)
        let program = source.appendingPathComponent("pi")
        try Data("#!/bin/sh\necho 1.8.0\n".utf8).write(to: program)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: program.path)
        try Data("{}".utf8).write(to: source.appendingPathComponent("package.json"))
        let archive = folder.appendingPathComponent("pi.tar.gz")
        let tar = Process()
        tar.executableURL = URL(fileURLWithPath: "/usr/bin/tar")
        tar.arguments = ["-czf", archive.path, "-C", folder.appendingPathComponent("source").path, "pi"]
        try tar.run()
        tar.waitUntilExit()
        return archive
    }

    private static func waitUntilSettled(_ installer: BrowserChatAgentInstaller) async throws {
        for _ in 0..<200 {
            switch installer.state {
            case .failed, .installed, .notInstalled: return
            default: try await Task.sleep(for: .milliseconds(25))
            }
        }
    }

    @Test func installsAMatchingDownloadAndRemovesIt() async throws {
        let folder = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatAgentInstallerTests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let archive = try Self.archive(in: folder)
        let release = try BrowserChatAgentRelease(
            version: "9.9.9",
            url: archive,
            sha256: BrowserChatAgentInstaller.sha256(of: archive),
            size: 100,
        )
        let root = folder.appendingPathComponent("Agent", isDirectory: true)
        let installer = BrowserChatAgentInstaller(root: root, release: release)
        #expect(installer.state == .notInstalled)
        installer.install()
        try await Self.waitUntilSettled(installer)
        #expect(installer.state == .installed)
        #expect(FileManager.default.isExecutableFile(atPath: installer.executable.path))
        #expect(installer.executable.path.hasSuffix("Agent/pi-9.9.9/pi/pi"))
        #expect(BrowserChatAgentInstaller(root: root, release: release).isInstalled, "A new launch finds it")
        installer.remove()
        #expect(!FileManager.default.fileExists(atPath: root.path))
        #expect(installer.state == .notInstalled)
    }

    @Test func aDownloadThatDoesNotMatchIsRefused() async throws {
        let folder = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatAgentInstallerTests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let release = try BrowserChatAgentRelease(
            version: "9.9.9",
            url: Self.archive(in: folder),
            sha256: String(repeating: "0", count: 64),
            size: 100,
        )
        let installer = BrowserChatAgentInstaller(root: folder.appendingPathComponent("Agent"), release: release)
        installer.install()
        try await Self.waitUntilSettled(installer)
        #expect(installer.state == .failed(BrowserStrings.chatInstallChecksum))
        #expect(!FileManager.default.fileExists(atPath: installer.executable.path))
    }
}

// MARK: - BrowserChatFastModeTests

@MainActor struct BrowserChatFastModeTests {
    @Test func fastIsOneSwitchKeptWhereTheAgentReadsIt() {
        let root = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatFastModeTests-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let files = BrowserChatAgentFiles(root: root)
        let store = BrowserChatStore(
            files: files,
            installer: BrowserChatAgentInstaller(root: root.appendingPathComponent("Pi")),
        )
        #expect(!store.isFastMode)
        store.isFastMode = true
        #expect(FileManager.default.fileExists(atPath: files.fastModeFile.path))
        #expect(
            BrowserChatStore(files: files, installer: store.installer).isFastMode,
            "It stays on for the next launch",
        )
        store.isFastMode = false
        #expect(!FileManager.default.fileExists(atPath: files.fastModeFile.path))
        #expect(BrowserChatComposer.effortTitle("xhigh") == BrowserStrings.chatEffortExtraHigh)
    }
}

// MARK: - BrowserChatModelListTests

@MainActor struct BrowserChatModelListTests {
    private static func model(_ id: String, provider: String = "openai") -> BrowserChatModelChoice {
        BrowserChatModelChoice(provider: provider, id: id, name: id)
    }

    @Test func theMenuListsTheDefaultFewAndTheModelInUse() {
        let models = [
            "gpt-4o",
            "chat-latest",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-6.2-astra",
            "gpt-6.2-astra-healthcare",
            "gpt-6.3-astra",
            "gpt-6.2-sol",
            "o3",
        ].map { Self.model($0) }
        let listed = BrowserChatModelList.menu(
            models: models,
            shown: BrowserChatModelList.defaultShown,
            current: Self.model("gpt-6.2-sol"),
        )
        #expect(listed.map(\.id) == ["chat-latest", "gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra"])
        let withOld = BrowserChatModelList.menu(
            models: models,
            shown: BrowserChatModelList.defaultShown,
            current: Self.model("o3"),
        )
        #expect(withOld.map(\.id) == ["chat-latest", "gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "o3"])
        let otherPlan = [Self.model("a", provider: "other"), Self.model("b", provider: "other")]
        #expect(
            BrowserChatModelList.menu(models: otherPlan, shown: BrowserChatModelList.defaultShown, current: nil)
                == otherPlan,
            "A plan without the default models lists all of its own",
        )
    }

    @Test func newerModelsComeFirst() {
        let names = [
            ("chat-latest", "Chat Latest"), ("gpt-4.1", "GPT-4.1"), ("gpt-4o", "GPT-4o"), ("gpt-5", "GPT-5"),
            ("gpt-5.4-mini", "GPT-5.4 mini"), ("gpt-5.4", "GPT-5.4"), ("gpt-6-sol", "GPT-6 Sol"),
            ("gpt-6.1-terra", "GPT-6.1 Terra"), ("gpt-6.2-astra", "GPT-6.2 Astra"), ("gpt-6.2-sol", "GPT-6.2 Sol"),
            ("gpt-daybreak-blue-latest", "Daybreak Blue"), ("o3", "o3"), ("o3-pro", "o3-pro"),
        ]
        let models = names.map { BrowserChatModelChoice(provider: "openai", id: $0.0, name: $0.1) }
        #expect(BrowserChatModelList.sorted(models.shuffled()).map(\.name) == [
            "Chat Latest", "GPT-6.2 Astra", "GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-6 Sol", "GPT-5.4", "GPT-5.4 mini",
            "GPT-5", "o3", "o3-pro", "GPT-4.1", "GPT-4o", "Daybreak Blue",
        ])
    }

    @Test func shownModelsAreKeptForTheNextLaunch() {
        let root = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserChatModelListTests-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let files = BrowserChatAgentFiles(root: root)
        let installer = BrowserChatAgentInstaller(root: root.appendingPathComponent("Pi"))
        let store = BrowserChatStore(files: files, installer: installer)
        #expect(store.shownModels == BrowserChatModelList.defaultShown)
        store.shownModels.insert("openai/o3")
        #expect(BrowserChatStore(files: files, installer: installer).shownModels.contains("openai/o3"))
        store.shownModels = BrowserChatModelList.defaultShown
        #expect(BrowserChatStore(files: files, installer: installer).shownModels == BrowserChatModelList.defaultShown)
    }
}

// MARK: - BrowserDictationTests

struct BrowserDictationTests {
    @Test func whisperGetsTheRecordingTheModelAndTheLanguage() throws {
        let transcriber = BrowserWhisperTranscriber(apiKey: "sk-test", language: "ru-US")
        let request = transcriber.request(for: Data("AUDIO".utf8), fileName: "take.m4a")
        #expect(request.url == BrowserWhisperTranscriber.endpoint)
        #expect(request.httpMethod == "POST")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer sk-test")
        let contentType = try #require(request.value(forHTTPHeaderField: "Content-Type"))
        let boundary = try #require(contentType.components(separatedBy: "boundary=").last)
        let body = try String(decoding: #require(request.httpBody), as: UTF8.self)
        #expect(body.contains("name=\"model\"\r\n\r\nwhisper-1\r\n"))
        #expect(body.contains("name=\"language\"\r\n\r\nru\r\n"))
        #expect(body.contains("name=\"file\"; filename=\"take.m4a\""))
        #expect(body.contains("\r\n\r\nAUDIO\r\n--\(boundary)--\r\n"))

        let automatic = BrowserWhisperTranscriber(apiKey: "sk-test").request(for: Data(), fileName: "a.m4a")
        let automaticBody = try String(decoding: #require(automatic.httpBody), as: UTF8.self)
        #expect(!automaticBody.contains("name=\"language\""), "Whisper tells the language itself")
    }

    @Test func whisperAnswersAreReadOrExplained() throws {
        #expect(try BrowserWhisperTranscriber.text(fromResponse: Data(#"{"text": " Привет. "}"#.utf8), status: 200)
            == "Привет.")
        #expect(throws: BrowserWhisperTranscriber.Failure.self) {
            try BrowserWhisperTranscriber.text(
                fromResponse: Data(#"{"error": {"message": "Incorrect API key"}}"#.utf8),
                status: 401,
            )
        }
        do {
            _ = try BrowserWhisperTranscriber.text(
                fromResponse: Data(#"{"error": {"message": "Incorrect API key"}}"#.utf8),
                status: 401,
            )
        } catch BrowserWhisperTranscriber.Failure.service(let status, let message) {
            #expect(status == 401)
            #expect(message == "Incorrect API key")
        }
    }

    @Test func theSettingsPickTheTranscriber() throws {
        if #available(macOS 26.0, *), BrowserDictationEngine.isSystemAvailable {
            #expect(try BrowserDictationConfiguration().transcriber() is BrowserSystemDictationTranscriber)
            #expect(BrowserSystemDictationTranscriber
                .join([" Hello,", "", "this is a test. "]) == "Hello, this is a test.")
        } else {
            #expect(throws: BrowserDictationConfiguration.Failure.self) {
                try BrowserDictationConfiguration().transcriber()
            }
            let fallback = try BrowserDictationConfiguration(openAIKey: "sk-1").transcriber()
            #expect(fallback is BrowserWhisperTranscriber)
        }
        #expect(throws: BrowserDictationConfiguration.Failure.self) {
            try BrowserDictationConfiguration(engine: .openAI, openAIKey: nil).transcriber()
        }
        let whisper = try BrowserDictationConfiguration(engine: .openAI, language: "en-US", openAIKey: "sk-1")
            .transcriber() as? BrowserWhisperTranscriber
        #expect(whisper?.apiKey == "sk-1")
        #expect(whisper?.language == "en-US")
    }

    @MainActor @Test func commandShiftDDictatesOnlyInTheMessageField() throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 300, height: 200),
            styleMask: [],
            backing: .buffered,
            defer: false,
        )
        let field = BrowserChatTextView(frame: NSRect(x: 0, y: 0, width: 200, height: 20))
        var toggles = 0
        field.onToggleDictation = { toggles += 1 }
        window.contentView?.addSubview(field)
        func event(_ characters: String, keyCode: UInt16, modifiers: NSEvent.ModifierFlags) throws -> NSEvent {
            try #require(NSEvent.keyEvent(
                with: .keyDown,
                location: .zero,
                modifierFlags: modifiers,
                timestamp: 0,
                windowNumber: window.windowNumber,
                context: nil,
                characters: characters,
                charactersIgnoringModifiers: characters,
                isARepeat: false,
                keyCode: keyCode,
            ))
        }
        #expect(window.makeFirstResponder(field))
        // The D key on a Russian layout types "в"; dictation follows the key, not the letter.
        #expect(try BrowserChatTextView.handleDictationShortcut(event("в", keyCode: 2, modifiers: [.command, .shift])))
        #expect(try !BrowserChatTextView.handleDictationShortcut(event("d", keyCode: 2, modifiers: [.command])))
        #expect(toggles == 1)
        window.makeFirstResponder(nil)
        #expect(try !BrowserChatTextView.handleDictationShortcut(event("d", keyCode: 2, modifiers: [.command, .shift])))
        #expect(toggles == 1)
    }
}

// MARK: - BrowserChatHTMLTests

struct BrowserChatHTMLTests {
    @Test func showHTMLCallsCarryTheirPageLiveAndStored() {
        var live = BrowserChatTranscript()
        live.apply([
            "type": "tool_execution_start",
            "toolCallId": "h1",
            "toolName": "show_html",
            "args": ["title": "Fruit", "html": "<p>5</p>"],
        ])
        guard case .tool(let tool) = live.items.first else {
            Issue.record("No row: \(live.items)")
            return
        }
        #expect(tool.html == "<p>5</p>")
        #expect(tool.htmlTitle == "Fruit")

        let stored = BrowserChatTranscript(messages: [
            ["role": "assistant", "content": [
                ["type": "toolCall", "id": "h2", "name": "show_html", "arguments": ["html": "<svg/>"]],
            ]],
            ["role": "toolResult", "toolCallId": "h2", "content": [["type": "text", "text": "Shown"]]],
        ])
        guard case .tool(let storedTool) = stored.items.first else {
            Issue.record("No stored row: \(stored.items)")
            return
        }
        #expect(storedTool.html == "<svg/>")
        #expect(storedTool.state == .done)

        var other = BrowserChatTranscript()
        other.apply(["type": "tool_execution_start", "toolCallId": "b", "toolName": "bash", "args": ["command": "ls"]])
        guard case .tool(let bash) = other.items.first else { return }
        #expect(bash.html == nil, "Other tools show as rows")
    }

    @Test func thePageGetsThePolicyBeforeAnythingOfItsOwn() throws {
        let policy = BrowserChatHTMLDocument.contentSecurityPolicy
        #expect(policy.contains("default-src 'none'"))
        #expect(policy.contains("connect-src 'none'"))
        #expect(policy.contains("https://cdn.jsdelivr.net"))

        let whole = BrowserChatHTMLDocument
            .prepared("<!doctype html><html lang=en><HEAD><script>x()</script></head></html>")
        let meta = whole.range(of: "Content-Security-Policy")
        let script = whole.range(of: "<script>")
        #expect(try meta != nil && script != nil && #require(meta?.lowerBound) < #require(script?.lowerBound))
        #expect(whole.hasPrefix("<!doctype html>"), "The doctype stays first")

        let noHead = BrowserChatHTMLDocument.prepared("<html><body>Hi</body></html>")
        #expect(noHead.contains("<html><head><meta charset"))

        let fragment = BrowserChatHTMLDocument.prepared("<svg></svg>")
        #expect(fragment.hasPrefix("<!doctype html><html><head>"))
        #expect(fragment.hasSuffix("<body><svg></svg></body></html>"))

        #expect(BrowserChatHTMLDocument.fileName(title: "Fruit / counts?") == "Fruit  counts.html")
        #expect(BrowserChatHTMLDocument.fileName(title: "") == "Chat.html")
    }
}
