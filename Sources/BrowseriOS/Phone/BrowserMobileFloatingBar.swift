// BrowserMobileFloatingBar.swift

import UIKit

// MARK: - BrowserMobileCapsuleGlyph

/// A button's symbol in the address's capsule, `shift` from its middle.
struct BrowserMobileCapsuleGlyph: Equatable {
    let image: UIImage?
    let shift: CGFloat
}

// MARK: - BrowserMobileBarStyle

/// How the bottom bar stands: floating over the page as glass, its three buttons
/// alone or with the site's address between them, or docked to the screen's edge.
enum BrowserMobileBarStyle: String, CaseIterable {
    /// The full-width bar with New Tab in the middle.
    case docked
    /// The docked bar's three buttons, each its own piece of glass, over a blur that grows toward the screen's edge.
    case floating
    /// Tabs, the address with New Tab beside it, and the page menu, each its own piece of glass.
    case address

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

// MARK: - BrowserMobileBarBlur

/// Whether the page shows blurred under the status bar and at the bottom bar. Off, it ends at a solid band. The
/// floating
/// bar's pieces are glass either way.
enum BrowserMobileBarBlur {
    static let key = "BrowserMobileSettings.blursUnderBars"

    static func isOn(_ defaults: UserDefaults = .standard) -> Bool {
        defaults.object(forKey: key) as? Bool ?? true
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

    /// The middle capsule with New Tab pulled out by `share` to both sides, over the place between the circles. Beside
    /// the address New Tab moves inside the capsule, which stays.
    func pulled(_ share: CGFloat) -> CGRect {
        centersPlus ? Self.mix(address, row.insetBy(dx: Self.side + Self.gap, dy: 0), share) : address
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

// MARK: - BrowserMobileSiteName

/// A site's name. One too long for its room keeps its end, which tells whose site it is, and fades at its start; an
/// address without a site keeps its start. All of it moves in an animation.
final class BrowserMobileSiteName: UIView {
    private final class Fade: UIView {
        static let width: CGFloat = 16

        override static var layerClass: AnyClass { CAGradientLayer.self }
    }

    static let font = UIFont.systemFont(ofSize: 17, weight: .medium)

    var text = "" {
        didSet {
            guard text != oldValue else { return }
            fullWidth = width(in: Self.font)
            measure()
        }
    }

    var font = BrowserMobileSiteName.font {
        didSet { if font != oldValue { measure() } }
    }

    var keepsEnd = true {
        didSet { if keepsEnd != oldValue { turnFade() } }
    }

    /// The whole name's, in its font and in the full size.
    private(set) var textWidth: CGFloat = 0
    private(set) var fullWidth: CGFloat = 0

    private let label = UILabel()
    /// What shows of the name: all of it but for the fade at the side it is cut.
    private let shown = UIView()
    private let solid = UIView()
    private let fade = Fade()

    var textColor: UIColor? {
        get { label.textColor }
        set { label.textColor = newValue }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        clipsToBounds = true
        label.font = font
        addSubview(label)
        solid.backgroundColor = .black
        shown.addSubview(solid)
        shown.addSubview(fade)
        mask = shown
        turnFade()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    /// The floating bar's font for the name in `room`: the site matters more than its size, so a long one gives way
    /// down to four fifths.
    func barFont(in room: CGFloat) -> UIFont {
        Self.font.withSize(Self.font.pointSize * min(max(room / max(fullWidth, 1), 0.8), 1))
    }

    func width(in font: UIFont) -> CGFloat {
        (text as NSString).size(withAttributes: [.font: font]).width.rounded(.up)
    }

    /// What shows of the name, this wide in the bar's font. In a smaller font the letters stand a little farther apart,
    /// so one that fits may be a hair wider than its room.
    func shown(of width: CGFloat, in room: CGFloat) -> CGFloat {
        fullWidth * 0.8 < room ? width : min(width, room)
    }

    /// Cuts the name to `width` around `center`, drawn at `scale`.
    func place(width: CGFloat, height: CGFloat, center: CGPoint, scale: CGFloat = 1) {
        let width = min(width, textWidth)
        let over = textWidth - width
        // It slides in with what is cut, so a name on its way to another room does not lose its start at once.
        let faded = min(over * 2, Fade.width)
        bounds = CGRect(x: 0, y: 0, width: width, height: height)
        self.center = center
        transform = CGAffineTransform(scaleX: scale, y: scale)
        label.frame = CGRect(x: keepsEnd ? -over : 0, y: 0, width: textWidth, height: height)
        shown.frame = bounds
        fade.frame = CGRect(
            x: keepsEnd ? faded - Fade.width : width - faded, y: 0, width: Fade.width, height: height,
        )
        solid.frame = CGRect(x: keepsEnd ? faded : 0, y: 0, width: max(width - faded, 0), height: height)
    }

    private func measure() {
        label.text = text
        label.font = font
        textWidth = label.intrinsicContentSize.width.rounded(.up)
    }

    private func turnFade() {
        guard let gradient = fade.layer as? CAGradientLayer else { return }
        gradient.colors = [UIColor.clear.cgColor, UIColor.black.cgColor]
        gradient.startPoint = CGPoint(x: keepsEnd ? 0 : 1, y: 0.5)
        gradient.endPoint = CGPoint(x: keepsEnd ? 1 : 0, y: 0.5)
    }
}

// MARK: - BrowserMobileAddressButton

/// The site's name in the floating bar, with a slashed lock in front of it
/// over plain http.
final class BrowserMobileAddressButton: UIControl {
    /// The lock's, with the gap after it.
    static let lockWidth: CGFloat = 18

    private static let shrunkScale: CGFloat = 0.77

    var title = "" {
        didSet {
            guard title != oldValue else { return }
            name.text = title
            if slide != 0 {
                // A swipe landed: the name that came in is the page's now, and the last one is on its way out.
                neighborName.text = oldValue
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

    /// The name's; the lock is a lighter one.
    var color = UIColor.label {
        didSet {
            for name in [name, neighborName] { name.textColor = color }
            lock.tintColor = color.withAlphaComponent(0.6)
        }
    }

    var menuProvider: (() -> UIMenu?)?
    /// What lifts off the page as the menu opens: the whole capsule.
    var menuPreview: (() -> UIView?)?

    /// The width in the open bar.
    var openWidth: CGFloat = 0 {
        didSet { if openWidth != oldValue { setNeedsLayout() } }
    }

    private let content = UIView()
    private let name = BrowserMobileSiteName()
    private let neighborName = BrowserMobileSiteName()
    private let lock = UIImageView(image: UIImage(
        systemName: "lock.slash.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: 12, weight: .semibold),
    ))

    /// The title's width in the small pill.
    var shrunkWidth: CGFloat {
        (min(name.fullWidth, 240) + (isInsecure ? Self.lockWidth : 0)) * Self.shrunkScale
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
        neighborName.alpha = 0
        addSubview(neighborName)
        lock.tintColor = .secondaryLabel
        lock.contentMode = .center
        lock.isHidden = true
        addSubview(content)
        content.addSubview(name)
        content.addSubview(lock)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let scale = 1 - (1 - Self.shrunkScale) * shrink
        let lockWidth = isInsecure ? Self.lockWidth : 0
        // The room is the open bar's: a title cut there grows no longer while the pill shrinks.
        let width = fit(name, in: Self.room(in: openWidth, isInsecure: isInsecure))
        content.transform = .identity
        content.bounds = CGRect(x: 0, y: 0, width: width + lockWidth, height: 24)
        content.center = CGPoint(x: bounds.midX, y: bounds.midY)
        lock.frame = CGRect(x: 0, y: 0, width: 14, height: 24)
        name.place(width: width, height: 24, center: CGPoint(x: lockWidth + width / 2, y: 12))
        content.transform = CGAffineTransform(scaleX: scale, y: scale)
        layer.cornerRadius = bounds.height / 2
        let way = bounds.width * 0.8
        content.center.x = bounds.midX + slide * way
        content.alpha = max(1 - abs(slide) * 1.8, 0)
        neighborName.place(
            width: fit(neighborName, in: Self.room(in: openWidth, isInsecure: false)), height: 24,
            center: CGPoint(x: bounds.midX + (slide - (slide < 0 ? -1 : 1)) * way, y: bounds.midY), scale: scale,
        )
        neighborName.alpha = max(abs(slide) * 1.8 - 0.8, 0)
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

    /// What a capsule this wide leaves the name between the buttons beside it.
    static func room(in width: CGFloat, isInsecure: Bool) -> CGFloat {
        max(width - 80 - (isInsecure ? lockWidth : 0), 20)
    }

    func setSlide(_ share: CGFloat, neighbor: String? = nil) {
        slide = min(max(share, -1), 1)
        if let neighbor { neighborName.text = neighbor }
        setNeedsLayout()
        layoutIfNeeded()
    }

    /// Gives the name its size in `room`, and returns how much of it shows.
    private func fit(_ name: BrowserMobileSiteName, in room: CGFloat) -> CGFloat {
        name.font = name.barFont(in: room)
        return name.shown(of: name.textWidth, in: room)
    }

    private func capsulePreview() -> UITargetedPreview? {
        guard let capsule = menuPreview?(), capsule.window != nil else { return nil }
        let parameters = UIPreviewParameters()
        parameters.backgroundColor = .clear
        parameters.visiblePath = UIBezierPath(roundedRect: capsule.bounds, cornerRadius: capsule.bounds.height / 2)
        return UITargetedPreview(view: capsule, parameters: parameters)
    }
}
