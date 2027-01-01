// BrowserMobileToast.swift

import UIKit

// MARK: - BrowserMobileToast

/// A short message in a blue tile above the bar, such as "Copied URL". It
/// pops in, stays a little under three seconds and drops back into the bar.
/// One with a button, such as Undo, stays longer and may take several lines.
final class BrowserMobileToast: UIView {
    // MARK: Internal

    struct Action {
        let title: String
        /// Runs once the toast goes without a tap on the button, also with the view it is in.
        var onLeave: (@MainActor () -> Void)?
        let perform: @MainActor () -> Void
    }

    // MARK: Private

    private static let inset: CGFloat = 15

    private let action: Action?
    private let gradient = CAGradientLayer()
    private let label = UILabel()
    private let button = UIButton(type: .custom)
    private var isHiding = false
    /// The button was pressed, or the time for that is over.
    private var isOver = false

    private var buttonWidth: CGFloat { ceil(button.titleLabel?.intrinsicContentSize.width ?? 0) + 18 + Self.inset }

    init(text: String, action: Action? = nil) {
        self.action = action
        super.init(frame: .zero)
        isUserInteractionEnabled = action != nil
        accessibilityIdentifier = "browser.toast"
        gradient.colors = [
            UIColor(red: 74 / 255, green: 84 / 255, blue: 1, alpha: 1).cgColor,
            UIColor(red: 46 / 255, green: 52 / 255, blue: 205 / 255, alpha: 1).cgColor,
        ]
        gradient.cornerRadius = 14
        gradient.cornerCurve = .continuous
        layer.addSublayer(gradient)
        layer.shadowColor = UIColor(red: 60 / 255, green: 70 / 255, blue: 1, alpha: 1).cgColor
        layer.shadowOpacity = 0.45
        layer.shadowRadius = 14
        layer.shadowOffset = .zero
        label.text = text
        label.font = .systemFont(ofSize: 17, weight: .medium)
        label.textColor = .white
        label.textAlignment = action == nil ? .center : .natural
        label.numberOfLines = action == nil ? 1 : 3
        addSubview(label)
        guard let action else {
            accessibilityLabel = text
            return
        }
        button.setTitle(action.title, for: .normal)
        button.setTitleColor(.white, for: .normal)
        button.setTitleColor(UIColor(white: 1, alpha: 0.5), for: .highlighted)
        button.titleLabel?.font = .systemFont(ofSize: 17, weight: .bold)
        button.accessibilityIdentifier = "browser.toast.action"
        button.addAction(UIAction { [weak self] _ in self?.performAction() }, for: .touchUpInside)
        addSubview(button)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        gradient.frame = bounds
        layer.shadowPath = UIBezierPath(roundedRect: bounds, cornerRadius: 14).cgPath
        guard action != nil else {
            label.frame = bounds
            return
        }
        let isRightToLeft = effectiveUserInterfaceLayoutDirection == .rightToLeft
        let buttonWidth = buttonWidth
        let textWidth = bounds.width - Self.inset - buttonWidth
        label.frame = CGRect(x: isRightToLeft ? buttonWidth : Self.inset, y: 0, width: textWidth, height: bounds.height)
        button.frame = CGRect(
            x: isRightToLeft ? 0 : bounds.width - buttonWidth, y: 0, width: buttonWidth, height: bounds.height,
        )
    }

    override func sizeThatFits(_ size: CGSize) -> CGSize {
        let text = label.sizeThatFits(CGSize(width: CGFloat.greatestFiniteMagnitude, height: 49))
        guard action != nil else { return CGSize(width: ceil(text.width) + 2 * Self.inset, height: 49) }
        let rest = Self.inset + buttonWidth
        let width = min(ceil(text.width) + rest, size.width)
        let height = label.sizeThatFits(CGSize(width: width - rest, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: max(49, ceil(height) + 28))
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { end() }
    }

    /// Shows `text` centred in `host`, 24.5 points above the bar's top edge
    /// `barTop`; a newer toast replaces an older one.
    @discardableResult @MainActor static func show(
        _ text: String, action: Action? = nil, in host: UIView, barTop: CGFloat,
    ) -> BrowserMobileToast {
        host.subviews.compactMap { $0 as? BrowserMobileToast }.forEach { $0.hide() }
        let toast = BrowserMobileToast(text: text, action: action)
        let safe = host.safeAreaInsets
        let room = min(host.bounds.width - safe.left - safe.right - 40, 480)
        toast.bounds = CGRect(origin: .zero, size: toast.sizeThatFits(CGSize(width: room, height: .infinity)))
        toast.center = CGPoint(x: host.bounds.midX, y: toast.middle(in: host, barTop: barTop))
        toast.autoresizingMask = [.flexibleLeftMargin, .flexibleRightMargin, .flexibleTopMargin]
        host.addSubview(toast)
        // The keyboard's animation may be running and would grow the text from nothing.
        UIView.performWithoutAnimation { toast.layoutIfNeeded() }
        UIAccessibility.post(notification: .announcement, argument: text)
        toast.alpha = 0
        toast.transform = CGAffineTransform(translationX: 0, y: 18).scaledBy(x: 0.6, y: 0.6)
        // A button takes touches while the toast is still popping in.
        UIView.browserSpring(
            springDuration: 0.3, bounce: 0.25, initialSpringVelocity: 0, delay: 0, options: [.allowUserInteraction],
        ) {
            toast.alpha = 1
            toast.transform = .identity
        }
        // VoiceOver needs time to reach the button.
        let duration = action == nil ? 2.8 : UIAccessibility.isVoiceOverRunning ? 15 : 4.5
        DispatchQueue.main.asyncAfter(deadline: .now() + duration) { [weak toast] in toast?.hide() }
        return toast
    }

    /// Moves what `host` shows up when a panel or the keyboard rises under it to
    /// `barTop`. It never comes down again.
    @MainActor static func rise(in host: UIView, barTop: CGFloat) {
        for toast in host.subviews.compactMap({ $0 as? BrowserMobileToast }) where !toast.isHiding {
            toast.center.y = min(toast.center.y, toast.middle(in: host, barTop: barTop))
        }
    }

    func performAction() {
        guard !isHiding, !isOver else { return }
        isOver = true
        hide()
        action?.perform()
    }

    func hide() {
        guard !isHiding else { return }
        isHiding = true
        isUserInteractionEnabled = false
        end()
        UIView.animate(
            withDuration: 0.12,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseIn],
        ) {
            self.alpha = 0
            self.transform = CGAffineTransform(translationX: 0, y: 16).scaledBy(x: 0.9, y: 0.9)
        } completion: { _ in
            self.removeFromSuperview()
        }
    }

    private func end() {
        guard !isOver else { return }
        isOver = true
        action?.onLeave?()
    }

    /// Where the toast stands over `barTop`. Over a panel that reaches the top
    /// of the screen it still shows whole.
    private func middle(in host: UIView, barTop: CGFloat) -> CGFloat {
        max(barTop - 24.5 - bounds.height, host.safeAreaInsets.top + 8) + bounds.height / 2
    }
}
