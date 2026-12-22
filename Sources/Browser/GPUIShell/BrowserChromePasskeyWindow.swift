// BrowserChromePasskeyWindow.swift

import AppKit

/// One passkey request in a small window of the Google Chrome installed on this Mac.
///
/// Chrome may use iCloud Keychain's passkeys, which macOS gives only to browsers Apple approved. OpenArc starts it
/// with an empty profile that is deleted afterwards, so the person's Chrome, open or not, is left alone and no history
/// stays, and drives it over a pair of pipes only the two processes hold. The window opens a page of the asking site's
/// origin, because the signed answer names it, and Chrome checks the site, the passkey and the person there as it
/// always does.
@MainActor final class BrowserChromePasskeyWindow {
    enum Kind: String, Decodable {
        case create
        case get
    }

    enum Outcome: Equatable {
        /// `PublicKeyCredential.toJSON()`.
        case credential(String)
        case error(name: String, message: String)
        /// Chrome never asked the person, so OpenArc's own passkeys should.
        case unavailable(String)

        static let notAllowed = Self.error(
            name: "NotAllowedError", message: "The operation either timed out or was not allowed.",
        )
    }

    private struct Failure: Error {
        let reason: String
    }

    static let size = NSSize(width: 480, height: 620)

    private static let answerTimeout = Duration.seconds(300)
    private static let startTimeout = Duration.seconds(20)
    private static let pageTimeout = Duration.seconds(10)

    // MARK: Ceremony

    private static let ceremony = """
    async (kind, options, origin, title) => {
      if (self.origin !== origin || !isSecureContext || !self.PublicKeyCredential) {
        return JSON.stringify({ tag: "unavailable", reason: "wrong page" });
      }
      const page = document.documentElement;
      const heading = document.createElement("h1");
      heading.textContent = title;
      page.replaceChildren(heading);
      document.title = title;
      Object.assign(page.style, {
        colorScheme: "light dark", background: "Canvas", color: "CanvasText", height: "100%", display: "flex",
        alignItems: "flex-end", font: "20px -apple-system, system-ui",
      });
      Object.assign(heading.style, { margin: "28px", font: "600 20px/1.25 -apple-system, system-ui", overflowWrap: "anywhere" });
      for (let i = 0; i < 30 && !document.hasFocus(); i++) await new Promise((done) => setTimeout(done, 100));
      try {
        const parse = kind === "get" ? "parseRequestOptionsFromJSON" : "parseCreationOptionsFromJSON";
        const publicKey = PublicKeyCredential[parse](JSON.parse(options));
        // This profile is deleted, and a passkey Chrome keeps in it would be lost: only one that syncs will do.
        if (kind === "create") {
          publicKey.authenticatorSelection = {
            ...publicKey.authenticatorSelection,
            authenticatorAttachment: "platform", residentKey: "required", requireResidentKey: true,
          };
        }
        const credential = await navigator.credentials[kind]({ publicKey });
        const syncs = 0x08;
        if (kind === "create" && !(new Uint8Array(credential.response.getAuthenticatorData())[32] & syncs)) {
          return JSON.stringify({ tag: "error", name: "NotAllowedError", message: "The passkey would not be kept." });
        }
        return JSON.stringify({ tag: "credential", json: JSON.stringify(credential) });
      } catch (error) {
        return JSON.stringify({ tag: "error", name: String(error.name), message: String(error.message) });
      }
    }
    """

    /// Whether Chrome's window came forward with the request.
    private(set) var askedPerson = false

    private let connection: BrowserDevToolsPipe
    private var closed = false

    /// `frame` is the window's place in Chrome's screen coordinates (from the top left).
    init(chrome: URL, frame: CGRect) throws {
        let profile = FileManager.default
            .temporaryDirectory
            .appending(path: "OpenArcPasskeys-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(
            at: profile, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700],
        )
        let settings = profile.appending(path: "Default", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: settings, withIntermediateDirectories: true)
        // Without it Chrome may keep a new passkey in this profile, depending on the Mac's iCloud settings.
        try Data(#"{"webauthn":{"create_in_icloud_keychain":true}}"#.utf8)
            .write(to: settings.appending(path: "Preferences"))
        self.connection = try BrowserDevToolsPipe(executable: chrome, arguments: [
            "--user-data-dir=\(profile.path)",
            "--remote-debugging-pipe",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-sync",
            "--disable-component-update",
            "--window-size=\(Int(frame.width)),\(Int(frame.height))",
            "--window-position=\(Int(frame.minX)),\(Int(frame.minY))",
            "--app=data:text/html,<meta name=color-scheme content='light dark'><title>%20</title>",
        ], temporaryFolder: profile)
    }

    /// The request on the site's page: covers whatever the page shows, asks, and answers with JSON.
    static func script(kind: Kind, options: String, origin: String, title: String) -> String {
        let values = [kind.rawValue, options, origin, title]
        let arguments = (try? JSONSerialization.data(withJSONObject: values))
            .map { String(decoding: $0, as: UTF8.self) }
        return "(\(ceremony))(...\(arguments ?? "[]"))"
    }

    /// Addresses of `origin` to try, in order: small files that run none of the site's code, then the asking page's.
    static func pages(origin: String, path: String) -> [String] {
        var seen = Set<String>()
        return ["/robots.txt", "/.well-known/security.txt", path.hasPrefix("/") ? path : "/"]
            .filter { seen.insert($0).inserted }
            .map { origin + $0 }
    }

    static func outcome(of json: String) -> Outcome? {
        guard
            let object = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: String],
            let tag = object["tag"]
        else { return nil }
        return switch tag {
        case "credential": object["json"].map(Outcome.credential)
        case "error": .error(name: object["name"] ?? "UnknownError", message: object["message"] ?? "")
        case "unavailable": .unavailable(object["reason"] ?? "")
        default: nil
        }
    }

    /// Asks, and closes the window and its Chrome whatever the answer is.
    func ask(kind: Kind, options: String, origin: String, path: String, title: String) async -> Outcome {
        defer { close() }
        do {
            let session = try await openPage()
            for page in Self.pages(origin: origin, path: path) {
                guard try await load(page, origin: origin, session: session) else { continue }
                NSRunningApplication(processIdentifier: connection.processIdentifier)?.activate()
                askedPerson = true
                let script = Self.script(kind: kind, options: options, origin: origin, title: title)
                let answer = try await connection.send("Runtime.evaluate", [
                    "expression": script, "awaitPromise": true, "returnByValue": true, "userGesture": true,
                ], session: session, timeout: Self.answerTimeout)
                let value = (answer["result"] as? [String: Any])?["value"] as? String
                return value.flatMap(Self.outcome(of:)) ?? .notAllowed
            }
            return .unavailable("Chrome could not open a page of \(origin)")
        } catch {
            // Once Chrome asks, a closed window or an ended Chrome is the person's no.
            return askedPerson ? .notAllowed : .unavailable((error as? Failure)?.reason ?? "\(error)")
        }
    }

    func close() {
        guard !closed else { return }
        closed = true
        connection.close()
    }

    /// A popup window's page. Chrome offers iCloud Keychain in tabs and popups but not in the app window it starts
    /// with, and a popup has no tab strip and shows the site's address.
    private func openPage() async throws -> String {
        let first = try await attach { _ in true }
        let size = "width=\(Int(Self.size.width)),height=\(Int(Self.size.height))"
        _ = try await connection.send("Runtime.evaluate", [
            "expression": "void open('about:blank', '', `popup,\(size),left=${screenX},top=${screenY}`)",
            "userGesture": true,
        ], session: first.session, timeout: Self.startTimeout)
        let popup = try await attach { $0 != first.target }
        connection.page = popup.session
        _ = try await connection.send("Target.closeTarget", ["targetId": first.target], timeout: Self.startTimeout)
        return popup.session
    }

    private func attach(where matches: (String) -> Bool) async throws -> (target: String, session: String) {
        let clock = ContinuousClock()
        let deadline = clock.now + Self.startTimeout
        while clock.now < deadline {
            let targets = try await connection.send("Target.getTargets", timeout: Self.startTimeout)
            let pages = (targets["targetInfos"] as? [[String: Any]])?.filter { $0["type"] as? String == "page" }
            if let id = pages?.lazy.compactMap({ $0["targetId"] as? String }).first(where: matches) {
                let attached = try await connection.send(
                    "Target.attachToTarget", ["targetId": id, "flatten": true], timeout: Self.startTimeout,
                )
                guard let session = attached["sessionId"] as? String else { break }
                return (id, session)
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        throw Failure(reason: "Chrome opened no window")
    }

    /// Whether `page` loaded and stayed on `origin`: a site may redirect the address elsewhere.
    private func load(_ page: String, origin: String, session: String) async throws -> Bool {
        let started = try await connection.send(
            "Page.navigate", ["url": page], session: session, timeout: Self.pageTimeout,
        )
        guard started["errorText"] == nil else { return false }
        let clock = ContinuousClock()
        let deadline = clock.now + Self.pageTimeout
        while clock.now < deadline {
            let state = try await connection.send("Runtime.evaluate", [
                "expression": "document.readyState === 'loading' ? '' : self.origin", "returnByValue": true,
            ], session: session, timeout: Self.pageTimeout)
            if let current = (state["result"] as? [String: Any])?["value"] as? String, !current.isEmpty {
                return current == origin
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        return false
    }
}
