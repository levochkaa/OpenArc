// BrowserMobilePressFeedback.swift

import UIKit

// MARK: - BrowserMobilePressFeedback

/// A press on a control: it shrinks or lights up while the finger is down,
/// and a finger that stays down a moment gets a light tap. A quick tap gets
/// none.
@MainActor final class BrowserMobilePressFeedback {
    // MARK: Internal

    /// How long the finger stays down before the tap.
    nonisolated static let hapticDelay: TimeInterval = 0.12

    // MARK: Private

    private static let downIdentifier = UIAction.Identifier("browser.press.down")
    private static let enterIdentifier = UIAction.Identifier("browser.press.enter")
    private static let upIdentifier = UIAction.Identifier("browser.press.up")

    private let duration: TimeInterval?
    private let apply: (Bool) -> Void
    private weak var control: UIControl?
    private let haptic = UIImpactFeedbackGenerator(style: .light)
    private var pendingHaptic: DispatchWorkItem?

    private init(control: UIControl, duration: TimeInterval?, apply: @escaping (Bool) -> Void) {
        self.control = control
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
        let feedback = BrowserMobilePressFeedback(control: control, duration: duration, apply: apply)
        control.addAction(UIAction(identifier: downIdentifier) { _ in feedback.touchDown() }, for: .touchDown)
        control.addAction(
            UIAction(identifier: enterIdentifier) { _ in feedback.press(true) }, for: .touchDragEnter,
        )
        control.addAction(UIAction(identifier: upIdentifier) { _ in feedback.release() }, for: [
            .touchUpInside, .touchUpOutside, .touchCancel, .touchDragExit,
        ])
    }

    private func touchDown() {
        haptic.prepare()
        press(true)
        pendingHaptic?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, control?.isTracking == true else { return }
            haptic.impactOccurred()
        }
        pendingHaptic = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.hapticDelay, execute: work)
    }

    private func release() {
        pendingHaptic?.cancel()
        pendingHaptic = nil
        press(false)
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
