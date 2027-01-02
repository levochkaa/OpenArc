// BrowserMobileHomeLogo.swift

import UIKit

// MARK: - BrowserMobileHomeLogo

/// The app's mark in the middle of the empty backdrop, to play with: a touch
/// lifts it, one finger drags it, two fingers turn and scale it, and letting
/// go springs it back to its place. Each lift and landing taps the haptics.
/// A finger moving across the backdrop beside it turns it by the angle it
/// passes around the middle; let go while moving and it flies on, slowing
/// down, to an upright turn ahead, let go at rest it rolls to the nearest one.
/// Turning, it ticks as a dial does. Its colors and light stay put on the
/// screen while it turns. The colors are those of the app icon the person
/// chose.
final class BrowserMobileHomeLogo: UIView, UIGestureRecognizerDelegate {
    // MARK: Internal

    private static let liftedScale: CGFloat = 1.2
    /// How close to the center, in points, a finger turns nothing.
    private static let hub: CGFloat = 8
    /// The radius, in points, of the wheel a finger flings: let go, the mark
    /// goes on as fast as a wheel this small rolls under the finger, however
    /// far from the center the finger is.
    private static let flungRadius: CGFloat = 48
    /// The flung wheel's speed, in radians per second, above which it always
    /// goes on in its direction, never back.
    private static let rollOnSpeed: CGFloat = 2.5
    /// How long a released wheel's speed takes to fall by e, in seconds, the
    /// same as a scroll view's.
    private static let coast: CGFloat = 0.5
    /// The turn left, in radians, at which a coasting wheel stops.
    private static let restingTurn: CGFloat = 0.004

    override var intrinsicContentSize: CGSize { BrowserMobileHomeLogoMark.size }

    /// Turns the mark from the backdrop; add it to the view behind the mark.
    let backdropPan = BrowserMobileHomeLogoPan()

    // MARK: Private

    private let mark = BrowserMobileHomeLogoMark()
    private let liftHaptic = UIImpactFeedbackGenerator(style: .medium)
    private let landHaptic = UIImpactFeedbackGenerator(style: .light)
    private let tickHaptic = UISelectionFeedbackGenerator()
    private var ticks = BrowserMobileHomeLogoTicks()
    /// Runs while the wheel rolls by itself, to tick along.
    private var rollLink: CADisplayLink?
    /// The gestures holding the mark now.
    private var holders = Set<ObjectIdentifier>()
    private var dragStart = CGPoint.zero
    private var offset = CGPoint.zero
    private var pinchScale: CGFloat = 1
    private var turn: CGFloat = 0
    /// The wheel's turn from the backdrop, in radians.
    private var spin: CGFloat = 0
    private var lastSpinPoint = CGPoint.zero

    private var activeTouches: Int { holders.count }

    private var home: CGPoint { CGPoint(x: bounds.midX, y: bounds.midY) }

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.homeLogo"
        isAccessibilityElement = false
        mark.layer.shadowColor = UIColor.black.cgColor
        mark.layer.shadowOffset = CGSize(width: 0, height: 10)
        mark.layer.shadowRadius = 18
        mark.layer.shadowOpacity = 0
        addSubview(mark)
        showIcon()
        NotificationCenter.default.addObserver(
            self, selector: #selector(showIcon), name: BrowserMobileAppIcon.didChange, object: nil,
        )
        backdropPan.addTarget(self, action: #selector(spun(_:)))
        let press = UILongPressGestureRecognizer(target: self, action: #selector(pressed(_:)))
        press.minimumPressDuration = 0
        press.allowableMovement = .greatestFiniteMagnitude
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(pinched(_:)))
        let rotation = UIRotationGestureRecognizer(target: self, action: #selector(rotated(_:)))
        for gesture in [press, pinch, rotation] as [UIGestureRecognizer] {
            gesture.delegate = self
            addGestureRecognizer(gesture)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard activeTouches == 0 else { return }
        mark.bounds = CGRect(origin: .zero, size: BrowserMobileHomeLogoMark.size)
        mark.center = CGPoint(x: bounds.midX, y: bounds.midY)
    }

    override func point(inside point: CGPoint, with _: UIEvent?) -> Bool {
        // The mark can be caught wherever it has been dragged to.
        mark.frame.insetBy(dx: -12, dy: -12).contains(point)
    }

    /// The angle, in radians, a finger passes around `center` on its way
    /// from `start` to `end`: the mark turns by as much.
    static func wheelTurn(from start: CGPoint, to end: CGPoint, around center: CGPoint) -> CGFloat {
        let from = CGVector(dx: start.x - center.x, dy: start.y - center.y)
        let to = CGVector(dx: end.x - center.x, dy: end.y - center.y)
        // Over the center the direction to it means nothing.
        guard min(hypot(from.dx, from.dy), hypot(to.dx, to.dy)) > hub else { return 0 }
        return atan2(from.dx * to.dy - from.dy * to.dx, from.dx * to.dx + from.dy * to.dy)
    }

    /// How fast, in radians per second, a finger let go at `point` moving at
    /// `velocity` flings the mark around `center`.
    static func flingSpeed(at point: CGPoint, velocity: CGPoint, around center: CGPoint) -> CGFloat {
        let offset = CGVector(dx: point.x - center.x, dy: point.y - center.y)
        let distance = hypot(offset.dx, offset.dy)
        guard distance > hub else { return 0 }
        return (offset.dx * velocity.y - offset.dy * velocity.x) / distance / flungRadius
    }

    /// The upright turn a wheel at `spin` let go at `velocity` comes to: the
    /// one nearest to where its speed carries it, and at least the next one
    /// ahead; for a wheel let go at rest, the nearest.
    static func landing(spin: CGFloat, velocity: CGFloat) -> CGFloat {
        let full = 2 * CGFloat.pi
        guard abs(velocity) > rollOnSpeed else { return (spin / full).rounded() * full }
        let carried = ((spin + velocity * coast) / full).rounded()
        let next = velocity > 0 ? (spin / full).rounded(.down) + 1 : (spin / full).rounded(.up) - 1
        return (velocity > 0 ? max(carried, next) : min(carried, next)) * full
    }

    func gestureRecognizer(_: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith _: UIGestureRecognizer) -> Bool {
        true
    }

    @objc private func showIcon() {
        mark.look = .init(icon: .current)
    }

    @objc private func pressed(_ gesture: UILongPressGestureRecognizer) {
        let location = gesture.location(in: self)
        switch gesture.state {
        case .began:
            begin(gesture)
            dragStart = CGPoint(x: location.x - offset.x, y: location.y - offset.y)
        case .changed:
            offset = CGPoint(x: location.x - dragStart.x, y: location.y - dragStart.y)
            apply()
        case .cancelled, .ended, .failed:
            end(gesture)
        default:
            break
        }
    }

    @objc private func pinched(_ gesture: UIPinchGestureRecognizer) {
        switch gesture.state {
        case .began:
            begin(gesture)
        case .changed:
            pinchScale = min(max(gesture.scale, 0.5), 2.5)
            apply()
        case .cancelled, .ended, .failed:
            end(gesture)
        default:
            break
        }
    }

    @objc private func rotated(_ gesture: UIRotationGestureRecognizer) {
        switch gesture.state {
        case .began:
            begin(gesture)
            catchTicks()
        case .changed:
            turn = gesture.rotation
            apply()
            tick(at: turn + spin)
        case .cancelled, .ended, .failed:
            end(gesture)
        default:
            break
        }
    }

    private func begin(_ gesture: UIGestureRecognizer) {
        holders.insert(ObjectIdentifier(gesture))
        guard holders.count == 1 else { return }
        liftHaptic.impactOccurred()
        landHaptic.prepare()
        UIView.browserSpring(springDuration: 0.16, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction, .beginFromCurrentState,
        ]) {
            self.apply()
        }
        let shadow = CABasicAnimation(keyPath: "shadowOpacity")
        shadow.fromValue = mark.layer.presentation()?.shadowOpacity ?? 0
        shadow.duration = 0.16
        mark.layer.shadowOpacity = 0.35
        mark.layer.add(shadow, forKey: "lift")
    }

    private func end(_ gesture: UIGestureRecognizer) {
        guard holders.remove(ObjectIdentifier(gesture)) != nil, holders.isEmpty else { return }
        offset = .zero
        pinchScale = 1
        turn = 0
        landHaptic.impactOccurred()
        liftHaptic.prepare()
        UIView.browserSpring(springDuration: 0.55, bounce: 0.3, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction, .beginFromCurrentState,
        ]) {
            self.apply()
        }
        let shadow = CABasicAnimation(keyPath: "shadowOpacity")
        shadow.fromValue = mark.layer.presentation()?.shadowOpacity ?? 0.35
        shadow.duration = 0.3
        mark.layer.shadowOpacity = 0
        mark.layer.add(shadow, forKey: "land")
    }

    private func apply() {
        mark.center = CGPoint(x: home.x + offset.x, y: home.y + offset.y)
        let scale = activeTouches > 0 ? Self.liftedScale * pinchScale : 1
        mark.transform = CGAffineTransform(rotationAngle: turn + spin).scaledBy(x: scale, y: scale)
        mark.holdLight(at: turn + spin)
    }

    // MARK: Wheel

    @objc private func spun(_ gesture: UIPanGestureRecognizer) {
        guard let host = gesture.view else { return }
        let point = gesture.location(in: host)
        let center = convert(mark.center, to: host)
        switch gesture.state {
        case .began:
            // Catch a rolling wheel where it is.
            if let presentation = mark.layer.presentation(), mark.layer.animation(forKey: "roll") != nil {
                spin = atan2(presentation.transform.m12, presentation.transform.m11) - turn
            }
            for (layer, _) in mark.turningLayers {
                layer.removeAnimation(forKey: "roll")
            }
            stopRollTicks()
            // The pan begins some points after the finger came down.
            lastSpinPoint = backdropPan.start ?? point
            catchTicks()
            follow(point, around: center)
        case .changed:
            follow(point, around: center)
        case .cancelled, .ended, .failed:
            let velocity = backdropPan.endsAtRest ? .zero : gesture.velocity(in: host)
            roll(velocity: Self.flingSpeed(at: point, velocity: velocity, around: center))
        default:
            break
        }
    }

    /// Turns the wheel with a finger that is at `point` now.
    private func follow(_ point: CGPoint, around center: CGPoint) {
        spin += Self.wheelTurn(from: lastSpinPoint, to: point, around: center)
        lastSpinPoint = point
        apply()
        tick(at: turn + spin)
    }

    /// Rolls the released wheel to its upright turn: it starts off at once, as
    /// fast as it takes to spend the whole turn left while its speed falls
    /// exponentially.
    private func roll(velocity: CGFloat) {
        let from = spin - Self.landing(spin: spin, velocity: velocity)
        spin = 0
        apply()
        guard abs(from) > Self.restingTurn else { return }
        let duration = Double(Self.coast * log(abs(from) / Self.restingTurn))
        let steps = max(Int(duration * 60), 2)
        for (layer, sign) in mark.turningLayers {
            let animation = CAKeyframeAnimation(keyPath: "transform.rotation.z")
            animation.keyTimes = (0...steps).map { NSNumber(value: Double($0) / Double(steps)) }
            animation.values = (0...steps).map { step in
                step == steps ? 0 : sign * from * exp(-CGFloat(Double(step) / Double(steps) * duration) / Self.coast)
            }
            animation.duration = duration
            animation.isAdditive = true
            animation.fillMode = .backwards
            layer.add(animation, forKey: "roll")
        }
        stopRollTicks()
        let link = CADisplayLink(target: self, selector: #selector(rolled(_:)))
        link.add(to: .main, forMode: .common)
        rollLink = link
    }

    // MARK: Ticks

    /// Starts counting from where the mark is now, without a tick.
    private func catchTicks() {
        _ = ticks.pass(turn + spin, at: CACurrentMediaTime())
        tickHaptic.prepare()
    }

    private func tick(at angle: CGFloat) {
        guard ticks.pass(angle, at: CACurrentMediaTime()) else { return }
        tickHaptic.selectionChanged()
        tickHaptic.prepare()
    }

    @objc private func rolled(_: CADisplayLink) {
        guard mark.layer.animation(forKey: "roll") != nil else { return stopRollTicks() }
        // Held while it rolls, the mark ticks by the fingers.
        guard activeTouches == 0, let shown = mark.layer.presentation()?.transform else { return }
        tick(at: atan2(shown.m12, shown.m11))
    }

    private func stopRollTicks() {
        rollLink?.invalidate()
        rollLink = nil
    }
}

// MARK: - BrowserMobileHomeLogoTicks

/// The ticks of the turning mark: five to a quarter turn, halfway between
/// the stops, so one standing upright is clear of them.
struct BrowserMobileHomeLogoTicks {
    static let step = CGFloat.pi / 10

    /// How far past the halfway line a tick comes, so a finger resting on
    /// the line does not rattle.
    private static let slack = CGFloat.pi / 180
    /// The shortest time between ticks, in seconds: a fast spin buzzes
    /// evenly instead of flooding the haptics.
    private static let gap: TimeInterval = 0.03

    /// The stop the mark is at, in radians.
    private var stop: CGFloat = 0
    private var lastTick = -TimeInterval.infinity

    /// Moves to `angle` and returns whether to tick. Whole turns in `angle`
    /// do not count.
    mutating func pass(_ angle: CGFloat, at time: TimeInterval) -> Bool {
        let past = (angle - stop).remainder(dividingBy: 2 * .pi)
        guard abs(past) > Self.step / 2 + Self.slack else { return false }
        stop += (past / Self.step).rounded() * Self.step
        guard time - lastTick >= Self.gap else { return false }
        lastTick = time
        return true
    }
}

// MARK: - BrowserMobileHomeLogoMark

/// The mark as a sticker: an arch over a shorter leg, each filled with its
/// own colors, in an outline. The colors run from the top left to the
/// bottom right of the screen, and a light catches the edges facing the top
/// left, whichever way the mark is turned.
final class BrowserMobileHomeLogoMark: UIView {
    // MARK: Internal

    static let width: CGFloat = 150
    static let size = CGSize(width: width, height: (pieceBounds.height * scale + 2 * edge).rounded())

    // MARK: Private

    private static let outline: CGFloat = 4.5
    /// A faint rim outside the outline.
    private static let ring: CGFloat = 2.5
    private static let edge = outline + ring
    /// How far the light reaches in from an edge facing it.
    private static let shine: CGFloat = 1.2

    /// The shapes as drawn in mark.py, in a 1020 x 600 box.
    private static let legData =
        "M 195,300 C 220.8,257.4 278.9,225.0 330,225 C 359.5,225.0 453.0,257.2 453,282 "
            + "C 453.0,288.1 431.4,300.8 424,313 L 273.76,557.63 Q 268,567 257.00,567.00 L 44.00,567.00 "
            + "Q 33,567 38.71,557.60 Z"
    private static let archData =
        "M 584,300 C 537.8,223.9 447.6,165.0 360,165 C 325.2,165.0 305.2,170.0 273,178 "
            + "C 313.0,89.1 408.1,26.0 508,26 C 615.1,26.0 684.6,80.1 738,168 L 975.28,557.61 "
            + "Q 981,567 970.00,567.00 L 757.00,567.00 Q 746,567 740.29,557.60 Z"

    private static let rawLeg = path(legData)
    private static let rawArch = path(archData)
    private static let pieceBounds = rawLeg.boundingBoxOfPath.union(rawArch.boundingBoxOfPath)
    private static let scale = (width - 2 * edge) / pieceBounds.width
    private static let placement = CGAffineTransform(
        translationX: edge - pieceBounds.minX * scale,
        y: edge - pieceBounds.minY * scale,
    ).scaledBy(x: scale, y: scale)

    private static let leg = rawLeg.copy(using: [placement]) ?? rawLeg
    private static let arch = rawArch.copy(using: [placement]) ?? rawArch
    private static let pieces: CGPath = {
        let path = CGMutablePath()
        path.addPath(leg)
        path.addPath(arch)
        return path
    }()

    /// The width of the lines along the shapes' edges, for an icon drawn with
    /// them, and how far they glow.
    private static let line: CGFloat = 3
    private static let glow: CGFloat = 5

    var look = BrowserMobileHomeLogoLook(icon: .original) {
        didSet { paint() }
    }

    private let outlineColors = BrowserMobileHomeLogoGradient()
    private let legColors = BrowserMobileHomeLogoGradient()
    private let archColors = BrowserMobileHomeLogoGradient()
    private let legLine = BrowserMobileHomeLogoShape(path: BrowserMobileHomeLogoMark.leg)
    private let archLine = BrowserMobileHomeLogoShape(path: BrowserMobileHomeLogoMark.arch)

    /// Views that stay put on the screen while the mark turns.
    private var held = [UIView]()
    /// Turns the light's offset back into the mark's turn.
    private let shiftedTurn = UIView()

    /// The layers that turn as the mark does, and the sign of their turn:
    /// the colors and light turn back against it.
    var turningLayers: [(CALayer, CGFloat)] {
        [(layer, 1)] + held.map { ($0.layer, -1) } + [(shiftedTurn.layer, 1)]
    }

    override init(frame: CGRect) {
        super.init(frame: CGRect(origin: frame.origin, size: Self.size))
        isUserInteractionEnabled = false
        let bounds = CGRect(origin: .zero, size: Self.size)
        let middle = CGPoint(x: bounds.midX, y: bounds.midY)
        let side = hypot(bounds.width, bounds.height)
        let ring = BrowserMobileHomeLogoShape(path: Self.pieces)
        ring.shape.fillColor = UIColor(white: 1, alpha: 0.1).cgColor
        ring.shape.strokeColor = ring.shape.fillColor
        ring.shape.lineWidth = 2 * Self.edge
        ring.shape.lineJoin = .round
        var layers: [UIView] = [ring]
        for (piece, edge, gradient) in [
            (Self.pieces, Self.outline, outlineColors), (Self.leg, 0, legColors), (Self.arch, 0, archColors),
        ] {
            let clip = UIView(frame: bounds)
            let mask = CAShapeLayer()
            mask.path = piece
            if edge > 0 {
                mask.strokeColor = UIColor.black.cgColor
                mask.lineWidth = 2 * edge
                mask.lineJoin = .round
            }
            clip.layer.mask = mask
            gradient.bounds = CGRect(x: 0, y: 0, width: side, height: side)
            gradient.center = middle
            clip.addSubview(gradient)
            held.append(gradient)
            layers.append(clip)
        }
        let grain = UIView(frame: bounds)
        grain.backgroundColor = BrowserMobileHomeLogoGrain.color
        let grainMask = CAShapeLayer()
        grainMask.path = Self.pieces
        grain.layer.mask = grainMask
        layers.append(grain)
        // The light: the shapes less themselves moved away from it, which
        // leaves the edges facing it. The move turns back against the mark,
        // so it always points away from the top left of the screen.
        let light = BrowserMobileHomeLogoShape(path: Self.pieces)
        light.shape.fillColor = UIColor(white: 1, alpha: 0.6).cgColor
        let shade = UIView(frame: bounds)
        let heldTurn = UIView()
        let shift = UIView()
        let away = CGMutablePath()
        away.addRect(bounds.insetBy(dx: -20, dy: -20))
        away.addPath(Self.pieces)
        let moved = BrowserMobileHomeLogoShape(path: away)
        moved.shape.fillRule = .evenOdd
        for view in [heldTurn, shift, shiftedTurn, moved] {
            view.bounds = bounds
            view.center = middle
        }
        shift.transform = CGAffineTransform(translationX: Self.shine, y: Self.shine)
        shiftedTurn.addSubview(moved)
        shift.addSubview(shiftedTurn)
        heldTurn.addSubview(shift)
        shade.addSubview(heldTurn)
        held.append(heldTurn)
        light.mask = shade
        layers.append(light)
        for line in [legLine, archLine] {
            line.shape.fillColor = nil
            line.shape.lineWidth = Self.line
            line.shape.lineJoin = .round
            line.shape.shadowOffset = .zero
            line.shape.shadowRadius = Self.glow
            layers.append(line)
        }
        for view in layers {
            view.frame = bounds
            addSubview(view)
        }
        paint()
        guard #available(iOS 16,*) else { layer.shadowPath = Self.pieces
            return
        }
        layer.shadowPath = Self.pieces.union(Self.pieces.copy(
            strokingWithWidth: 2 * Self.edge,
            lineCap: .round,
            lineJoin: .round,
            miterLimit: 1,
        ))
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    /// A path from SVG path data that uses only absolute M, L, Q, C and Z.
    static func path(_ data: String) -> CGPath {
        let path = CGMutablePath()
        var command: Character = "M"
        var numbers = [CGFloat]()
        for token in data.split(whereSeparator: { $0 == " " || $0 == "," }) {
            if let letter = token.first, letter.isLetter {
                command = letter
                numbers.removeAll()
                if letter == "Z" { path.closeSubpath() }
                continue
            }
            numbers.append(CGFloat(Double(token) ?? 0))
            let points = stride(from: 0, to: numbers.count - 1, by: 2).map {
                CGPoint(x: numbers[$0], y: numbers[$0 + 1])
            }
            switch (command, numbers.count) {
            case ("M", 2): path.move(to: points[0])
            case ("L", 2): path.addLine(to: points[0])
            case ("Q", 4): path.addQuadCurve(to: points[1], control: points[0])
            case ("C", 6): path.addCurve(to: points[2], control1: points[0], control2: points[1])
            default: continue
            }
            numbers.removeAll()
        }
        return path
    }

    /// Keeps the colors and light where they are on the screen with the
    /// mark turned by `angle`.
    func holdLight(at angle: CGFloat) {
        for view in held {
            view.transform = CGAffineTransform(rotationAngle: -angle)
        }
        shiftedTurn.transform = CGAffineTransform(rotationAngle: angle)
    }

    private func paint() {
        outlineColors.show(look.outline)
        legColors.show(look.leg)
        archColors.show(look.arch)
        for (line, color) in [(legLine, look.legLine), (archLine, look.archLine)] {
            line.isHidden = color == nil
            line.shape.strokeColor = color?.cgColor
            line.shape.shadowColor = color?.cgColor
            line.shape.shadowOpacity = color == nil ? 0 : 1
        }
    }
}

// MARK: - BrowserMobileHomeLogoLook

/// The home mark's colors for an app icon, from the icon's own
/// (`script/app_icon/make_icons.py`), for the dark backdrop. Each list runs
/// from the top left to the bottom right. Android has the same ones in
/// `HomeLogoLook`.
struct BrowserMobileHomeLogoLook: Equatable {
    // MARK: Private

    private static let white = colors(0xFFFFFF)
    private static let ink = colors(0x111111)
    private static let hologram = colors(0xC9F5EC, 0xE4D9FF, 0xFFD9EC, 0xD3E9FF)

    // MARK: Internal

    let outline: [UIColor]
    let leg: [UIColor]
    let arch: [UIColor]
    /// Glowing lines along the shapes' edges.
    var legLine: UIColor?
    var archLine: UIColor?

    init(icon: BrowserMobileAppIcon) {
        switch icon {
        case .original:
            self.outline = Self.colors(0x1C1A1A)
            self.leg = Self.colors(0x5E9EFF, 0x4757F0, 0x5C33C4)
            self.arch = Self.colors(0xFF9E6B, 0xF54D63, 0xCC3080)
        case .candy:
            self.outline = Self.white
            self.leg = Self.colors(0x8EA0FF, 0x5B5FEF)
            self.arch = Self.colors(0xFFB0BE, 0xF2648C)
        case .neon:
            self.outline = Self.colors(0x1B0B3D)
            self.leg = Self.colors(0x1B0B3D, 0x3A0D58)
            self.arch = leg
            self.legLine = Self.colors(0xB6A8FF)[0]
            self.archLine = Self.colors(0xFF8BE6)[0]
        case .hologram:
            self.outline = Self.colors(0x1E2230)
            self.leg = Self.hologram
            self.arch = Self.hologram
        case .sunset:
            self.outline = Self.colors(0x1D1236)
            self.leg = Self.colors(0xFFC15E, 0xFF5E7E)
            self.arch = Self.colors(0x8B6CFF, 0xE64FC8)
        case .sticker:
            self.outline = Self.white
            self.leg = Self.colors(0x3F6BF0)
            self.arch = Self.colors(0xF2633F)
        case .monochrome:
            self.outline = Self.white
            self.leg = Self.ink
            self.arch = Self.ink
        case .hologramMonochrome:
            self.outline = Self.hologram
            self.leg = Self.ink
            self.arch = Self.ink
        }
    }

    private static func colors(_ values: Int...) -> [UIColor] {
        values.map {
            UIColor(
                red: CGFloat($0 >> 16 & 0xFF) / 255, green: CGFloat($0 >> 8 & 0xFF) / 255,
                blue: CGFloat($0 & 0xFF) / 255, alpha: 1,
            )
        }
    }
}

// MARK: - BrowserMobileHomeLogoShape

/// A view that draws one path.
private final class BrowserMobileHomeLogoShape: UIView {
    override static var layerClass: AnyClass { CAShapeLayer.self }

    var shape: CAShapeLayer { layer as? CAShapeLayer ?? CAShapeLayer() }

    init(path: CGPath) {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        shape.path = path
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }
}

// MARK: - BrowserMobileHomeLogoGradient

/// Colors from the top left to the bottom right, across the middle of the
/// square the mark turns in.
private final class BrowserMobileHomeLogoGradient: UIView {
    override static var layerClass: AnyClass { CAGradientLayer.self }

    init() {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        guard let gradient = layer as? CAGradientLayer else { return }
        gradient.startPoint = CGPoint(x: 0, y: 0)
        gradient.endPoint = CGPoint(x: 1, y: 1)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    func show(_ colors: [UIColor]) {
        guard let gradient = layer as? CAGradientLayer else { return }
        let stops = colors.count > 1 ? colors : colors + colors
        gradient.colors = stops.map(\.cgColor)
        gradient.locations = stops.indices.map { NSNumber(value: 0.22 + 0.56 * Double($0) / Double(stops.count - 1)) }
    }
}

// MARK: - BrowserMobileHomeLogoGrain

/// Fine light and dark speckles, as on printed paper.
private enum BrowserMobileHomeLogoGrain {
    static let color: UIColor = {
        let side = 96
        var generator = SystemRandomNumberGenerator()
        // Premultiplied white or black at a random strength.
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        for index in 0..<side * side {
            let alpha = UInt8.random(in: 0...34, using: &generator)
            let value = Bool.random(using: &generator) ? alpha : 0
            pixels[index * 4] = value
            pixels[index * 4 + 1] = value
            pixels[index * 4 + 2] = value
            pixels[index * 4 + 3] = alpha
        }
        guard let provider = CGDataProvider(data: Data(pixels) as CFData),
              let image = CGImage(
                  width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: side * 4,
                  space: CGColorSpaceCreateDeviceRGB(),
                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                  provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent,
              )
        else { return .clear }
        return UIColor(patternImage: UIImage(cgImage: image, scale: 3, orientation: .up))
    }()
}

// MARK: - BrowserMobileHomeLogoPan

/// A pan that knows where its first finger came down, in its view: by the time it begins, the finger is some points
/// on, and the mark would lag behind it by that angle.
final class BrowserMobileHomeLogoPan: UIPanGestureRecognizer {
    /// How long, in seconds, a finger that stopped takes to be at rest.
    private static let rest: TimeInterval = 0.08

    private(set) var start: CGPoint?
    /// Whether the finger had stopped before it was lifted: the velocity still
    /// tells how it moved before that.
    private(set) var endsAtRest = false

    private var lastMove: TimeInterval = 0

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if start == nil { start = touches.first?.location(in: view) }
        super.touchesBegan(touches, with: event)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        if touches
            .contains(where: { $0.location(in: view) != $0.previousLocation(in: view) }) { lastMove = event.timestamp }
        super.touchesMoved(touches, with: event)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        endsAtRest = event.timestamp - lastMove > Self.rest
        super.touchesEnded(touches, with: event)
    }

    override func reset() {
        super.reset()
        start = nil
        endsAtRest = false
    }
}
