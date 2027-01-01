// BrowserMobileVoiceAssistantView.swift

import UIKit

// MARK: - BrowserMobileVoiceAssistantView

/// The voice assistant over the page: the screen dims, a blue to red glow
/// rises from the bottom, the words show above a capsule of bars that move
/// with the voice. A tap anywhere ends it.
final class BrowserMobileVoiceAssistantView: UIView {
    // MARK: Internal

    /// The words' middle and the capsule's middle above the screen's bottom edge.
    static let textMiddleAboveBottom: CGFloat = 121
    static let capsuleMiddleAboveBottom: CGFloat = 62.5
    static let capsuleSize = CGSize(width: 181, height: 39)
    static let barCount = 11
    static let barSpacing: CGFloat = 13.4
    static let barWidth: CGFloat = 3
    nonisolated static let restingBarHeight: CGFloat = 3
    nonisolated static let tallestBar: CGFloat = 16

    var onDismiss: (() -> Void)?

    // MARK: Private

    private let dim = UIView()
    private let glow = BrowserMobileVoiceGlowView()
    private let label = UILabel()
    private let capsule = UIView()
    private var bars = [UIView]()
    private var phase = BrowserMobileVoiceAssistant.Phase.listening
    private var level: CGFloat = 0
    private var link: CADisplayLink?
    private var start = CACurrentMediaTime()

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.voiceAssistant"
        dim.backgroundColor = UIColor(white: 0.115, alpha: 0.75)
        addSubview(dim)
        addSubview(glow)
        label.font = .systemFont(ofSize: 23, weight: .medium)
        label.textColor = UIColor(red: 0.88, green: 0.78, blue: 0.94, alpha: 0.9)
        label.textAlignment = .center
        label.numberOfLines = 0
        label.text = String(mobile: "Hi! How can I help?")
        addSubview(label)
        capsule.backgroundColor = UIColor(white: 0, alpha: 0.17)
        capsule.layer.cornerRadius = Self.capsuleSize.height / 2
        capsule.layer.cornerCurve = .continuous
        addSubview(capsule)
        for _ in 0..<Self.barCount {
            let bar = UIView()
            bar.backgroundColor = UIColor(white: 1, alpha: 0.85)
            bar.layer.cornerRadius = Self.barWidth / 2
            capsule.addSubview(bar)
            bars.append(bar)
        }
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        dim.frame = bounds
        glow.frame = CGRect(x: 0, y: bounds.height * 0.5, width: bounds.width, height: bounds.height * 0.5)
        let width = min(bounds.width - 48, 420)
        let size = label.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude))
        // One line sits on the words' middle; more grow upward from its bottom.
        let lineHeight = label.font.lineHeight
        let bottom = bounds.height - Self.textMiddleAboveBottom + lineHeight / 2
        label.frame = CGRect(x: (bounds.width - width) / 2, y: bottom - size.height, width: width, height: size.height)
        capsule.bounds = CGRect(origin: .zero, size: Self.capsuleSize)
        capsule.center = CGPoint(x: bounds.midX, y: bounds.height - Self.capsuleMiddleAboveBottom)
        layoutBars(time: CACurrentMediaTime() - start)
    }

    /// A bar's height: dots at rest; listening, the voice raises the middle
    /// ones most; thinking, a wave runs across; speaking, they all pulse.
    nonisolated static func barHeight(
        index: Int, count: Int, phase: BrowserMobileVoiceAssistant.Phase, level: CGFloat, time: CFTimeInterval,
    ) -> CGFloat {
        let middle = CGFloat(count - 1) / 2
        let nearness = 1 - abs(CGFloat(index) - middle) / max(middle, 1)
        let wobble = (sin(CGFloat(time) * 9 + CGFloat(index) * 1.7) + 1) / 2
        let share: CGFloat =
            switch phase {
            case .listening:
                level * (0.35 + 0.65 * nearness) * (0.6 + 0.4 * wobble)
            case .thinking:
                pow((sin(CGFloat(time) * 6 - CGFloat(index) * 0.7) + 1) / 2, 3) * 0.6
            case .speaking:
                (0.3 + 0.7 * nearness) * (0.25 + 0.75 * wobble)
            }
        return restingBarHeight + (tallestBar - restingBarHeight) * min(max(share, 0), 1)
    }

    /// The words to show: the greeting, what is heard, or the answer.
    func setText(_ text: String) {
        label.text = text
        setNeedsLayout()
    }

    func setPhase(_ phase: BrowserMobileVoiceAssistant.Phase) {
        self.phase = phase
        if phase != .listening { level = 0 }
    }

    /// How loud the microphone is, 0 to 1.
    func setLevel(_ level: Float) {
        // Rises at once, falls back gently.
        self.level = max(CGFloat(level), self.level * 0.85)
    }

    /// Fades in over the page while the glow rises.
    func present() {
        dim.alpha = 0
        glow.alpha = 0
        glow.transform = CGAffineTransform(translationX: 0, y: bounds.height * 0.2)
        label.alpha = 0
        capsule.alpha = 0
        let link = CADisplayLink(target: self, selector: #selector(step))
        link.add(to: .main, forMode: .common)
        self.link = link
        UIView.browserSpring(
            springDuration: 0.3,
            bounce: 0,
            initialSpringVelocity: 0,
            delay: 0,
            options: [.allowUserInteraction],
        ) {
            self.dim.alpha = 1
            self.glow.alpha = 1
            self.glow.transform = .identity
        }
        UIView.animate(withDuration: 0.2, delay: 0.1, options: [.allowUserInteraction, .curveEaseOut]) {
            self.label.alpha = 1
            self.capsule.alpha = 1
        }
    }

    /// Fades out and removes itself.
    func dismiss() {
        link?.invalidate()
        link = nil
        UIView.animate(withDuration: 0.2, delay: 0, options: [.allowUserInteraction, .curveEaseOut]) {
            self.alpha = 0
            self.glow.transform = CGAffineTransform(translationX: 0, y: self.bounds.height * 0.2)
        } completion: { _ in
            self.removeFromSuperview()
        }
    }

    @objc private func tapped() {
        onDismiss?()
    }

    @objc private func step() {
        if phase == .listening { level *= 0.92 }
        layoutBars(time: CACurrentMediaTime() - start)
    }

    private func layoutBars(time: CFTimeInterval) {
        let middle = CGFloat(Self.barCount - 1) / 2
        let first = Self.capsuleSize.width / 2 - middle * Self.barSpacing
        for (index, bar) in bars.enumerated() {
            let height = Self.barHeight(
                index: index, count: Self.barCount, phase: phase, level: level, time: time,
            )
            bar.bounds = CGRect(x: 0, y: 0, width: Self.barWidth, height: height)
            bar.center = CGPoint(x: first + CGFloat(index) * Self.barSpacing, y: Self.capsuleSize.height / 2)
        }
    }
}

// MARK: - BrowserMobileVoiceGlowView

/// Deep blue over most of it, violet above the middle and crimson at the
/// right edge, rising from the bottom and fading out upward.
final class BrowserMobileVoiceGlowView: UIView {
    // MARK: Private

    /// Each blob's color, middle and radii, as shares of the glow's width
    /// and height; later blobs lie over earlier ones.
    private let blobs: [CAGradientLayer] = [
        (
            UIColor(red: 0.464, green: 0, blue: 0.871, alpha: 1),
            CGPoint(x: 0.466, y: 0.223),
            CGSize(width: 0.491, height: 0.566),
        ),
        (
            UIColor(red: 0, green: 0, blue: 0.526, alpha: 1),
            CGPoint(x: 0.204, y: 0.639),
            CGSize(width: 1.429, height: 0.935),
        ),
        (
            UIColor(red: 0.548, green: 0, blue: 0.18, alpha: 1),
            CGPoint(x: 1.076, y: 0.572),
            CGSize(width: 0.769, height: 0.603),
        ),
    ].map { color, center, size in
        let layer = CAGradientLayer()
        layer.type = .radial
        layer.colors = [color.cgColor, color.withAlphaComponent(0.6).cgColor, color.withAlphaComponent(0).cgColor]
        layer.locations = [0, 0.45, 1]
        layer.setValue(center, forKey: "blobCenter")
        layer.setValue(size, forKey: "blobSize")
        return layer
    }

    private let fade = CAGradientLayer()
    /// The dimmed screen's color under the blobs, so the page does not show
    /// through the glow.
    private let backing = CALayer()

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        backing.backgroundColor = UIColor(red: 0.1, green: 0.1, blue: 0.11, alpha: 1).cgColor
        layer.addSublayer(backing)
        for blob in blobs {
            layer.addSublayer(blob)
        }
        fade.colors = [UIColor.clear.cgColor, UIColor.black.cgColor, UIColor.black.cgColor]
        fade.locations = [0, 0.356, 1]
        layer.mask = fade
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        fade.frame = bounds
        backing.frame = bounds
        for blob in blobs {
            guard let center = blob.value(forKey: "blobCenter") as? CGPoint,
                  let size = blob.value(forKey: "blobSize") as? CGSize
            else { continue }
            let width = bounds.width * size.width * 2
            let height = bounds.height * size.height * 2
            blob.frame = CGRect(
                x: bounds.width * center.x - width / 2, y: bounds.height * center.y - height / 2,
                width: width, height: height,
            )
            blob.startPoint = CGPoint(x: 0.5, y: 0.5)
            blob.endPoint = CGPoint(x: 1, y: 1)
        }
        CATransaction.commit()
    }
}
