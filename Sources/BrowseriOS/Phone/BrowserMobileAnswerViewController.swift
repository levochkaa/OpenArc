// BrowserMobileAnswerViewController.swift

import UIKit

/// The same full-screen reading surface for page summaries and search conversations.
// swiftformat:disable:next preferFinalClasses
class BrowserMobileAnswerViewController: UIViewController {
    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    let heading = UILabel()
    let closeButton = UIButton(type: .system)
    private(set) var isVisible = false
    private(set) var isClosing = false

    private let backdrop = UIVisualEffectView()

    var motion: Bool { !UIAccessibility.isReduceMotionEnabled }
    var appearingViews: [UIView] { [] }

    init(title: String) {
        super.init(nibName: nil, bundle: nil)
        self.title = title
        modalPresentationStyle = .overFullScreen
        modalPresentationCapturesStatusBarAppearance = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        overrideUserInterfaceStyle = .dark
        view.accessibilityViewIsModal = true
        view.addSubview(backdrop)
        view.addSubview(heading)
        heading.text = title
        heading.font = .preferredFont(forTextStyle: .headline)
        heading.textAlignment = .center
        heading.accessibilityTraits.insert(.header)
        var configuration = UIButton.Configuration.filled()
        configuration.image = UIImage(systemName: "xmark")
        configuration.baseForegroundColor = .black
        configuration.baseBackgroundColor = .white.withAlphaComponent(0.84)
        configuration.cornerStyle = .capsule
        closeButton.configuration = configuration
        closeButton.accessibilityLabel = String(mobile: "Close")
        closeButton.addAction(UIAction { [weak self] _ in self?.close() }, for: .touchUpInside)
        view.addSubview(closeButton)
        heading.alpha = 0
        closeButton.alpha = 0
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard !isClosing else { return }
        backdrop.frame = view.bounds
        let safe = view.safeAreaLayoutGuide.layoutFrame
        heading.frame = CGRect(x: safe.minX, y: safe.minY, width: safe.width, height: 48)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !isVisible, !isClosing else { return }
        view.layoutIfNeeded()
        isVisible = true
        UIView.animate(withDuration: motion ? 0.43 : 0, delay: 0, options: [.curveEaseInOut]) {
            self.backdrop.effect = UIBlurEffect(style: .systemChromeMaterialDark)
            self.view.setNeedsLayout()
            self.view.layoutIfNeeded()
        } completion: { _ in
            if !self.isClosing { self.didRevealAnswer() }
        }
        UIView.animate(withDuration: motion ? 0.26 : 0, delay: motion ? 0.19 : 0) {
            for child in [self.heading, self.closeButton] + self.appearingViews {
                child.alpha = 1
            }
        }
    }

    override func accessibilityPerformEscape() -> Bool {
        close()
        return true
    }

    func didRevealAnswer() {}
    func prepareToClose() {}
    func animateClosing() {}

    private func close() {
        guard !isClosing else { return }
        isClosing = true
        prepareToClose()
        isVisible = false
        UIView.animate(withDuration: motion ? 0.32 : 0, delay: 0, options: [.beginFromCurrentState, .curveEaseInOut]) {
            self.backdrop.effect = nil
            self.heading.alpha = 0
            self.closeButton.alpha = 0
            self.animateClosing()
        } completion: { _ in self.dismiss(animated: false) }
    }
}
