// BrowserMobileFloatingBar.swift

import UIKit

// MARK: - BrowserMobileBarStyle

/// How the bottom bar stands: its buttons floating over the page on glass, or docked to the screen's edge.
enum BrowserMobileBarStyle: String, CaseIterable {
    /// The docked bar's three buttons, each its own piece of glass, over a blur that grows toward the screen's edge.
    case floating
    /// The full-width bar with New Tab in the middle.
    case docked

    static let key = "BrowserMobileSettings.barStyle"

    var isFloating: Bool { self == .floating }

    var title: String {
        switch self {
        case .floating: String(mobile: "Floating")
        case .docked: String(mobile: "Docked")
        }
    }

    static func current(_ defaults: UserDefaults = .standard) -> Self {
        defaults.string(forKey: key).flatMap(Self.init(rawValue:)) ?? .floating
    }

    func save(in defaults: UserDefaults = .standard) {
        defaults.set(rawValue, forKey: Self.key)
        NotificationCenter.default.post(name: BrowserMobileTabLayout.didChange, object: defaults)
    }
}

// MARK: - BrowserMobileGlass

/// Whether the browser's bars and panels are Liquid Glass. Off, or before iOS 26, they are the plain blur. The system's
/// own menus, alerts and switches keep their look from iOS 26: it has no switch for them.
enum BrowserMobileGlass {
    static let key = "BrowserMobileSettings.liquidGlass"

    /// The system has it, so there is a choice.
    static var isSupported: Bool {
        if #available(iOS 26, *) { true } else { false }
    }

    static func isOn(_ defaults: UserDefaults = .standard) -> Bool {
        isSupported && defaults.object(forKey: key) as? Bool ?? true
    }
}

// MARK: - BrowserMobileFloatingBarLayout

/// Where the floating bar's glass and controls stand, in the bar's coordinates.
struct BrowserMobileFloatingBarLayout {
    static let side: CGFloat = 48
    static let gap: CGFloat = 8
    static let top: CGFloat = 8
    static let margin: CGFloat = 28
    static let maxWidth: CGFloat = 560
    static let middleWidth: CGFloat = 96

    let size: CGSize
    /// Room at the sides the bar keeps clear of.
    var insets: (left: CGFloat, right: CGFloat) = (0, 0)

    /// All the glass together.
    var row: CGRect {
        let left = max(Self.margin, insets.left + 8)
        let right = max(Self.margin, insets.right + 8)
        let width = min(size.width - left - right, Self.maxWidth)
        return CGRect(x: left + (size.width - left - right - width) / 2, y: Self.top, width: width, height: Self.side)
    }

    var leading: CGRect { CGRect(x: row.minX, y: row.minY, width: Self.side, height: Self.side) }
    var trailing: CGRect { CGRect(x: row.maxX - Self.side, y: row.minY, width: Self.side, height: Self.side) }

    /// New Tab's capsule, between two circles.
    var middle: CGRect {
        CGRect(x: row.midX - Self.middleWidth / 2, y: row.minY, width: Self.middleWidth, height: Self.side)
    }

    static func height(safeBottom: CGFloat) -> CGFloat { top + side + max(safeBottom - 6, 12) }

    static func mix(_ from: CGRect, _ to: CGRect, _ share: CGFloat) -> CGRect {
        CGRect(
            x: from.minX + (to.minX - from.minX) * share, y: from.minY + (to.minY - from.minY) * share,
            width: from.width + (to.width - from.width) * share,
            height: from.height + (to.height - from.height) * share,
        )
    }

    /// New Tab pulled out by `share` to both sides, over the place between the circles.
    func pulled(_ share: CGFloat) -> CGRect {
        Self.mix(middle, row.insetBy(dx: Self.side + Self.gap, dy: 0), max(share, 0))
    }
}

// MARK: - BrowserMobileFloatingGlass

/// The floating bar's glass: three pieces that melt into one another as
/// they meet.
final class BrowserMobileFloatingGlass: UIView {
    final class Piece: UIVisualEffectView {
        init() {
            super.init(effect: nil)
            layer.cornerCurve = .continuous
            layer.borderColor = UIColor(white: 0.5, alpha: 0.3).cgColor
            if #available(iOS 26, *) { cornerConfiguration = .capsule() }
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        func setLiquid(_ isLiquid: Bool) {
            transform = .identity
            clipsToBounds = !isLiquid
            layer.borderWidth = isLiquid ? 0 : 1 / 3
            if #available(iOS 26, *), isLiquid {
                // It swells and lights up under a finger with all it holds.
                let glass = UIGlassEffect(style: .regular)
                glass.isInteractive = true
                effect = glass
            } else {
                effect = UIBlurEffect(style: .systemThinMaterial)
            }
        }

        func place(_ frame: CGRect) {
            // The bounds and the center: a pressed piece keeps its transform.
            bounds = CGRect(origin: .zero, size: frame.size)
            center = CGPoint(x: frame.midX, y: frame.midY)
            if #unavailable(iOS 26) { layer.cornerRadius = frame.height / 2 }
        }
    }

    let leading = Piece()
    let trailing = Piece()
    /// New Tab's.
    let middle = Piece()

    /// Liquid Glass, or the plain blur of earlier systems.
    var isLiquid = BrowserMobileGlass.isOn() {
        didSet { if isLiquid != oldValue { applyMaterial() } }
    }

    private let container = UIVisualEffectView(effect: nil)

    override init(frame: CGRect) {
        super.init(frame: frame)
        addSubview(container)
        for piece in [leading, trailing, middle] { container.contentView.addSubview(piece) }
        applyMaterial()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        container.frame = bounds
    }

    /// The glass swells under a finger with what it holds, where the system's own does not.
    func press(_ piece: Piece, _ pressed: Bool) {
        guard !isLiquid else { return }
        UIView.browserSpring(
            springDuration: pressed ? 0.2 : 0.4, bounce: pressed ? 0 : 0.35, initialSpringVelocity: 0, delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            // The same few points on every piece, however wide it is.
            let grown = pressed ? 1 + 6 / max(piece.bounds.width, 1) : 1
            let raised = pressed ? 1 + 5 / max(piece.bounds.height, 1) : 1
            piece.transform = CGAffineTransform(scaleX: grown, y: raised)
        }
    }

    private func applyMaterial() {
        if #available(iOS 26, *), isLiquid {
            let effect = UIGlassContainerEffect()
            effect.spacing = BrowserMobileFloatingBarLayout.gap
            container.effect = effect
        } else {
            container.effect = nil
        }
        for piece in [leading, trailing, middle] { piece.setLiquid(isLiquid) }
    }
}

// MARK: - BrowserMobilePanelGlass

/// The glass of a panel out of the floating bar: the bar's own piece, grown. It fills the panel and is what is left of
/// it at the bar, so the two change places unseen.
final class BrowserMobilePanelGlass: UIVisualEffectView {
    /// Off, it is the plain blur, which the panel clips to its shape.
    let isLiquid: Bool

    init(isLiquid: Bool) {
        self.isLiquid = isLiquid
        super.init(effect: UIBlurEffect(style: .systemThinMaterial))
        if #available(iOS 26, *), isLiquid { effect = UIGlassEffect(style: .regular) }
        isUserInteractionEnabled = false
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    func round(top: CGFloat, bottom: CGFloat) {
        guard #available(iOS 26, *), isLiquid else { return }
        cornerConfiguration = .corners(
            topLeftRadius: .fixed(top), topRightRadius: .fixed(top),
            bottomLeftRadius: .fixed(bottom), bottomRightRadius: .fixed(bottom),
        )
    }
}
