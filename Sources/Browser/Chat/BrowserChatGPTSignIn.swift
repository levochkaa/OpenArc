// BrowserChatGPTSignIn.swift

import CryptoKit
import Foundation
import Network

// MARK: - BrowserChatGPTCredential

/// What Sign in with ChatGPT gives the chat: a token for the OpenAI API that draws on the person's own ChatGPT plan.
/// It is stored as the chat agent stores an `openai` sign-in in its `auth.json`, and the agent renews it.
struct BrowserChatGPTCredential: Codable, Equatable {
    var type = "oauth"
    let access: String
    let refresh: String
    /// Milliseconds since 1970, a few minutes before the token really expires.
    let expires: Double
    /// The client OpenAI registered for this sign-in; renewing needs it.
    let clientId: String
    let scopes: [String]
}

// MARK: - BrowserChatGPTAuthorization

/// Sign in with ChatGPT for agents: a public client with no secret, registered anew by every sign-in, whose
/// token goes straight to `api.openai.com`. The person signs in on OpenAI's page in a tab, which sends the browser
/// back to a loopback address this app listens on.
enum BrowserChatGPTAuthorization {
    struct Request: Equatable {
        let url: URL
        let state: String
        let verifier: String
    }

    struct Callback: Equatable {
        let code: String
        let clientID: String
    }

    enum Failure: LocalizedError, Equatable {
        case denied(String)
        case invalidCallback(String)
        case invalidTokenResponse(String)
        case tokenRequest(status: Int, body: String)
        case portInUse

        // MARK: Internal

        var errorDescription: String? {
            switch self {
            case .denied(let reason): BrowserStrings.chatSignInDenied(reason)
            case .invalidCallback(let reason), .invalidTokenResponse(let reason): reason
            case .tokenRequest(let status, let body): "OpenAI answered \(status): \(body)"
            case .portInUse: BrowserStrings.chatSignInPortInUse
            }
        }
    }

    static let authorizeURL = URL(string: "https://auth.openai.com/api/accounts/authorize")!
    static let tokenURL = URL(string: "https://auth.openai.com/api/accounts/oauth/token")!
    static let resource = "https://api.openai.com/v1"
    static let callbackPort: UInt16 = 1455
    static let callbackPath = "/auth/callback"
    static let redirectURI = "http://127.0.0.1:1455/auth/callback"
    static let directTokenScope = "chatgpt.tokens.use.direct"
    static let scope = "openid profile email offline_access resource.invoke \(directTokenScope)"
    /// Every sign-in registers a client under this ID; the callback names the ID OpenAI issued.
    static let dynamicClientID = "dynamic_agent_client"
    /// The name OpenAI's page shows for what the person connects.
    static let agentName = "OpenArc"
    /// A token is renewed this long before it expires, so no request starts with one about to.
    static let expiryMargin: TimeInterval = 180

    /// The page to send the person to. `deviceID` names this installation to OpenAI.
    static func request(deviceID: UUID, registeredClient: String? = nil) -> Request {
        let verifier = randomValue()
        let state = randomValue()
        var components = URLComponents(url: authorizeURL, resolvingAgainstBaseURL: false)!
        components.queryItems = [
            URLQueryItem(name: "client_id", value: registeredClient ?? dynamicClientID),
            URLQueryItem(name: "ext_agent_host_id", value: "urn:uuid:\(deviceID.uuidString.lowercased())"),
            URLQueryItem(name: "response_type", value: "code"),
            URLQueryItem(name: "redirect_uri", value: redirectURI),
            URLQueryItem(name: "resource", value: resource),
            URLQueryItem(name: "scope", value: scope),
            URLQueryItem(name: "state", value: state),
            URLQueryItem(name: "code_challenge", value: challenge(for: verifier)),
            URLQueryItem(name: "code_challenge_method", value: "S256"),
            URLQueryItem(name: "nonce", value: randomValue()),
        ]
        if registeredClient == nil {
            components.queryItems?.append(URLQueryItem(name: "agent_name_hint", value: agentName))
        }
        // `+` in a query value reads as a space on the other end.
        components.percentEncodedQuery = components.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        return Request(url: components.url!, state: state, verifier: verifier)
    }

    static func challenge(for verifier: String) -> String {
        base64URL(Data(SHA256.hash(data: Data(verifier.utf8))))
    }

    /// The code and issued client in the address OpenAI sent the browser back to.
    static func callback(from url: URL, state: String, registeredClient: String? = nil) throws(Failure) -> Callback {
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let value = { (name: String) in items.first { $0.name == name }?.value }
        if let error = value("error") {
            throw .denied(value("error_description") ?? error)
        }
        guard let code = value("code"), !code.isEmpty else { throw .invalidCallback("No authorization code") }
        guard value("state") == state else { throw .invalidCallback("The sign-in does not match this request") }
        guard let clientID = value("client_id")?.trimmingCharacters(in: .whitespaces) ?? registeredClient,
              !clientID.isEmpty, registeredClient == nil || registeredClient == clientID
        else {
            throw .invalidCallback("OpenAI did not name the client it registered")
        }
        return Callback(code: code, clientID: clientID)
    }

    /// The form that trades the code for tokens.
    static func tokenRequestBody(callback: Callback, verifier: String) -> Data {
        form([
            ("grant_type", "authorization_code"),
            ("client_id", callback.clientID),
            ("code", callback.code),
            ("code_verifier", verifier),
            ("redirect_uri", redirectURI),
            ("resource", resource),
        ])
    }

    static func credential(
        fromTokenResponse data: Data,
        clientID: String,
        now: Date = Date(),
    ) throws(Failure) -> BrowserChatGPTCredential {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw .invalidTokenResponse("OpenAI's answer is not a JSON object")
        }
        let string = { (key: String) in (object[key] as? String).flatMap { $0.isEmpty ? nil : $0 } }
        guard let access = string("access_token"), let refresh = string("refresh_token"),
              let scope = string("scope")
        else { throw .invalidTokenResponse("OpenAI's answer has no tokens") }
        guard let expiresIn = object["expires_in"] as? Double, expiresIn > 0 else {
            throw .invalidTokenResponse("OpenAI's answer has no expiry")
        }
        let scopes = scope.split(whereSeparator: \.isWhitespace).map(String.init)
        guard scopes.contains(directTokenScope) else {
            throw .invalidTokenResponse("OpenAI did not grant \(directTokenScope)")
        }
        let expires = now.addingTimeInterval(expiresIn - expiryMargin).timeIntervalSince1970 * 1000
        return BrowserChatGPTCredential(
            access: access,
            refresh: refresh,
            expires: expires.rounded(),
            clientId: clientID,
            scopes: scopes,
        )
    }

    /// The account's email address, read from the ID token's claims, to show who is signed in.
    static func email(fromTokenResponse data: Data) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let token = object["id_token"] as? String
        else { return nil }
        let parts = token.split(separator: ".")
        guard parts.count == 3 else { return nil }
        var payload = String(parts[1]).replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        payload += String(repeating: "=", count: (4 - payload.count % 4) % 4)
        guard let json = Data(base64Encoded: payload),
              let claims = try? JSONSerialization.jsonObject(with: json) as? [String: Any]
        else { return nil }
        return claims["email"] as? String
    }

    static func refreshBody(_ credential: BrowserChatGPTCredential) -> Data {
        form([
            ("grant_type", "refresh_token"),
            ("client_id", credential.clientId),
            ("refresh_token", credential.refresh),
            ("resource", resource),
        ])
    }

    private static func randomValue() -> String {
        var bytes = [UInt8](repeating: 0, count: 32)
        _ = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        return base64URL(Data(bytes))
    }

    private static func base64URL(_ data: Data) -> String {
        data.base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    private static func form(_ fields: [(String, String)]) -> Data {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        let body = fields.map { name, value in
            "\(name)=\(value.addingPercentEncoding(withAllowedCharacters: allowed) ?? value)"
        }
        return Data(body.joined(separator: "&").utf8)
    }
}

// MARK: - BrowserChatGPTCallbackServer

/// Listens on 127.0.0.1:1455 for the one request OpenAI's page sends the browser back with, answers it with a short
/// page, and hands its address over.
final class BrowserChatGPTCallbackServer: @unchecked Sendable {
    // MARK: Private

    private let queue = DispatchQueue(label: "com.levochkaa.OpenArc.chatgpt-callback")
    private var listener: NWListener?
    private var continuation: CheckedContinuation<URL, Error>?
    /// Set once the wait ended, so a late start finds it over. Touched on `queue` only.
    private var cancelled = false

    // MARK: Internal

    init() {}

    private static func page(_ message: String) -> Data {
        let html = """
        <!doctype html><meta charset="utf-8"><title>OpenArc</title>
        <body style="font: 15px -apple-system, sans-serif; display: grid; place-items: center; height: 90vh; \
        color: #333">\(message)</body>
        """
        let header = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: \(html.utf8.count)"
            + "\r\nConnection: close\r\n\r\n"
        return Data((header + html).utf8)
    }

    /// Waits for the callback. Fails with `portInUse` when another sign-in, such as the Codex app's, holds the port.
    func callbackURL() async throws -> URL {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(
            host: "127.0.0.1",
            port: NWEndpoint.Port(rawValue: BrowserChatGPTAuthorization.callbackPort)!,
        )
        parameters.allowLocalEndpointReuse = true
        let listener: NWListener
        do {
            listener = try NWListener(using: parameters)
        } catch {
            throw BrowserChatGPTAuthorization.Failure.portInUse
        }
        self.listener = listener
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let alreadyCancelled = queue.sync {
                    if cancelled { return true }
                    self.continuation = continuation
                    return false
                }
                if alreadyCancelled {
                    continuation.resume(throwing: CancellationError())
                    return
                }
                listener.stateUpdateHandler = { [weak self] state in
                    if case .failed(let error) = state {
                        let failure: Error =
                            if case .posix(.EADDRINUSE) = error {
                                BrowserChatGPTAuthorization.Failure.portInUse
                            } else {
                                error
                            }
                        self?.finish(.failure(failure))
                    }
                }
                listener.newConnectionHandler = { [weak self] connection in self?.serve(connection) }
                listener.start(queue: queue)
            }
        } onCancel: {
            self.finish(.failure(CancellationError()))
        }
    }

    func stop() {
        finish(.failure(CancellationError()))
    }

    private func serve(_ connection: NWConnection) {
        connection.start(queue: queue)
        connection.receive(minimumIncompleteLength: 1, maximumLength: 16384) { [weak self] data, _, _, _ in
            let request = data.map { String(decoding: $0, as: UTF8.self) } ?? ""
            // "GET /auth/callback?code=… HTTP/1.1"
            let target = request.split(separator: "\r\n").first?.split(separator: " ").dropFirst().first
            guard let target, target.hasPrefix(BrowserChatGPTAuthorization.callbackPath),
                  let url = URL(string: "http://127.0.0.1:\(BrowserChatGPTAuthorization.callbackPort)\(target)")
            else {
                connection.send(content: Self.page("Not found"), completion: .contentProcessed { _ in
                    connection.cancel()
                })
                return
            }
            connection.send(
                content: Self.page(BrowserStrings.chatSignInCallbackPage),
                completion: .contentProcessed { _ in
                    connection.cancel()
                },
            )
            self?.finish(.success(url))
        }
    }

    private func finish(_ result: Result<URL, Error>) {
        queue.async { [self] in
            cancelled = true
            listener?.cancel()
            listener = nil
            continuation?.resume(with: result)
            continuation = nil
        }
    }
}
