// BrowserMobileNavigationController.swift

import UIKit

/// The app's navigation stack. With Liquid Glass turned off in Settings its bars look as they do before iOS 26: plain
/// tinted buttons with no glass behind them, over a bar of blur. It changes at once, under the open screen too.
/// The base class of `BrowserMobilePageMenuSheet`.
class BrowserMobileNavigationController: UINavigationController, UIGestureRecognizerDelegate {
    /// Tells as it lays out: every change of its buttons does that.
    private final class Bar: UINavigationBar {
        var onLayout: (() -> Void)?

        override func layoutSubviews() {
            onLayout?()
            super.layoutSubviews()
        }
    }

    // MARK: Private

    /// The buttons whose glass this took away, to give it back to them alone.
    private let plainItems = NSHashTable<UIBarButtonItem>.weakObjects()
    private let plainScrolls = NSHashTable<UIScrollView>.weakObjects()
    /// The pages with this stack's own back button: the system's keeps its glass whatever it is told.
    private let backItems = NSHashTable<UINavigationItem>.weakObjects()
    private var isPlain = false
    private weak var systemPopDelegate: (any UIGestureRecognizerDelegate)?

    override init(rootViewController: UIViewController) {
        super.init(navigationBarClass: Bar.self, toolbarClass: nil)
        viewControllers = [rootViewController]
    }

    override init(nibName: String?, bundle: Bundle?) {
        super.init(nibName: nibName, bundle: bundle)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        guard BrowserMobileGlass.isSupported else { return }
        NotificationCenter.default.addObserver(
            self, selector: #selector(applyGlass), name: BrowserMobileTabLayout.didChange, object: nil,
        )
        (navigationBar as? Bar)?.onLayout = { [weak self] in self?.applyGlass() }
        applyGlass()
    }

    override func viewWillLayoutSubviews() {
        applyGlass()
        super.viewWillLayoutSubviews()
    }

    override func pushViewController(_ viewController: UIViewController, animated: Bool) {
        if isPlain, let last = viewControllers.last { giveBackButton(to: viewController, after: last) }
        super.pushViewController(viewController, animated: animated)
    }

    /// The system's own delegate stops the back swipe on a page without the system's back button.
    func gestureRecognizerShouldBegin(_: UIGestureRecognizer) -> Bool {
        viewControllers.count > 1 && transitionCoordinator == nil
    }

    @objc private func applyGlass() {
        guard #available(iOS 26, *) else { return }
        let plain = !BrowserMobileGlass.isOn()
        if plain != isPlain {
            isPlain = plain
            setBars(plain: plain)
            if !plain { restoreGlass() }
        }
        guard plain else { return }
        for (index, controller) in viewControllers.enumerated() {
            if index > 0 { giveBackButton(to: controller, after: viewControllers[index - 1]) }
            let item = controller.navigationItem
            let buttons = (item.leftBarButtonItems ?? []) + (item.rightBarButtonItems ?? [])
                + (controller.toolbarItems ?? [])
            for button in buttons where !button.hidesSharedBackground {
                button.hidesSharedBackground = true
                if button.tintColor == nil { button.tintColor = .systemBlue }
                plainItems.add(button)
            }
            guard controller.isViewLoaded,
                  let scroll = controller.contentScrollView(for: .top) ?? controller.view as? UIScrollView,
                  !scroll.topEdgeEffect.isHidden else { continue }
            scroll.topEdgeEffect.isHidden = true
            plainScrolls.add(scroll)
        }
    }

    @available(iOS 26, *) private func restoreGlass() {
        for item in backItems.allObjects {
            item.leftBarButtonItem = nil
            item.hidesBackButton = false
        }
        backItems.removeAllObjects()
        for item in plainItems.allObjects {
            item.hidesSharedBackground = false
            item.tintColor = nil
        }
        plainItems.removeAllObjects()
        plainScrolls.allObjects.forEach { $0.topEdgeEffect.isHidden = false }
        plainScrolls.removeAllObjects()
    }

    private func giveBackButton(to controller: UIViewController, after previous: UIViewController) {
        let item = controller.navigationItem
        guard item.leftBarButtonItems?.isEmpty != false else { return }
        let title = previous.navigationItem.title ?? previous.title ?? ""
        var look = UIButton.Configuration.plain()
        look.image = UIImage(
            systemName: "chevron.backward",
            withConfiguration: UIImage.SymbolConfiguration(pointSize: 18, weight: .semibold),
        )?.withTintColor(.systemBlue, renderingMode: .alwaysOriginal)
        look.baseForegroundColor = .systemBlue
        look.imagePadding = 6
        look.contentInsets = NSDirectionalEdgeInsets(top: 8, leading: 0, bottom: 8, trailing: 8)
        // A long name would push the page's own title aside.
        let font = UIFont.systemFont(ofSize: 17)
        if (title as NSString).size(withAttributes: [.font: font]).width < 100 {
            look.attributedTitle = AttributedString(title, attributes: AttributeContainer([.font: font]))
        }
        let button = UIButton(configuration: look, primaryAction: UIAction { [weak self] _ in
            self?.popViewController(animated: true)
        })
        button.accessibilityLabel = title
        button.accessibilityIdentifier = "browser.navigation.back"
        item.hidesBackButton = true
        item.leftBarButtonItem = UIBarButtonItem(customView: button)
        backItems.add(item)
    }

    private func setBars(plain: Bool) {
        let bar = UINavigationBarAppearance()
        let tools = UIToolbarAppearance()
        if plain {
            bar.configureWithDefaultBackground()
            bar.backgroundEffect = UIBlurEffect(style: .systemChromeMaterial)
            tools.configureWithDefaultBackground()
            tools.backgroundEffect = bar.backgroundEffect
            systemPopDelegate = interactivePopGestureRecognizer?.delegate
            interactivePopGestureRecognizer?.delegate = self
        } else {
            bar.configureWithTransparentBackground()
            tools.configureWithTransparentBackground()
            interactivePopGestureRecognizer?.delegate = systemPopDelegate
        }
        navigationBar.standardAppearance = bar
        toolbar.standardAppearance = tools
    }
}
