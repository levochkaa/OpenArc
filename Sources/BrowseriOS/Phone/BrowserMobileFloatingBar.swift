// BrowserMobileFloatingBar.swift

import UIKit

// MARK: - BrowserMobileBarStyle

/// How the bottom bar stands: floating over the page as glass, its three buttons
/// alone or with the site's address between them, or docked to the screen's edge.
enum BrowserMobileBarStyle: String, CaseIterable {
    /// The docked bar's three buttons, each its own piece of glass, over a blur that grows toward the screen's edge.
    case floating
    /// Tabs, the address with the page menu inside, and New Tab, each its own piece of glass.
    case address
    /// The full-width bar with New Tab in the middle.
    case docked

    static let key = "BrowserMobileSettings.barStyle"

    var isFloating: Bool { self != .docked }

    var title: String {
        switch self {
        case .floating: String(mobile: "Floating")
        case .address: String(mobile: "Floating with Address")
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
    static let miniHeight: CGFloat = 32

    let size: CGSize
    /// Room at the sides the bar keeps clear of.
    var insets: (left: CGFloat, right: CGFloat) = (0, 0)
    var safeBottom: CGFloat
    /// New Tab in the middle, between two circles: over the switcher, and always without an address.
    var centersPlus = false

    /// All the glass together.
    var row: CGRect {
        let left = max(Self.margin, insets.left + 8)
        let right = max(Self.margin, insets.right + 8)
        let width = min(size.width - left - right, Self.maxWidth)
        return CGRect(x: left + (size.width - left - right - width) / 2, y: Self.top, width: width, height: Self.side)
    }

    var leading: CGRect { CGRect(x: row.minX, y: row.minY, width: Self.side, height: Self.side) }
    var trailing: CGRect { CGRect(x: row.maxX - Self.side, y: row.minY, width: Self.side, height: Self.side) }

    /// The capsule that shows the address, or New Tab in the middle.
    var address: CGRect {
        centersPlus
            ? CGRect(x: row.midX - 48, y: row.minY, width: 96, height: Self.side)
            : row.insetBy(dx: Self.side + Self.gap, dy: 0)
    }

    static func height(safeBottom: CGFloat) -> CGFloat { top + side + max(safeBottom - 6, 12) }

    /// The small pill with the site's name that scrolling leaves, over the home indicator.
    static func miniBottom(safeBottom: CGFloat) -> CGFloat { max(safeBottom - 20, 8) }

    static func collapsedHeight(safeBottom: CGFloat) -> CGFloat { miniBottom(safeBottom: safeBottom) + miniHeight + 6 }

    static func mix(_ from: CGRect, _ to: CGRect, _ share: CGFloat) -> CGRect {
        CGRect(
            x: from.minX + (to.minX - from.minX) * share, y: from.minY + (to.minY - from.minY) * share,
            width: from.width + (to.width - from.width) * share,
            height: from.height + (to.height - from.height) * share,
        )
    }

    /// The pieces with New Tab pulled out by `share` over the place between the circles: out of its own circle over
    /// the address, which gives way, or out of the middle to both sides.
    func pulled(_ share: CGFloat) -> (address: CGRect, trailing: CGRect) {
        guard share > 0 else { return (address, trailing) }
        let between = row.insetBy(dx: Self.side + Self.gap, dy: 0)
        guard !centersPlus else { return (Self.mix(address, between, share), trailing) }
        var wide = between
        wide.size.width = trailing.maxX - between.minX
        let plus = Self.mix(trailing, wide, share)
        var rest = address
        rest.size.width = max(plus.minX - Self.gap - rest.minX, Self.side / 2)
        return (rest, plus)
    }

    func mini(titleWidth: CGFloat) -> CGRect {
        let width = min(titleWidth + 28, row.width)
        return CGRect(
            x: row.midX - width / 2, y: size.height - Self.miniBottom(safeBottom: safeBottom) - Self.miniHeight,
            width: width, height: Self.miniHeight,
        )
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
    let address = Piece()

    /// Liquid Glass, or the plain blur of earlier systems.
    var isLiquid = BrowserMobileGlass.isOn() {
        didSet { if isLiquid != oldValue { applyMaterial() } }
    }

    private let container = UIVisualEffectView(effect: nil)

    override init(frame: CGRect) {
        super.init(frame: frame)
        addSubview(container)
        for piece in [leading, trailing, address] { container.contentView.addSubview(piece) }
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
        for piece in [leading, trailing, address] { piece.setLiquid(isLiquid) }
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

// MARK: - BrowserMobileAddressButton

/// The site's name in the floating bar, with a slashed lock in front of it
/// over plain http.
final class BrowserMobileAddressButton: UIControl {
    static let font = UIFont.systemFont(ofSize: 17, weight: .medium)

    private static let shrunkScale: CGFloat = 0.77

    var title = "" {
        didSet {
            guard title != oldValue else { return }
            label.text = title
            if slide != 0 {
                // A swipe landed: the name that came in is the page's now, and the last one is on its way out.
                neighborLabel.text = oldValue
                slide -= slide > 0 ? 1 : -1
            }
            accessibilityValue = title
            setNeedsLayout()
        }
    }

    var isInsecure = false {
        didSet {
            guard isInsecure != oldValue else { return }
            lock.isHidden = !isInsecure
            setNeedsLayout()
        }
    }

    /// 0 in the open bar, 1 in the small pill.
    var shrink: CGFloat = 0 {
        didSet { if shrink != oldValue { setNeedsLayout() } }
    }

    /// How far a swipe between tabs has taken the name, in widths of the capsule; the neighbor's follows it in.
    private(set) var slide: CGFloat = 0

    /// Room at both ends for the buttons beside the title.
    var sideRoom: CGFloat = 40 {
        didSet { if sideRoom != oldValue { setNeedsLayout() } }
    }

    var menuProvider: (() -> UIMenu?)?
    /// What lifts off the page as the menu opens: the whole capsule.
    var menuPreview: (() -> UIView?)?

    /// The width in the open bar.
    var openWidth: CGFloat = 0 {
        didSet { if openWidth != oldValue { setNeedsLayout() } }
    }

    private let content = UIView()
    private let label = UILabel()
    private let neighborLabel = UILabel()
    private let lock = UIImageView(image: UIImage(
        systemName: "lock.slash.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: 12, weight: .semibold),
    ))

    /// The title's width in the small pill.
    var shrunkWidth: CGFloat {
        (min(label.intrinsicContentSize.width, 240) + (isInsecure ? 18 : 0)) * Self.shrunkScale
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isAccessibilityElement = true
        accessibilityTraits = .button
        accessibilityIdentifier = "browser.address"
        accessibilityLabel = String(mobile: "Address")
        // An interaction of its own: a control's would open a plain menu, with nothing lifted and the page as it is.
        addInteraction(UIContextMenuInteraction(delegate: self))
        content.isUserInteractionEnabled = false
        clipsToBounds = true
        layer.cornerCurve = .continuous
        for label in [label, neighborLabel] {
            label.font = Self.font
            label.textColor = .label
            // The end of a long name is what tells the site.
            label.lineBreakMode = .byTruncatingHead
            label.adjustsFontSizeToFitWidth = true
            label.minimumScaleFactor = 0.8
        }
        neighborLabel.textAlignment = .center
        neighborLabel.alpha = 0
        addSubview(neighborLabel)
        lock.tintColor = .secondaryLabel
        lock.contentMode = .center
        lock.isHidden = true
        addSubview(content)
        content.addSubview(label)
        content.addSubview(lock)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let scale = 1 - (1 - Self.shrunkScale) * shrink
        let lockWidth: CGFloat = isInsecure ? 18 : 0
        // The room is the open bar's: a title cut there grows no longer while the pill shrinks.
        let room = max(openWidth - sideRoom * 2 - lockWidth, 20)
        let width = min(label.intrinsicContentSize.width.rounded(.up), room)
        content.transform = .identity
        content.bounds = CGRect(x: 0, y: 0, width: width + lockWidth, height: 24)
        content.center = CGPoint(x: bounds.midX, y: bounds.midY)
        lock.frame = CGRect(x: 0, y: 0, width: 14, height: 24)
        label.frame = CGRect(x: lockWidth, y: 0, width: width, height: 24)
        content.transform = CGAffineTransform(scaleX: scale, y: scale)
        layer.cornerRadius = bounds.height / 2
        let way = bounds.width * 0.8
        content.center.x = bounds.midX + slide * way
        content.alpha = max(1 - abs(slide) * 1.8, 0)
        neighborLabel.bounds = CGRect(x: 0, y: 0, width: max(openWidth - sideRoom * 2, 20), height: 24)
        neighborLabel.transform = content.transform
        neighborLabel.center = CGPoint(x: bounds.midX + (slide - (slide < 0 ? -1 : 1)) * way, y: bounds.midY)
        neighborLabel.alpha = max(abs(slide) * 1.8 - 0.8, 0)
    }

    override func contextMenuInteraction(
        _: UIContextMenuInteraction, configurationForMenuAtLocation _: CGPoint,
    ) -> UIContextMenuConfiguration? {
        guard let menu = menuProvider?() else { return nil }
        return UIContextMenuConfiguration(actionProvider: { _ in menu })
    }

    override func contextMenuInteraction(
        _: UIContextMenuInteraction, configuration _: UIContextMenuConfiguration,
        highlightPreviewForItemWithIdentifier _: any NSCopying,
    ) -> UITargetedPreview? {
        capsulePreview()
    }

    override func contextMenuInteraction(
        _: UIContextMenuInteraction, configuration _: UIContextMenuConfiguration,
        dismissalPreviewForItemWithIdentifier _: any NSCopying,
    ) -> UITargetedPreview? {
        capsulePreview()
    }

    func setSlide(_ share: CGFloat, neighbor: String? = nil) {
        slide = min(max(share, -1), 1)
        if let neighbor { neighborLabel.text = neighbor }
        setNeedsLayout()
        layoutIfNeeded()
    }

    private func capsulePreview() -> UITargetedPreview? {
        guard let capsule = menuPreview?(), capsule.window != nil else { return nil }
        let parameters = UIPreviewParameters()
        parameters.backgroundColor = .clear
        parameters.visiblePath = UIBezierPath(roundedRect: capsule.bounds, cornerRadius: capsule.bounds.height / 2)
        return UITargetedPreview(view: capsule, parameters: parameters)
    }
}
