// BrowserMobileLoadingLine.swift

import UIKit

/// The page's load progress along the bar's top edge: a 2-point line whose
/// head runs toward the progress and whose colors trail behind the head,
/// blue at the head through violet to a fading lilac 400 points back, in a
/// soft haze with a brighter bloom at the head. Once the page has loaded and
/// the head is most of the way across, the line melts away from the left and
/// fades.
@MainActor final class BrowserMobileLoadingLine: UIView {
    // MARK: Internal

    /// The room above and below the line the haze needs.
    static let glowAbove: CGFloat = 14
    static let glowBelow: CGFloat = 6
    static let thickness: CGFloat = 2
    /// How far behind the head the colors run out.
    static let trailLength: CGFloat = 400
    /// The head's spring toward the progress: critically damped, per second.
    nonisolated static let headStiffness: CGFloat = 13
    /// The share of the width the head passes before a loaded page's line
    /// starts to melt away.
    static let finishShare: CGFloat = 0.93
    /// The melt's run to the right edge, and the fade at its end.
    static let finishDuration: CFTimeInterval = 0.72
    static let fadeDuration: CFTimeInterval = 0.25

    // MARK: Private

    private static let trail: [(location: CGFloat, color: UIColor)] = [
        (0, UIColor(red: 0.8, green: 0.68, blue: 0.95, alpha: 0)),
        (0.25, UIColor(red: 0.72, green: 0.55, blue: 0.93, alpha: 0.8)),
        (0.5, UIColor(red: 0.47, green: 0.37, blue: 0.86, alpha: 1)),
        (0.75, UIColor(red: 0.3, green: 0.42, blue: 0.9, alpha: 1)),
        (1, UIColor(red: 0.18, green: 0.62, blue: 0.95, alpha: 1)),
    ]

    private static let meltLength: CGFloat = 120

    private let content = CALayer()
    private let stroke = CAGradientLayer()
    private let haze = CAGradientLayer()
    private let hazeFalloff = CAGradientLayer()
    private let bloom = CAGradientLayer()
    private let melt = CAGradientLayer()
    private var pageID: String?
    private var isRunning = false
    private var isLoaded = false
    private var head: CGFloat = 0
    private var headVelocity: CGFloat = 0
    private var target: CGFloat = 0
    private var finishStart: CFTimeInterval?
    private var link: CADisplayLink?
    private var lastTime: CFTimeInterval = 0

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        clipsToBounds = true
        for gradient in [stroke, haze] {
            gradient.startPoint = CGPoint(x: 0, y: 0.5)
            gradient.endPoint = CGPoint(x: 1, y: 0.5)
            gradient.locations = Self.trail.map { NSNumber(value: Double($0.location)) }
        }
        stroke.colors = Self.trail.map(\.color.cgColor)
        haze.colors = Self.trail.map { $0.color.withAlphaComponent($0.color.cgColor.alpha * 0.32).cgColor }
        // The haze is strongest along the line and gone 14 points above it
        // and 6 below.
        hazeFalloff.colors = [UIColor.clear, .black, .clear].map(\.cgColor)
        hazeFalloff.locations = [0, NSNumber(value: Double(Self.glowAbove / (Self.glowAbove + Self.glowBelow))), 1]
        haze.mask = hazeFalloff
        bloom.type = .radial
        bloom.colors = [
            UIColor(red: 0.3, green: 0.62, blue: 1, alpha: 0.35).cgColor,
            UIColor(red: 0.3, green: 0.62, blue: 1, alpha: 0).cgColor,
        ]
        bloom.startPoint = CGPoint(x: 0.5, y: 0.5)
        bloom.endPoint = CGPoint(x: 1, y: 1)
        // The line melts away over 120 points right of where its tail is.
        melt.startPoint = CGPoint(x: 0, y: 0.5)
        melt.endPoint = CGPoint(x: 1, y: 0.5)
        melt.colors = [UIColor.clear, .black].map(\.cgColor)
        content.mask = melt
        content.addSublayer(haze)
        content.addSublayer(stroke)
        content.addSublayer(bloom)
        layer.addSublayer(content)
        alpha = 0
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    /// Where a head at `position` moving at `velocity` toward `target` is
    /// `time` later, and how fast it then moves.
    nonisolated static func headStep(
        position: CGFloat, velocity: CGFloat, target: CGFloat, time: CGFloat,
    ) -> (position: CGFloat, velocity: CGFloat) {
        let omega = headStiffness
        let offset = position - target
        let decay = exp(-omega * time)
        let lead = velocity + omega * offset
        return (target + (offset + lead * time) * decay, (velocity - omega * lead * time) * decay)
    }

    /// Shows `progress` (0...1) for the page `pageID` while it loads; a new
    /// page starts the line again from the left.
    func update(pageID: String?, isLoading: Bool, progress: Double) {
        if pageID != self.pageID {
            self.pageID = pageID
            reset()
        }
        if isLoading {
            if isLoaded { reset() }
            if !isRunning {
                isRunning = true
                alpha = 1
            }
            target = max(CGFloat(progress), 0.05)
            startLink()
        } else if isRunning, !isLoaded {
            target = 1
            isLoaded = true
            startLink()
        }
    }

    private func reset() {
        link?.invalidate()
        link = nil
        isRunning = false
        isLoaded = false
        finishStart = nil
        head = 0
        headVelocity = 0
        target = 0
        alpha = 0
        layoutLine(tail: -Self.meltLength)
    }

    private func startLink() {
        guard link == nil else { return }
        lastTime = CACurrentMediaTime()
        let link = CADisplayLink(target: self, selector: #selector(step))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc private func step() {
        let now = CACurrentMediaTime()
        let width = bounds.width
        let dt = CGFloat(min(now - lastTime, 1.0 / 30))
        lastTime = now
        (head, headVelocity) = Self.headStep(
            position: head, velocity: headVelocity, target: target * width, time: dt,
        )
        if isLoaded, finishStart == nil, head >= width * Self.finishShare { finishStart = now }
        var tail = -Self.meltLength
        if let finishStart {
            let t = min((now - finishStart) / Self.finishDuration, 1)
            // The melt sets off slowly and speeds up to the right edge.
            tail = -Self.meltLength + (width + Self.meltLength) * CGFloat(t * t)
            let fadeStart = Self.finishDuration - Self.fadeDuration
            alpha = 1 - CGFloat(max(0, now - finishStart - fadeStart) / Self.fadeDuration)
            if t >= 1 {
                reset()
                return
            }
        }
        layoutLine(tail: tail)
    }

    private func layoutLine(tail: CGFloat) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let height = Self.glowAbove + Self.glowBelow
        content.frame = bounds
        let left = head - Self.trailLength
        stroke.frame = CGRect(
            x: left, y: Self.glowAbove - Self.thickness / 2, width: Self.trailLength, height: Self.thickness,
        )
        haze.frame = CGRect(x: left, y: 0, width: Self.trailLength, height: height)
        hazeFalloff.frame = haze.bounds
        bloom.frame = CGRect(x: head - 36, y: Self.glowAbove - 12, width: 48, height: 22)
        melt.frame = bounds
        let width = max(bounds.width, 1)
        let start = min(max(tail / width, -1), 1)
        let end = min(max((tail + Self.meltLength) / width, -1), 2)
        melt.locations = [NSNumber(value: Double(start)), NSNumber(value: Double(end))]
        CATransaction.commit()
    }
}
