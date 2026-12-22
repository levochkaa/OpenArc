// BrowserGPUIPasskeys.swift

import AppKit

/// One page's passkey requests, asked through Google Chrome (docs/passkeys.md). The desktop library finds this host
/// by its Objective-C name and hands it what the page's script posts (`BrowserPasskeyBridgeScript.h`).
@MainActor @objc(OpenArcPasskeys) final class BrowserGPUIPasskeys: NSObject {
    /// A message of the page's script.
    struct Message: Decodable {
        enum Operation: String, Decodable {
            case ask
            case cancel
            case reset
        }

        let op: Operation
        let id: String?
        let kind: BrowserChromePasskeyWindow.Kind?
        let options: String?
    }

    /// Off until it is set: there is no switch for it in Settings.
    static let preference = "browser.passkeys.throughChrome"

    /// One window at a time in the whole app.
    private static var asking: BrowserGPUIPasskeys?

    /// Whether pages' passkey requests go to Chrome: the person wants it and Chrome is installed.
    @objc static var isOn: Bool {
        UserDefaults.standard.bool(forKey: preference) && chromeURL != nil
    }

    private static var chromeURL: URL? {
        #if DEBUG
            // A check's stand-in, which gives Chrome a virtual authenticator.
            if let path = UserDefaults.standard.string(forKey: "browser.debug.passkeysChrome") {
                return URL(filePath: path)
            }
        #endif
        let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.google.Chrome")
        return app.flatMap { Bundle(url: $0)?.executableURL }
    }

    private var id: String?
    private var chrome: BrowserChromePasskeyWindow?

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
        return (try? JSONEncoder().encode(answer)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
    }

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

    /// Takes a message from the page at `address`; `send` hands the answer to the frame that asked.
    @objc func receive(
        _ json: String, address: String, window: NSWindow?, send: @escaping @MainActor (String) -> Void,
    ) {
        guard let message = try? JSONDecoder().decode(Message.self, from: Data(json.utf8)) else { return }
        switch message.op {
        case .reset:
            stop()
        case .cancel:
            if message.id == id { stop() }
        case .ask:
            guard let id = message.id, let kind = message.kind, let options = message.options else { return }
            guard
                Self.isOn, Self.asking == nil, let window, let site = Self.site(of: address),
                let executable = Self.chromeURL
            else { return send(Self.answer(.unavailable("not now"), to: id)) }
            let frame = Self.frame(over: window.frame, screenHeight: NSScreen.screens.first?.frame.height ?? 0)
            guard let chrome = try? BrowserChromePasskeyWindow(chrome: executable, frame: frame) else {
                return send(Self.answer(.unavailable("Chrome did not start"), to: id))
            }
            Self.asking = self
            self.id = id
            self.chrome = chrome
            Task {
                let outcome = await chrome.ask(
                    kind: kind, options: options, origin: site.origin, path: site.path, title: site.host,
                )
                if case .unavailable(let reason) = outcome { NSLog("Passkeys: not through Chrome: %@", reason) }
                if self.id == id { finish() }
                send(Self.answer(outcome, to: id))
                // Chrome came forward; the person goes on where the page asked.
                if chrome.askedPerson, window.isVisible {
                    window.makeKeyAndOrderFront(nil)
                    NSApp.activate(ignoringOtherApps: true)
                }
            }
        }
    }

    /// The page left or closed: so does Chrome's window.
    @objc func stop() {
        chrome?.close()
        finish()
    }

    private func finish() {
        chrome = nil
        id = nil
        if Self.asking === self { Self.asking = nil }
    }
}
