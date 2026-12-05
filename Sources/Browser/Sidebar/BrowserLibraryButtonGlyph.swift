// BrowserLibraryButtonGlyph.swift

import AppKit

// MARK: - BrowserLibraryButtonGlyph

/// The Library button's picture: a box with a star, a dot and a triangle poking out of
/// it. While the pointer is on the button the star stands up and glows, and the dot and
/// the triangle duck into the box and pop back out; when it leaves, the star settles.
final class BrowserLibraryButtonGlyph: NSView {
    // MARK: Private

    /// The hover's length, and how long the star takes to settle once the pointer leaves.
    private static let hoverDuration: CFTimeInterval = 0.6
    private static let leaveDuration: CFTimeInterval = 0.3

    /// The star's resting shape: lying flat on the box.
    private static let starRest = CATransform3DMakeScale(1, 0.55, 1)

    private static var starRaised: CATransform3D {
        CATransform3DRotate(
            CATransform3DScale(CATransform3DMakeTranslation(0, -1.2, 0), 1.2, 1.2, 1),
            -6 * .pi / 180,
            0,
            0,
            1,
        )
    }

    // MARK: Internal

    override var isFlipped: Bool { true }

    var isHovered = false {
        didSet {
            guard isHovered != oldValue else { return }
            isHovered ? playHover() : playLeave()
        }
    }

    /// The button's press pulls the picture in with it.
    var pressScale: CGFloat = 1 {
        didSet {
            guard pressScale != oldValue else { return }
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            container.setAffineTransform(CGAffineTransform(scaleX: pressScale, y: pressScale))
            CATransaction.commit()
        }
    }

    private let container = CALayer()
    private let box = CAShapeLayer()
    private let star = CAShapeLayer()
    private let dot = CAShapeLayer()
    private let triangle = CAShapeLayer()

    private var reducesMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.addSublayer(container)
        // Points from the picture's middle, counting down.
        box.path = Self.boxPath()
        box.fillRule = .evenOdd
        // The star's base sits on the box; it grows up from there.
        star.path = Self.starPath(center: CGPoint(x: 0, y: -3.8), outer: 4.2, inner: 2.1)
        star.position = CGPoint(x: -3.1, y: -2.4)
        star.lineJoin = .round
        star.lineWidth = 0.8
        star.transform = Self.starRest
        star.shadowOffset = .zero
        star.shadowRadius = 2.5
        star.shadowOpacity = 0
        dot.path = CGPath(ellipseIn: CGRect(x: -1.1, y: -1.1, width: 2.2, height: 2.2), transform: nil)
        dot.position = CGPoint(x: 1.6, y: -7.1)
        triangle.path = Self.trianglePath(side: 3.6)
        triangle.lineJoin = .round
        triangle.lineWidth = 0.8
        triangle.position = CGPoint(x: 4.75, y: -4)
        for part in [box, star, dot, triangle] {
            part.actions = ["transform": NSNull(), "shadowOpacity": NSNull(), "fillColor": NSNull()]
            container.addSublayer(part)
        }
        container.actions = ["position": NSNull(), "bounds": NSNull(), "transform": NSNull()]
        updateColors()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func hitTest(_: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        container.bounds = .zero
        // The picture's middle sits half a point below the button's.
        container.position = CGPoint(x: bounds.midX - 0.6, y: bounds.midY - 0.5)
        CATransaction.commit()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        updateColors()
    }

    /// A box open at the top, with a handle slot near its rim.
    private static func boxPath() -> CGPath {
        let rect = CGRect(x: -5.9, y: -1.25, width: 13, height: 9.75)
        let path = CGMutablePath()
        let radius: CGFloat = 2.6
        path.move(to: CGPoint(x: rect.minX + 0.8, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX - 0.8, y: rect.minY))
        path.addArc(
            tangent1End: CGPoint(x: rect.maxX, y: rect.minY),
            tangent2End: CGPoint(x: rect.maxX, y: rect.minY + 0.8),
            radius: 0.8,
        )
        path.addArc(
            tangent1End: CGPoint(x: rect.maxX, y: rect.maxY),
            tangent2End: CGPoint(x: rect.maxX - radius, y: rect.maxY),
            radius: radius,
        )
        path.addArc(
            tangent1End: CGPoint(x: rect.minX, y: rect.maxY),
            tangent2End: CGPoint(x: rect.minX, y: rect.maxY - radius),
            radius: radius,
        )
        path.addArc(
            tangent1End: CGPoint(x: rect.minX, y: rect.minY),
            tangent2End: CGPoint(x: rect.minX + 0.8, y: rect.minY),
            radius: 0.8,
        )
        path.closeSubpath()
        path.addPath(CGPath(
            roundedRect: CGRect(x: rect.midX - 2.2, y: rect.minY + 1.2, width: 4.4, height: 1.6),
            cornerWidth: 0.8,
            cornerHeight: 0.8,
            transform: nil,
        ))
        return path
    }

    private static func starPath(center: CGPoint, outer: CGFloat, inner: CGFloat) -> CGPath {
        let path = CGMutablePath()
        for index in 0..<10 {
            let radius = index.isMultiple(of: 2) ? outer : inner
            let angle = CGFloat(index) * .pi / 5 - .pi / 2
            let point = CGPoint(x: center.x + cos(angle) * radius, y: center.y + sin(angle) * radius)
            index == 0 ? path.move(to: point) : path.addLine(to: point)
        }
        path.closeSubpath()
        return path
    }

    /// Pointing right, around its middle.
    private static func trianglePath(side: CGFloat) -> CGPath {
        let height = side * sqrt(3) / 2
        let path = CGMutablePath()
        path.move(to: CGPoint(x: -height / 3, y: -side / 2))
        path.addLine(to: CGPoint(x: height * 2 / 3, y: 0))
        path.addLine(to: CGPoint(x: -height / 3, y: side / 2))
        path.closeSubpath()
        return path
    }

    func updateColors() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            let color = BrowserChromeColors.sidebarChromeForeground.cgColor
            for part in [box, star, dot, triangle] {
                part.fillColor = color
            }
            star.strokeColor = color
            triangle.strokeColor = color
            star.shadowColor = BrowserChromeColors.sidebarChromePressedForeground.cgColor
        }
    }

    private func playHover() {
        guard !reducesMotion else {
            set(star, transform: Self.starRaised)
            return
        }
        let duration = Self.hoverDuration
        keyframes(star, "transform", duration: duration, times: [0, 0.4, 0.65, 1], values: [
            star.presentation()?.transform ?? Self.starRest,
            CATransform3DRotate(
                CATransform3DScale(CATransform3DMakeTranslation(0, -1.6, 0), 1.32, 1.32, 1),
                -10 * .pi / 180,
                0,
                0,
                1,
            ),
            CATransform3DScale(CATransform3DMakeTranslation(0, -1, 0), 1.15, 1.15, 1),
            Self.starRaised,
        ])
        keyframes(star, "shadowOpacity", duration: duration, times: [0, 0.4, 1], values: [
            star.presentation()?.shadowOpacity ?? 0, 0.9, 0.45,
        ])
        // The dot and the triangle duck into the box and pop back out, one after the other.
        pop(dot, delay: 0, turn: 0)
        pop(triangle, delay: 0.05, turn: .pi / 2)
    }

    private func playLeave() {
        let duration = reducesMotion ? 0 : Self.leaveDuration
        keyframes(star, "transform", duration: duration, times: [0, 1], values: [
            star.presentation()?.transform ?? Self.starRaised,
            Self.starRest,
        ])
        keyframes(star, "shadowOpacity", duration: duration, times: [0, 1], values: [
            star.presentation()?.shadowOpacity ?? 0,
            0,
        ])
        for part in [dot, triangle] {
            keyframes(part, "transform", duration: duration, times: [0, 1], values: [
                part.presentation()?.transform ?? CATransform3DIdentity,
                CATransform3DIdentity,
            ])
        }
    }

    private func pop(_ part: CAShapeLayer, delay: CGFloat, turn: CGFloat) {
        let hidden = CATransform3DRotate(CATransform3DMakeScale(0.01, 0.01, 1), turn, 0, 0, 1)
        let overshoot = CATransform3DMakeScale(1.25, 1.25, 1)
        keyframes(
            part,
            "transform",
            duration: Self.hoverDuration,
            times: [0, 0.1 + delay, 0.25 + delay, 0.55 + delay, 0.8, 1],
            values: [
                CATransform3DIdentity,
                CATransform3DIdentity,
                hidden,
                hidden,
                overshoot,
                CATransform3DIdentity,
            ],
        )
    }

    private func set(_ layer: CALayer, transform: CATransform3D) {
        layer.removeAllAnimations()
        layer.transform = transform
    }

    /// Plays `values` over `times` and leaves the layer at the last one.
    private func keyframes(
        _ layer: CALayer,
        _ keyPath: String,
        duration: CFTimeInterval,
        times: [CGFloat],
        values: [Any],
    ) {
        layer.setValue(values.last, forKeyPath: keyPath)
        guard duration > 0 else {
            layer.removeAnimation(forKey: keyPath)
            return
        }
        let animation = CAKeyframeAnimation(keyPath: keyPath)
        animation.values = values
        animation.keyTimes = times.map { NSNumber(value: Double($0)) }
        animation.timingFunctions = Array(
            repeating: CAMediaTimingFunction(controlPoints: 0.3, 0, 0.2, 1),
            count: max(values.count - 1, 1),
        )
        animation.duration = duration
        layer.add(animation, forKey: keyPath)
    }
}
