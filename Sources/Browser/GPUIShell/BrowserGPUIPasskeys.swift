// BrowserGPUIPasskeys.swift

import AppKit

/// One page's passkey requests, asked through Google Chrome (docs/passkeys.md). The desktop library finds this host
/// by its Objective-C name and hands it what the page's script posts (`BrowserPasskeyBridgeScript.h`).
///
/// - Sign in: a site OpenArc keeps a passkey for goes to the engine, whose sheet offers other passkeys too; any other
///   site goes to Chrome's window.
/// - A new passkey: Chrome's window, and once the person closes that, OpenArc offers to keep it itself.
@MainActor @objc(OpenArcPasskeys) final class BrowserGPUIPasskeys: NSObject {
    /// A message of the page's script.
    struct Message: Decodable {
        enum Operation: String, Decodable {
            case ask
            /// The engine said no to a request it was given as its own.
            case other
            case cancel
            /// The engine answered such a request.
            case settled
            case reset
        }

        let op: Operation
        let id: String?
        let kind: BrowserChromePasskeyWindow.Kind?
        let options: String?
    }

    /// What a sign-in asks for: the site's passkeys, or only the ones it lists.
    struct Wanted: Equatable {
        let relyingParty: String
        let credentialIDs: [Data]
    }

    /// Where the page's engine is asked and told things.
    struct Engine {
        /// Whether OpenArc keeps such a passkey. Asks the person nothing.
        var keeps: @MainActor (Wanted) -> Bool
        /// Whether the engine's sheets offer "Use a different passkey".
        var offersOthers: @MainActor (Bool) -> Void
    }

    /// Settings ▸ Passwords ▸ Passkeys (`key::PASSKEYS_THROUGH_CHROME` in the shell): on until it is turned off.
    static let preference = "browser.passkeys.throughChrome"

    /// One window at a time in the whole app.
    private static var asking: BrowserGPUIPasskeys?

    /// Whether pages' passkey requests go to Chrome: it is installed and the person did not turn this off.
    @objc static var isOn: Bool {
        isWanted(UserDefaults.standard.object(forKey: preference)) && isChromeInstalled
    }

    @objc static var isChromeInstalled: Bool { chromeURL != nil }

    private static var chromeURL: URL? {
        #if DEBUG
            // A check's stand-in, which gives Chrome a virtual authenticator; empty for a Mac without Chrome.
            if let path = UserDefaults.standard.string(forKey: "browser.debug.passkeysChrome") {
                return path.isEmpty ? nil : URL(filePath: path)
            }
        #endif
        let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.google.Chrome")
        return app.flatMap { Bundle(url: $0)?.executableURL }
    }

    private var id: String?
    private var chrome: BrowserChromePasskeyWindow?
    private var offer: BrowserAlert?
    private var choseOthers = false

    static func isWanted(_ stored: Any?) -> Bool { stored as? Bool ?? true }

    /// What a sign-in's options (WebAuthn's JSON form) ask for on `host`; nil for a relying party that is not the host
    /// or a domain above it, which Chrome judges.
    static func wanted(options: String, host: String) -> Wanted? {
        guard let object = try? JSONSerialization.jsonObject(with: Data(options.utf8)) as? [String: Any] else {
            return nil
        }
        let host = host.split(separator: ":").first.map(String.init) ?? host
        let relyingParty = (object["rpId"] as? String)?.lowercased() ?? host
        guard host == relyingParty || host.hasSuffix("." + relyingParty), !relyingParty.isEmpty else { return nil }
        let allowed = object["allowCredentials"] as? [[String: Any]] ?? []
        let credentialIDs = allowed.compactMap { ($0["id"] as? String).flatMap(data(base64URL:)) }
        // IDs that can't be read name no passkey of OpenArc's, and must not turn into "any passkey".
        return allowed.isEmpty || !credentialIDs.isEmpty
            ? Wanted(
                relyingParty: relyingParty,
                credentialIDs: credentialIDs,
            )
            : nil
    }

    /// The script's answer to the request `id`.
    static func answer(_ outcome: BrowserChromePasskeyWindow.Outcome, to id: String) -> String {
        var answer = ["id": id]
        switch outcome {
        case .credential(let json):
            answer["tag"] = "credential"
            answer["json"] = json
        case .error(let name, let message):
            answer["tag"] = "error"
            answer["name"] = name
            answer["message"] = message
        case .unavailable:
            answer["tag"] = "unavailable"
        }
        return encoded(answer)
    }

    /// The engine asks, because OpenArc keeps a passkey for the site.
    static func own(_ id: String) -> String { encoded(["id": id, "tag": "own"]) }

    /// The origin and path to ask for, from the address the browser reports for the page: https, or http on localhost,
    /// where WebAuthn works.
    static func site(of address: String) -> (origin: String, path: String, host: String)? {
        guard
            let components = URLComponents(string: address),
            let scheme = components.scheme?.lowercased(), let host = components.encodedHost?.lowercased(),
            !host.isEmpty,
            scheme == "https" || scheme == "http" && (host == "localhost" || host.hasSuffix(".localhost"))
        else { return nil }
        let isDefault = components.port == nil || components.port == (scheme == "https" ? 443 : 80)
        let port = isDefault ? "" : ":\(components.port ?? 0)"
        return ("\(scheme)://\(host)\(port)", components.percentEncodedPath, host + port)
    }

    /// Chrome's window over the asking one, in its coordinates (from the top left of the main screen).
    static func frame(over window: NSRect, screenHeight: CGFloat) -> CGRect {
        let size = BrowserChromePasskeyWindow.size
        return CGRect(
            x: (window.midX - size.width / 2).rounded(),
            y: (screenHeight - window.maxY + max(0, (window.height - size.height) / 3)).rounded(),
            width: size.width, height: size.height,
        )
    }

    private static func data(base64URL text: String) -> Data? {
        let base64 = text.replacing("-", with: "+").replacing("_", with: "/")
        return Data(base64Encoded: base64 + String(repeating: "=", count: (4 - base64.count % 4) % 4))
    }

    private static func encoded(_ answer: [String: String]) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return (try? encoder.encode(answer)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
    }

    /// Takes a message from the page at `address`; `send` hands the answer to the frame that asked.
    /// - `keeps`: whether the page's profile holds a passkey of the relying party, one of the IDs or any with none.
    /// - `offersOthers`: sets whether the engine's sheets offer other ones.
    @objc func receive(
        _ json: String, address: String, window: NSWindow?,
        keeps: @escaping @MainActor (String, [Data]) -> Bool,
        offersOthers: @escaping @MainActor (Bool) -> Void,
        send: @escaping @MainActor (String) -> Void,
    ) {
        guard let message = try? JSONDecoder().decode(Message.self, from: Data(json.utf8)) else { return }
        let engine = Engine(keeps: { keeps($0.relyingParty, $0.credentialIDs) }, offersOthers: offersOthers)
        receive(message, address: address, window: window, engine: engine, send: send)
    }

    /// The person chose "Use a different passkey" in the engine's sheet: the script asks for them next.
    @objc func chooseOthers() { choseOthers = true }

    /// The page left or closed: so does Chrome's window.
    @objc func stop() {
        chrome?.close()
        if let offer { offer.window.sheetParent?.endSheet(offer.window, returnCode: .cancel) }
        choseOthers = false
        finish()
    }

    func receive(
        _ message: Message, address: String, window: NSWindow?, engine: Engine,
        send: @escaping @MainActor (String) -> Void,
    ) {
        switch message.op {
        case .reset:
            engine.offersOthers(false)
            stop()
        case .settled:
            engine.offersOthers(false)
        case .cancel:
            if message.id == id { stop() }
        case .ask, .other:
            guard let id = message.id, let kind = message.kind, let options = message.options else { return }
            engine.offersOthers(false)
            let choseOthers = choseOthers
            self.choseOthers = false
            guard
                Self.isOn, Self.asking == nil, message.op == .ask || choseOthers, let site = Self.site(of: address)
            else { return send(Self.answer(.unavailable("not now"), to: id)) }
            if message.op == .ask, kind == .get, let wanted = Self.wanted(options: options, host: site.host),
               engine.keeps(wanted)
            {
                engine.offersOthers(true)
                return send(Self.own(id))
            }
            guard let window, let executable = Self.chromeURL else {
                return send(Self.answer(.unavailable("not now"), to: id))
            }
            let frame = Self.frame(over: window.frame, screenHeight: NSScreen.screens.first?.frame.height ?? 0)
            guard let chrome = try? BrowserChromePasskeyWindow(chrome: executable, frame: frame) else {
                return send(Self.answer(.unavailable("Chrome did not start"), to: id))
            }
            Self.asking = self
            self.id = id
            self.chrome = chrome
            Task {
                var outcome = await chrome.ask(
                    kind: kind, options: options, origin: site.origin, path: site.path, title: site.host,
                )
                if case .unavailable(let reason) = outcome { NSLog("Passkeys: not through Chrome: %@", reason) }
                // Chrome came forward; the person goes on where the page asked.
                if chrome.askedPerson, window.isVisible {
                    window.makeKeyAndOrderFront(nil)
                    NSApp.activate(ignoringOtherApps: true)
                }
                if self.id == id, kind == .create, chrome.askedPerson, case .error("NotAllowedError", _) = outcome,
                   window.isVisible, await keepsHere(host: site.host, window: window)
                {
                    outcome = .unavailable("kept in OpenArc")
                }
                if self.id == id { finish() }
                send(Self.answer(outcome, to: id))
            }
        }
    }

    /// Asks whether OpenArc should keep the passkey Chrome's window did not save.
    private func keepsHere(host: String, window: NSWindow) async -> Bool {
        let alert = BrowserAlert()
        alert.symbolName = "person.badge.key.fill"
        alert.messageText = BrowserStrings.passkeyKeepHereTitle(host)
        alert.informativeText = BrowserStrings.passkeyKeepHereMessage
        alert.addButton(withTitle: BrowserStrings.passkeyKeepHereAction)
        alert.addButton(withTitle: BrowserStrings.cancelAction, role: .cancel)
        alert.buttons.first?.setAccessibilityIdentifier("browser.passkeys.keep-here")
        offer = alert
        defer { offer = nil }
        return await withCheckedContinuation { answered in
            alert.beginSheetModal(for: window) { answered.resume(returning: $0 == .alertFirstButtonReturn) }
        }
    }

    private func finish() {
        chrome = nil
        id = nil
        if Self.asking === self { Self.asking = nil }
    }
}
