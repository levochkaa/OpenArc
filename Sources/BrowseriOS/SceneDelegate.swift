// SceneDelegate.swift

import UIKit

final class BrowserSceneDelegate: UIResponder, UIWindowSceneDelegate {
    // MARK: Private

    /// An address or a file that opened the app. `inPlace`: the file is still its owner's, not a copy in the inbox.
    private struct Link {
        let url: URL
        var inPlace = true
    }

    // MARK: Internal

    var window: UIWindow?

    private var connection: BrowserMobileSceneSessions.Connection?
    private var connectionTask: Task<Void, Never>?
    private weak var connectionScene: UIWindowScene?
    /// Links handed over while the scene's workspace is still connecting.
    private var pendingLinks = [Link]()
    private var privacyCover: BrowserMobilePrivacyCover?

    private static func links(_ contexts: Set<UIOpenURLContext>) -> [Link] {
        contexts.map { Link(url: $0.url, inPlace: $0.options.openInPlace) }
    }

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let windowScene = scene as? UIWindowScene else { return }
        pendingLinks = Self.links(options.urlContexts)
        if let action = options.shortcutItem.flatMap({ BrowserMobileAppLink(rawValue: $0.type) }) {
            pendingLinks.append(Link(url: action.url))
        }
        connectionTask?.cancel()
        if let connection {
            BrowserMobileSceneSessions.shared.disconnect(connection)
        }
        connection = nil
        privacyCover = nil
        window = nil
        connectionScene = windowScene
        connectionTask = Task { [weak self] in
            guard let connection = try? await BrowserMobileSceneSessions.shared.connect(
                sessionID: session.persistentIdentifier,
            ) else { return }
            guard let self, !Task.isCancelled, connectionScene === windowScene else {
                BrowserMobileSceneSessions.shared.disconnect(connection)
                return
            }
            self.connection = connection
            let window = UIWindow(windowScene: windowScene)
            // iPhone, iPhone Duo and iPad share one browser that takes its geometry from the window.
            let browser = BrowserMobilePhoneViewController(
                workspace: connection.workspace, contentView: connection.contentView,
            )
            window.rootViewController = browser
            privacyCover = BrowserMobilePrivacyCover(
                scene: windowScene,
                content: { [weak browser] in browser?.privacyContent ?? .regular },
                hidePrivateCards: { [weak browser] in browser?.hidesPrivateCards = $0 },
            )
            self.window = window
            window.makeKeyAndVisible()
            if windowScene.activationState == .foregroundActive { BrowserMobileReview().recordActiveDay() }
            BrowserMobileSceneSessions.shared.setActive(
                windowScene.activationState == .foregroundActive,
                for: connection,
            )
            connectionTask = nil
            let links = pendingLinks
            pendingLinks = []
            open(links, in: connection)
            if links.isEmpty, let root = window.rootViewController {
                DispatchQueue.main.async {
                    BrowserMobileOnboardingViewController.presentIfNeeded(over: root)
                }
            }
        }
    }

    /// As the default browser, OpenArc receives the http and https links other apps open, and the files opened with it.
    func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
        guard connectionScene === scene else { return }
        let links = Self.links(URLContexts)
        guard let connection else {
            pendingLinks += links
            return
        }
        open(links, in: connection)
    }

    /// The app icon's quick actions: Search, Voice Search and Change App Icon.
    func windowScene(
        _ windowScene: UIWindowScene, performActionFor shortcutItem: UIApplicationShortcutItem,
        completionHandler: @escaping (Bool) -> Void,
    ) {
        guard connectionScene === windowScene, let link = BrowserMobileAppLink(rawValue: shortcutItem.type) else {
            return completionHandler(false)
        }
        if let connection {
            open([Link(url: link.url)], in: connection)
        } else {
            pendingLinks.append(Link(url: link.url))
        }
        completionHandler(true)
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        guard connectionScene === scene, let connection else { return }
        privacyCover?.sceneDidBecomeActive()
        BrowserMobileReview().recordActiveDay()
        BrowserMobileUsageMarks.shared.appeared()
        BrowserMobileSceneSessions.shared.setActive(true, for: connection)
    }

    func sceneWillResignActive(_ scene: UIScene) {
        guard connectionScene === scene, let connection else { return }
        privacyCover?.sceneWillResignActive()
        BrowserMobileSceneSessions.shared.setActive(false, for: connection)
    }

    func sceneDidEnterBackground(_ scene: UIScene) {
        guard connectionScene === scene, let connection else { return }
        privacyCover?.sceneDidEnterBackground()
        BrowserMobileSceneSessions.shared.setActive(false, for: connection)
        BrowserMobileSceneSessions.shared.flush(connection)
    }

    func sceneDidDisconnect(_ scene: UIScene) {
        guard connectionScene === scene else { return }
        connectionTask?.cancel()
        connectionTask = nil
        if let connection {
            BrowserMobileSceneSessions.shared.disconnect(connection)
        }
        connection = nil
        connectionScene = nil
        pendingLinks = []
        privacyCover = nil
        window = nil
    }

    /// Web links open as pages; the widget's `openarc://` links go to the browser's controller.
    private func open(_ links: [Link], in connection: BrowserMobileSceneSessions.Connection) {
        for link in links {
            if let action = BrowserMobileAppLink(url: link.url) {
                (window?.rootViewController as? BrowserMobilePhoneViewController)?.open(action)
            } else if link.url.isFileURL {
                Task { await connection.workspace.openFileFromAnotherApp(link.url, inPlace: link.inPlace) }
            } else {
                connection.workspace.openLinkFromAnotherApp(link.url)
            }
        }
    }
}
