// BrowserGPUIPasskeysTests.swift

import Foundation
import Testing

@MainActor struct BrowserGPUIPasskeysTests {
    @Test func `messages end at a zero byte and an unfinished one waits`() {
        var buffer = Data("{\"id\":1}\0{\"id\":2}\0{\"id".utf8)
        #expect(BrowserDevToolsPipe.messages(in: &buffer) == [Data("{\"id\":1}".utf8), Data("{\"id\":2}".utf8)])
        buffer.append(Data("\":3}\0".utf8))
        #expect(BrowserDevToolsPipe.messages(in: &buffer) == [Data("{\"id\":3}".utf8)])
        #expect(buffer.isEmpty)
    }

    @Test(arguments: [
        ("https://user:word@Example.com/sign/in?next=1#top", "https://example.com", "/sign/in", "example.com"),
        ("https://example.com:443/", "https://example.com", "/", "example.com"),
        ("https://example.com:8443", "https://example.com:8443", "", "example.com:8443"),
        ("http://localhost:3000/a", "http://localhost:3000", "/a", "localhost:3000"),
    ]) func `a page's address gives its origin and path`(
        address: String,
        origin: String,
        path: String,
        host: String,
    ) throws {
        let site = try #require(BrowserGPUIPasskeys.site(of: address))
        #expect(site.origin == origin)
        #expect(site.path == path)
        #expect(site.host == host)
    }

    @Test(arguments: [
        "http://example.com/",
        "http://localhost.example.com/",
        "file:///a",
        "about:blank",
        "",
        "https://",
    ]) func `an address without passkeys is left alone`(address: String) {
        #expect(BrowserGPUIPasskeys.site(of: address) == nil)
    }

    @Test func `the pages tried are the site's own and the asking one comes last`() {
        #expect(BrowserChromePasskeyWindow.pages(origin: "https://a.example", path: "/in") == [
            "https://a.example/robots.txt", "https://a.example/.well-known/security.txt", "https://a.example/in",
        ])
        #expect(BrowserChromePasskeyWindow.pages(origin: "https://a.example", path: "").last == "https://a.example/")
        #expect(BrowserChromePasskeyWindow.pages(origin: "https://a.example", path: "/robots.txt").count == 2)
    }

    @Test func `a site's options cannot leave their string in the script`() {
        let script = BrowserChromePasskeyWindow.script(
            kind: .get, options: "\"]);alert(1);//\n", origin: "https://a.example", title: "a.example",
        )
        #expect(script.hasSuffix(#"(...["get","\"]);alert(1);\/\/\n","https:\/\/a.example","a.example"])"#))
    }

    @Test func `answers go from Chrome's page to the asking one`() throws {
        let given = BrowserChromePasskeyWindow.outcome(of: #"{"tag":"credential","json":"{\"id\":\"x\"}"}"#)
        #expect(given == .credential(#"{"id":"x"}"#))
        let refused = BrowserChromePasskeyWindow
            .outcome(of: #"{"tag":"error","name":"NotAllowedError","message":"no"}"#)
        #expect(refused == .error(name: "NotAllowedError", message: "no"))
        #expect(BrowserChromePasskeyWindow.outcome(of: "{}") == nil)

        let answer = try BrowserGPUIPasskeys.answer(#require(given), to: "7")
        let object = try JSONSerialization.jsonObject(with: Data(answer.utf8)) as? [String: String]
        #expect(object == ["id": "7", "tag": "credential", "json": #"{"id":"x"}"#])
    }

    @Test func `passkeys go through Chrome until the person turns it off`() {
        #expect(BrowserGPUIPasskeys.isWanted(nil))
        #expect(BrowserGPUIPasskeys.isWanted(true))
        #expect(!BrowserGPUIPasskeys.isWanted(false))
    }

    @Test func `a sign-in names the site's passkeys or the ones it lists`() {
        let any = BrowserGPUIPasskeys.wanted(options: #"{"challenge":"AA"}"#, host: "localhost:3000")
        #expect(any == .init(relyingParty: "localhost", credentialIDs: []))
        let listed = BrowserGPUIPasskeys.wanted(
            options: #"{"rpId":"Example.com","allowCredentials":[{"id":"-_8","type":"public-key"}]}"#,
            host: "login.example.com",
        )
        #expect(listed == .init(relyingParty: "example.com", credentialIDs: [Data([0xFB, 0xFF])]))
    }

    @Test(arguments: [
        #"{"rpId":"other.example"}"#,
        #"{"rpId":"ample.com"}"#,
        #"{"rpId":""}"#,
        #"{"allowCredentials":[{"id":"*"}]}"#,
        "[]",
    ]) func `OpenArc's own passkeys are not looked up for another site or an unread ID`(options: String) {
        #expect(BrowserGPUIPasskeys.wanted(options: options, host: "example.com") == nil)
    }

    @Test func `a site OpenArc keeps a passkey for stays with the engine, which offers others`() throws {
        let passkeys = BrowserGPUIPasskeys()
        var offered = [Bool]()
        var answers = [String]()
        let engine = BrowserGPUIPasskeys.Engine(keeps: { _ in true }, offersOthers: { offered.append($0) })
        func post(_ json: String) throws {
            let message = try JSONDecoder().decode(BrowserGPUIPasskeys.Message.self, from: Data(json.utf8))
            passkeys.receive(message, address: "https://example.com/", window: nil, engine: engine) {
                answers.append($0)
            }
        }
        // Without Chrome on the test's Mac nothing is offered.
        try #require(BrowserGPUIPasskeys.isOn)
        try post(#"{"op":"ask","id":"1","kind":"get","options":"{}"}"#)
        #expect(offered.last == true)
        #expect(answers.last == BrowserGPUIPasskeys.own("1"))
        // The person closed the engine's sheet without choosing other ones.
        try post(#"{"op":"other","id":"2","kind":"get","options":"{}"}"#)
        #expect(offered.last == false)
        #expect(answers.last?.contains("unavailable") == true)
        try post(#"{"op":"ask","id":"3","kind":"get","options":"{}"}"#)
        try post(#"{"op":"settled"}"#)
        #expect(offered.last == false)
    }

    @Test func `Chrome's window opens over the asking one`() {
        let window = NSRect(x: 100, y: 200, width: 1000, height: 900)
        let frame = BrowserGPUIPasskeys.frame(over: window, screenHeight: 1200)
        #expect(frame.midX == window.midX)
        #expect(frame.minY == 1200 - window.maxY + ((900 - frame.height) / 3).rounded())
    }

    @Test func `a browser that ends fails what it was asked`() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "OpenArcPipe-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let pipe = try BrowserDevToolsPipe(
            executable: URL(filePath: "/usr/bin/true"), arguments: [], temporaryFolder: folder,
        )
        await #expect(throws: BrowserDevToolsPipe.Failure.ended) {
            _ = try await pipe.send("Target.getTargets", timeout: .seconds(10))
        }
        pipe.close()
    }

    @Test func `a command gets the answer with its number`() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "OpenArcPipe-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        // Answers any command after an event, as a browser does.
        let script = #"IFS= read -r -d '' line <&3; printf '{"method":"e"}\0{"id":1,"result":{"ok":true}}\0' >&4; sleep 5"#
        let pipe = try BrowserDevToolsPipe(
            executable: URL(filePath: "/bin/bash"), arguments: ["-c", script], temporaryFolder: folder,
        )
        let result = try await pipe.send("Browser.getVersion", timeout: .seconds(10))
        #expect(result["ok"] as? Bool == true)
        pipe.close()
    }
}
