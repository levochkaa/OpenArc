// BrowserMobilePressFeedback.swift

import UIKit

// MARK: - BrowserMobilePressFeedback

/// A press on a control: it shrinks while the finger is down, and a finger
/// that stays down a moment gets a light tap. A quick tap gets none.
@MainActor final class BrowserMobilePressFeedback {
    // MARK: Internal

    /// How long the finger stays down before the tap.
    nonisolated static let hapticDelay: TimeInterval = 0.12

    // MARK: Private

    private let scale: CGFloat
    private let duration: TimeInterval
    private weak var control: UIControl?
    private let haptic = UIImpactFeedbackGenerator(style: .light)
    private var pendingHaptic: DispatchWorkItem?

    private init(control: UIControl, scale: CGFloat, duration: TimeInterval) {
        self.control = control
        self.scale = scale
        self.duration = duration
    }

    /// Shrinks `control` to `scale` on a critically damped spring of
    /// `duration` while it is pressed; the control keeps the feedback.
    static func attach(to control: UIControl, scale: CGFloat, duration: TimeInterval) {
        let feedback = BrowserMobilePressFeedback(control: control, scale: scale, duration: duration)
        control.addAction(UIAction { _ in feedback.touchDown() }, for: .touchDown)
        control.addAction(UIAction { _ in feedback.press(true) }, for: .touchDragEnter)
        control.addAction(UIAction { _ in feedback.release() }, for: [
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
        guard let control else { return }
        UIView.animate(
            springDuration: pressed ? duration : 0.35, bounce: pressed ? 0 : 0.3, initialSpringVelocity: 0, delay: 0,
            options: [.beginFromCurrentState, .allowUserInteraction],
        ) {
            control.transform = pressed ? CGAffineTransform(scaleX: self.scale, y: self.scale) : .identity
        }
    }
}
