// BrowserWebKitPopupAddressTests.swift

import Foundation
import Network
import Testing
import UIKit
import WebKit

// MARK: - BrowserWebKitPopupAddressTests

/// The page that opens a popup can write into it until the popup's own page
/// arrives: the popup must not show the address it only asked for.
@Suite(.serialized)
@MainActor struct BrowserWebKitPopupAddressTests {
    // MARK: Internal

    @Test func aHangingPopupNeverShowsTheAddressItWaitsFor() async throws {
        let f = try await PopupFixture()
        defer { f.stop() }
        let popup = try await f.open("/hang")
        try #require(await popupEventually { f.server.requests.contains("/hang") })
        _ = try? await f.opener.evaluateJavaScript("""
        popup.document.body.innerHTML = '<h1>Enter your password</h1>'; popup.document.title = 'Bank'; 1
        """)
        let webView = try #require(f.engine.webView(for: popup))
        let text = try await webView.evaluateJavaScript("document.body.innerText") as? String
        try #require(text == "Enter your password", "The opener can write there")
        #expect(f.addresses[popup]?.isEmpty == false)
        #expect(f.addresses[popup]?.allSatisfy { $0 == "about:blank" } == true)
        #expect(f.states[popup]?.isOpeningPopup == true)

        // Asking again keeps the address hidden, and stopping leaves the blank page.
        let asked = f.server.requests.count
        f.engine.reload(id: popup)
        #expect(await popupEventually { f.server.requests.count > asked })
        #expect(f.states[popup]?.isOpeningPopup == true)
        f.engine.stop(id: popup)
        #expect(await popupEventually { f.states[popup]?.isOpeningPopup == false })
        #expect(f.addresses[popup]?.allSatisfy { $0 == "about:blank" } == true)
    }

    @Test func aPopupShowsItsAddressOnceItsPageArrives() async throws {
        let f = try await PopupFixture()
        defer { f.stop() }
        let popup = try await f.open("/page")
        #expect(await popupEventually { f.states[popup]?.title == "Page" })
        #expect(try f.states[popup]?.url == f.server.url("/page"))
        #expect(f.states[popup]?.isOpeningPopup == false)
        let first = f.addresses[popup]?.first
        #expect(first == "about:blank" || first == nil)
    }

    @Test func aPageThatLeavesItsErrorDoesNotKeepTheFailedAddress() async throws {
        let f = try await PopupFixture()
        defer { f.stop() }
        // Nothing listens on this port any more, so the load fails over the opener's page. A port WebKit blocks, such
        // as 1, shows an empty page without an error on iOS 26.
        let gone = try PopupHTTPServer()
        try await gone.start()
        let failed = try gone.url("/bank")
        gone.stop()
        f.engine.navigate(id: "opener", url: failed)
        try #require(await popupEventually { f.states["opener"]?.error != nil })
        #expect(f.states["opener"]?.url == failed)
        // The page is still there under the error and starts another load.
        _ = try? await f.opener.evaluateJavaScript("location.href = '/hang'; 1")
        try #require(await popupEventually { f.server.requests.contains("/hang") })
        #expect(await popupEventually { f.states["opener"]?.error == nil })
        #expect(try f.states["opener"]?.url == f.server.url("/"))
    }
}

// MARK: - PopupFixture

@MainActor private final class PopupFixture {
    let server: PopupHTTPServer
    let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
    private(set) var states = [String: BrowserMobilePageState]()
    /// Every address each page reported.
    private(set) var addresses = [String: [String]]()

    private var popups = [String]()

    var opener: WKWebView { engine.webView(for: "opener")! }

    init() async throws {
        self.server = try PopupHTTPServer()
        try await server.start()
        engine.onEvent = { [weak self] event in
            guard let self, case .state(let id, let state) = event else { return }
            states[id] = state
            addresses[id, default: []].append(state.url?.absoluteString ?? "")
        }
        engine.onPopupCreated = { [weak self] id, _ in self?.popups.append(id) }
        try engine.createTab(id: "opener", url: server.url("/"))
        engine.selectTab(id: "opener")
        try #require(await popupEventually { self.states["opener"]?.title == "Opener" })
        opener.configuration.preferences.javaScriptCanOpenWindowsAutomatically = true
    }

    func open(_ path: String) async throws -> String {
        _ = try? await opener.evaluateJavaScript("window.popup = window.open('\(path)'); 1")
        try #require(await popupEventually { !self.popups.isEmpty })
        return popups[0]
    }

    func stop() {
        engine.shutdown()
        server.stop()
    }
}

// MARK: - PopupHTTPServer

/// Serves small loopback pages and never answers `/hang`.
@MainActor private final class PopupHTTPServer {
    private(set) var requests = [String]()

    private let listener: NWListener
    private var connections = [NWConnection]()

    init() throws {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        self.listener = try NWListener(using: parameters)
    }

    func start() async throws {
        listener.newConnectionHandler = { [weak self] connection in
            connection.start(queue: .main)
            connection.receive(minimumIncompleteLength: 1, maximumLength: 8192) { [weak self] data, _, _, _ in
                let request = data.flatMap { String(data: $0, encoding: .utf8) } ?? ""
                let path = request.split(separator: " ").dropFirst().first.map(String.init) ?? ""
                Task { @MainActor [weak self] in self?.answer(connection, path: path) }
            }
        }
        listener.start(queue: .main)
        try #require(await popupEventually { self.listener.port.map { $0.rawValue != 0 } ?? false })
    }

    func url(_ path: String) throws -> URL {
        let port = try #require(listener.port)
        return try #require(URL(string: "http://127.0.0.1:\(port.rawValue)\(path)"))
    }

    func stop() {
        connections.forEach { $0.cancel() }
        listener.cancel()
    }

    private func answer(_ connection: NWConnection, path: String) {
        requests.append(path)
        connections.append(connection)
        guard path != "/hang" else { return }
        let title = path == "/" ? "Opener" : "Page"
        let body = "<html><head><title>\(title)</title></head><body>\(title)</body></html>"
        let response = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: \(body.utf8.count)\r\n"
            + "Connection: close\r\n\r\n\(body)"
        connection.send(content: Data(response.utf8), completion: .contentProcessed { _ in connection.cancel() })
    }
}

@MainActor private func popupEventually(_ condition: () -> Bool) async -> Bool {
    for _ in 0..<800 where !condition() {
        try? await Task.sleep(for: .milliseconds(10))
    }
    return condition()
}
