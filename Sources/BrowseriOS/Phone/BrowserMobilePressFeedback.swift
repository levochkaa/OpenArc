// BrowserMobilePressFeedback.swift

import UIKit

// MARK: - BrowserMobilePressFeedback

/// A press on a control: a light tap as the finger comes down, and the
/// control shrinks or lights up while it stays.
@MainActor final class BrowserMobilePressFeedback {
    private static let downIdentifier = UIAction.Identifier("browser.press.down")
    private static let enterIdentifier = UIAction.Identifier("browser.press.enter")
    private static let upIdentifier = UIAction.Identifier("browser.press.up")

    private let duration: TimeInterval?
    private let apply: (Bool) -> Void
    private let haptic = UIImpactFeedbackGenerator(style: .light)

    private init(duration: TimeInterval?, apply: @escaping (Bool) -> Void) {
        self.duration = duration
        self.apply = apply
    }

    /// Shrinks `control` to `scale` on a critically damped spring of
    /// `duration` while it is pressed; the control keeps the feedback.
    static func attach(to control: UIControl, scale: CGFloat, duration: TimeInterval) {
        attach(to: control, duration: duration) { [weak control] pressed in
            control?.transform = pressed ? CGAffineTransform(scaleX: scale, y: scale) : .identity
        }
    }

    /// Runs `apply` with whether `control` is pressed, inside a critically
    /// damped spring of `duration` going down and 0.1 s coming back, or at
    /// once without one.
    /// Attaching again replaces the last feedback.
    static func attach(to control: UIControl, duration: TimeInterval?, apply: @escaping (Bool) -> Void) {
        let feedback = BrowserMobilePressFeedback(duration: duration, apply: apply)
        control.addAction(UIAction(identifier: downIdentifier) { _ in feedback.touchDown() }, for: .touchDown)
        control.addAction(
            UIAction(identifier: enterIdentifier) { _ in feedback.press(true) }, for: .touchDragEnter,
        )
        control.addAction(UIAction(identifier: upIdentifier) { _ in feedback.press(false) }, for: [
            .touchUpInside, .touchUpOutside, .touchCancel, .touchDragExit,
        ])
    }

    private func touchDown() {
        // Every touch taps, so it is a faint one.
        haptic.impactOccurred(intensity: 0.5)
        press(true)
    }

    private func press(_ pressed: Bool) {
        guard let duration else {
            UIView.performWithoutAnimation { apply(pressed) }
            return
        }
        // Let go, it is back within a couple of frames.
        UIView.browserSpring(
            springDuration: pressed ? duration : 0.1, bounce: 0, initialSpringVelocity: 0, delay: 0,
            options: [.beginFromCurrentState, .allowUserInteraction],
        ) {
            self.apply(pressed)
        }
    }
}
