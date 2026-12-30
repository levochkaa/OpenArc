// BrowserMobileEdgeBlur.swift

import UIKit

// MARK: - BrowserMobileEdgeBlur

/// A blur of the page that grows from nothing to its full strength toward the screen's bottom edge, under the floating
/// buttons. A few weak blurs lie over one another, each starting lower than the last.
final class BrowserMobileEdgeBlur: UIView {
    private final class Fade: UIView {
        override static var layerClass: AnyClass { CAGradientLayer.self }

        func set(_ colors: [UIColor], _ locations: [CGFloat]) {
            guard let gradient = layer as? CAGradientLayer else { return }
            gradient.colors = colors.map(\.cgColor)
            gradient.locations = locations.map { NSNumber(value: Double($0)) }
        }
    }

    /// How far above the bar it begins.
    static let reach: CGFloat = 28

    /// Each blur's share of the system's material and where, from the top, it comes in.
    private static let steps: [(strength: CGFloat, from: CGFloat, to: CGFloat)] = [
        (0.05, 0, 0.3), (0.08, 0.15, 0.5), (0.12, 0.35, 0.7), (0.18, 0.55, 1),
    ]

    override var isHidden: Bool {
        didSet { if isHidden != oldValue { restore() } }
    }

    /// How much of it shows. It comes up from the bottom edge: a blur under a fading view goes out all at once.
    var share: CGFloat = 1 {
        didSet { if share != oldValue { place() } }
    }

    var isDark = false {
        didSet {
            guard isDark != oldValue else { return }
            let duration = UIView.inheritedAnimationDuration
            if duration > 0 {
                let fade = CABasicAnimation(keyPath: "colors")
                fade.fromValue = (wash.layer.presentation() as? CAGradientLayer)?.colors
                    ?? (wash.layer as? CAGradientLayer)?.colors
                fade.duration = duration
                wash.layer.add(fade, forKey: "colors")
            }
            paint()
            restore()
        }
    }

    private let blurs = steps.map { _ in UIVisualEffectView(effect: nil) }
    private let wash = Fade()
    private var animators = [UIViewPropertyAnimator]()

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        for (blur, step) in zip(blurs, Self.steps) {
            let fade = Fade()
            fade.set([.clear, .black], [step.from, step.to])
            blur.mask = fade
            addSubview(blur)
        }
        addSubview(wash)
        paint()
        NotificationCenter.default.addObserver(
            self, selector: #selector(restore), name: UIApplication.didBecomeActiveNotification, object: nil,
        )
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        for blur in blurs { blur.frame = bounds }
        wash.frame = bounds
        place()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        restore()
    }

    private func place() {
        for blur in blurs { blur.mask?.frame = bounds.offsetBy(dx: 0, dy: (1 - share) * bounds.height) }
        wash.alpha = share
    }

    private func paint() {
        let color = UIColor(white: isDark ? 0 : 1, alpha: 1)
        wash.set([color.withAlphaComponent(0), color.withAlphaComponent(isDark ? 0.35 : 0.45)], [0.1, 1])
    }

    /// Holds each blur at its share. The system runs a held animation to its end when the app leaves the screen, and a
    /// paused animator must not outlive its run.
    @objc private func restore() {
        // The bar turns dark inside an animation, which would take the blurs along to their end.
        guard UIView.inheritedAnimationDuration > 0 else { return holdBlurs() }
        DispatchQueue.main.async { [weak self] in self?.holdBlurs() }
    }

    private func holdBlurs() {
        animators.forEach { $0.stopAnimation(true) }
        animators = []
        for blur in blurs { blur.effect = nil }
        guard window != nil, !isHidden else { return }
        let style: UIBlurEffect.Style = isDark ? .systemUltraThinMaterialDark : .systemUltraThinMaterialLight
        animators = zip(blurs, Self.steps).map { blur, step in
            let animator = UIViewPropertyAnimator(duration: 1, curve: .linear) {
                blur.effect = UIBlurEffect(style: style)
            }
            animator.pausesOnCompletion = true
            animator.fractionComplete = step.strength
            return animator
        }
    }
}
