// BrowserMobilePrivacyCover.swift

import UIKit

/// Hides private tabs from the app switcher and from the picture the system
/// keeps of the app: a window of its own over everything in the scene, sheets,
/// full screen video and the keyboard included.
@MainActor final class BrowserMobilePrivacyCover {
    // MARK: Internal

    /// What the scene shows, told by its browser.
    enum Content {
        /// Nothing private.
        case regular
        /// A regular page with private tabs' small pictures beside it, which
        /// the browser can take away itself.
        case privateCards
        /// Private tabs, or a search for one.
        case privateTabs
    }

    // MARK: Private

    private final class CoverViewController: UIViewController {
        override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

        override func viewDidLoad() {
            super.viewDidLoad()
            let backdrop = BrowserMobileAppBackdrop(frame: view.bounds)
            backdrop.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            view.addSubview(backdrop)
            let eyes = UIImageView(image: UIImage(
                systemName: "eyes", withConfiguration: UIImage.SymbolConfiguration(pointSize: 56, weight: .regular),
            ))
            eyes.tintColor = UIColor(white: 1, alpha: 0.5)
            eyes.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(eyes)
            NSLayoutConstraint.activate([
                eyes.centerXAnchor.constraint(equalTo: view.centerXAnchor),
                eyes.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            ])
        }
    }

    /// The scene may only be inactive for a moment, under Face ID, a system
    /// alert or a pull at Control Center: the cover waits this long.
    static let inactiveDelay: TimeInterval = 0.35

    private(set) var window: UIWindow?

    private weak var scene: UIWindowScene?
    private let delay: TimeInterval
    private let content: () -> Content
    private let hidePrivateCards: (Bool) -> Void
    private var hidesCards = false
    private var pending: Task<Void, Never>?

    var isCovering: Bool { window != nil }

    init(
        scene: UIWindowScene, delay: TimeInterval = BrowserMobilePrivacyCover.inactiveDelay,
        content: @escaping () -> Content, hidePrivateCards: @escaping (Bool) -> Void,
    ) {
        self.scene = scene
        self.delay = delay
        self.content = content
        self.hidePrivateCards = hidePrivateCards
    }

    // MARK: Internal

    /// The app switcher shows the live app while the scene is inactive.
    func sceneWillResignActive() {
        pending?.cancel()
        pending = Task { [weak self, delay] in
            try? await Task.browserSleep(for: .seconds(delay))
            guard !Task.isCancelled else { return }
            self?.cover(animated: true)
        }
    }

    /// The system takes its picture as soon as this returns.
    func sceneDidEnterBackground() {
        pending?.cancel()
        cover(animated: false)
    }

    func sceneDidBecomeActive() {
        pending?.cancel()
        pending = nil
        if hidesCards {
            hidesCards = false
            hidePrivateCards(false)
        }
        guard let window else { return }
        self.window = nil
        UIView.animate(withDuration: 0.15, delay: 0, options: [.allowUserInteraction]) {
            window.alpha = 0
        } completion: { _ in
            window.isHidden = true
        }
    }

    // MARK: Private

    private func cover(animated: Bool) {
        switch content() {
        case .regular:
            return
        case .privateCards:
            hidesCards = true
            hidePrivateCards(true)
        case .privateTabs:
            guard let scene else { return }
            if let window {
                // Still fading in as the app goes to the background.
                if !animated {
                    window.layer.removeAllAnimations()
                    window.alpha = 1
                }
                return
            }
            let window = UIWindow(windowScene: scene)
            // Above the keyboard's window.
            window.windowLevel = UIWindow.Level(rawValue: 20_000_000)
            window.rootViewController = CoverViewController()
            window.accessibilityIdentifier = "browser.privacyCover"
            // Never the key window: the field being typed in keeps the keyboard.
            window.isHidden = false
            self.window = window
            guard animated else {
                window.layoutIfNeeded()
                return
            }
            window.alpha = 0
            UIView.animate(withDuration: 0.15, delay: 0, options: [.allowUserInteraction]) { window.alpha = 1 }
        }
    }
}
