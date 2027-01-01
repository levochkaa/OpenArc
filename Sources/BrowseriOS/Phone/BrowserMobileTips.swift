// BrowserMobileTips.swift

import UIKit

// MARK: - BrowserMobileTips

/// The tips that teach the phone shell's gestures, one at a time over a
/// loaded page: each shows once, in order, a few pages apart.
enum BrowserMobileTips {
    /// The bar control a tip is about: it gets a ring and the glow.
    enum Target: Equatable {
        case plus
        case more
        case tabStack
        /// The screen's left edge: the glow only, no ring.
        case leftEdge
    }

    struct Tip: Equatable {
        var title: String
        /// The line under the title; `%@` is where `symbol` shows.
        var subtitle: String
        var symbol: String
        var target: Target
    }

    /// Pages that finish loading between one tip closing and the next one.
    nonisolated static let pagesBetweenTips = 2

    private static let shownKey = "BrowserMobileTips.shown"

    static var all: [Tip] {
        [
            Tip(
                title: String(mobile: "Swipe the bar to switch tabs"),
                subtitle: glyphLine("Swipe the %@ sideways for your last tab"),
                symbol: "plus", target: .plus,
            ),
            Tip(
                title: String(mobile: "Search from anywhere"),
                subtitle: glyphLine("Swipe up on the bar or tap the %@"),
                symbol: "plus", target: .plus,
            ),
            Tip(
                title: String(mobile: "Pin your favorite sites for quick access"),
                subtitle: glyphLine("Tap the %@ to pin the page"),
                symbol: "pin", target: .more,
            ),
            Tip(
                title: String(mobile: "Ask about the page out loud"),
                subtitle: glyphLine("Hold the %@ and speak"),
                symbol: "plus", target: .plus,
            ),
            Tip(
                title: String(mobile: "Close a tab with a swipe"),
                subtitle: glyphLine("Swipe %@ in from the left edge of the screen"),
                symbol: "arrow.right", target: .leftEdge,
            ),
            Tip(
                title: String(mobile: "Switch between your Spaces"),
                subtitle: glyphLine("Hold the %@ to see every Space"),
                symbol: "square.on.square", target: .tabStack,
            ),
        ]
    }

    /// How many tips have shown, so far.
    static func shownCount(_ defaults: UserDefaults = .standard) -> Int {
        defaults.integer(forKey: shownKey)
    }

    static func setShownCount(_ count: Int, defaults: UserDefaults = .standard) {
        defaults.set(count, forKey: shownKey)
    }

    /// The tip to show after a page finishes loading, if one is due:
    /// `shown` tips already showed, `pagesSinceTip` pages loaded since the
    /// last one closed.
    nonisolated static func nextTip(shown: Int, pagesSinceTip: Int, count: Int) -> Int? {
        guard shown >= 0, shown < count, pagesSinceTip >= pagesBetweenTips else { return nil }
        return shown
    }

    /// The tip's place in the row, as its label says it: "TIP 3/6".
    nonisolated static func counter(index: Int, count: Int) -> String {
        String(format: String(mobile: "TIP %1$@/%2$@"), String(index + 1), String(count))
    }

    /// A line with `%@` for a glyph: looked up as it is, never formatted.
    private static func glyphLine(_ key: String) -> String {
        BrowserAppLanguage.bundle.localizedString(forKey: key, value: nil, table: "Mobile")
    }
}

// MARK: - BrowserMobileTipView

/// A tip over the page: a dark card above the bar with its place in the
/// row, a title and a line with the control's glyph, a ring around that
/// control and a blue and pink glow behind it. Only the card takes touches.
/// The glow is two views of its own: one for the host to put under the bar,
/// one over the bar's material and under its controls, so the bar does not
/// dull it.
final class BrowserMobileTipView: UIView {
    // MARK: Internal

    /// The card's sides from the screen's, its bottom above the bar's controls' middle.
    static let cardInset: CGFloat = 20.5
    static let cardMaxWidth: CGFloat = 400
    static let cardBottomAboveControls: CGFloat = 40
    static let cardRadius: CGFloat = 20
    static let cardColor = UIColor(red: 0.086, green: 0.086, blue: 0.09, alpha: 1)
    /// The title's first cap top below the card's top; the line's first
    /// baseline below the title's last; the card's bottom below the line's last baseline.
    static let titleCapTop: CGFloat = 21
    static let subtitleBaselineBelowTitle: CGFloat = 32
    static let bottomBelowSubtitle: CGFloat = 21.5
    static let textInset: CGFloat = 20.5
    static let titleLineHeight: CGFloat = 23
    /// The close button's middle from the card's top right corner.
    static let closeOffset = CGPoint(x: 24, y: 26)
    /// The counter capsule: from the card's left edge, above its top.
    static let counterInset: CGFloat = 6.5
    static let counterGap: CGFloat = 10.5
    static let counterHeight: CGFloat = 22.5
    static let counterPadding: CGFloat = 8.5
    static let ringWidth: CGFloat = 3.5

    /// Over the bar the glow shows through most at the top edge, gone by this far down.
    static let barGlowTop: CGFloat = 0.85
    static let barGlowDepth: CGFloat = 70

    private static var titleFont: UIFont { .systemFont(ofSize: 22, weight: .bold) }
    private static var subtitleFont: UIFont { .systemFont(ofSize: 13, weight: .regular) }

    var onClose: (() -> Void)?

    /// Goes under the bar, over the page, in the tip's frame.
    let glow = BrowserMobileTipGlowView()
    /// Goes over the bar's material, under its controls; `barFrame` places it.
    let barGlow = UIView()

    /// The bar, in this view's space.
    var barFrame = CGRect.zero {
        didSet { setNeedsLayout() }
    }

    /// The control the tip is about, in this view's space; nil for the screen's edge.
    var targetFrame: CGRect? {
        didSet { setNeedsLayout() }
    }

    /// The middle of the bar's controls, in this view's space.
    var controlsMiddle: CGFloat = 0 {
        didSet { setNeedsLayout() }
    }

    // MARK: Private

    private let tip: BrowserMobileTips.Tip
    private let card = UIView()
    private let counter = UILabel()
    private let counterBackground = UIView()
    private let titleLabel = UILabel()
    private let subtitleLabel = UILabel()
    private let closeButton = UIButton(type: .system)
    private let ring = CAShapeLayer()
    private let barGlowContent = BrowserMobileTipGlowView()
    private let barGlowFade = CAGradientLayer()

    init(tip: BrowserMobileTips.Tip, index: Int, count: Int) {
        self.tip = tip
        super.init(frame: .zero)
        accessibilityIdentifier = "browser.tip"
        barGlow.isUserInteractionEnabled = false
        barGlow.clipsToBounds = true
        barGlow.addSubview(barGlowContent)
        barGlowFade.colors = [UIColor(white: 0, alpha: Self.barGlowTop).cgColor, UIColor.clear.cgColor]
        barGlow.layer.mask = barGlowFade
        ring.fillColor = UIColor.clear.cgColor
        ring.strokeColor = UIColor.white.cgColor
        ring.lineWidth = Self.ringWidth
        layer.addSublayer(ring)
        counterBackground.backgroundColor = UIColor(white: 0.05, alpha: 1)
        counterBackground.layer.cornerCurve = .continuous
        addSubview(counterBackground)
        counter.font = .monospacedSystemFont(ofSize: 11, weight: .medium)
        counter.textColor = UIColor(white: 1, alpha: 0.55)
        counter.text = BrowserMobileTips.counter(index: index, count: count)
        counterBackground.addSubview(counter)
        card.backgroundColor = Self.cardColor
        card.layer.cornerRadius = Self.cardRadius
        card.layer.cornerCurve = .continuous
        card.accessibilityIdentifier = "browser.tip.card"
        addSubview(card)
        titleLabel.numberOfLines = 0
        titleLabel.attributedText = Self.title(tip.title)
        card.addSubview(titleLabel)
        subtitleLabel.numberOfLines = 0
        subtitleLabel.attributedText = Self.subtitle(tip.subtitle, symbol: tip.symbol)
        card.addSubview(subtitleLabel)
        closeButton.setImage(
            UIImage(
                systemName: "xmark",
                withConfiguration: UIImage.SymbolConfiguration(pointSize: 11, weight: .medium),
            ),
            for: .normal,
        )
        closeButton.tintColor = UIColor(white: 1, alpha: 0.6)
        closeButton.accessibilityIdentifier = "browser.tip.close"
        closeButton.accessibilityLabel = String(mobile: "Close")
        closeButton.addAction(UIAction { [weak self] _ in self?.onClose?() }, for: .touchUpInside)
        card.addSubview(closeButton)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let width = min(bounds.width - Self.cardInset * 2, Self.cardMaxWidth)
        let textWidth = width - Self.textInset - Self.closeOffset.x * 2
        let titleFont = Self.titleFont
        let titleSize = titleLabel.sizeThatFits(CGSize(width: textWidth, height: .greatestFiniteMagnitude))
        // A line's baseline sits its descender above the line's bottom.
        let lineBaseline = Self.titleLineHeight + titleFont.descender
        let titleTop = Self.titleCapTop - (lineBaseline - titleFont.capHeight)
        let titleLastBaseline = titleTop + titleSize.height + titleFont.descender
        let subtitleFont = Self.subtitleFont
        let subtitleSize = subtitleLabel.sizeThatFits(
            CGSize(width: width - Self.textInset * 2, height: .greatestFiniteMagnitude),
        )
        let subtitleBaseline = titleLastBaseline + Self.subtitleBaselineBelowTitle
        // A line that wraps grows down, away from the title. The glyph makes its own line taller.
        let subtitleLine = subtitleLabel.sizeThatFits(
            CGSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude),
        )
        .height
        let subtitleTop = subtitleBaseline - subtitleLine - subtitleFont.descender
        let height = subtitleBaseline + subtitleSize.height - subtitleLine + Self.bottomBelowSubtitle
        card.frame = CGRect(
            x: (bounds.width - width) / 2, y: controlsMiddle - Self.cardBottomAboveControls - height,
            width: width, height: height,
        )
        titleLabel.frame = CGRect(x: Self.textInset, y: titleTop, width: textWidth, height: titleSize.height)
        subtitleLabel.frame = CGRect(
            x: Self.textInset, y: subtitleTop, width: width - Self.textInset * 2, height: subtitleSize.height,
        )
        closeButton.bounds = CGRect(x: 0, y: 0, width: 44, height: 44)
        closeButton.center = CGPoint(x: width - Self.closeOffset.x, y: Self.closeOffset.y)
        let counterSize = counter.sizeThatFits(.zero)
        counterBackground.frame = CGRect(
            x: card.frame.minX + Self.counterInset,
            y: card.frame.minY - Self.counterGap - Self.counterHeight,
            width: ceil(counterSize.width) + Self.counterPadding * 2, height: Self.counterHeight,
        )
        counterBackground.layer.cornerRadius = Self.counterHeight / 2
        counter.frame = counterBackground.bounds
        counter.textAlignment = .center
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if let target = targetFrame {
            // Just outside the control's edge.
            let outline = target.insetBy(dx: -Self.ringWidth / 2, dy: -Self.ringWidth / 2)
            ring.path = UIBezierPath(
                roundedRect: outline, cornerRadius: min(outline.width, outline.height) / 2,
            ).cgPath
            glow.target = CGPoint(x: target.midX, y: target.midY)
        } else {
            ring.path = nil
            glow.target = CGPoint(x: 0, y: controlsMiddle)
        }
        CATransaction.commit()
        glow.frame = frame
        barGlow.frame = CGRect(origin: .zero, size: barFrame.size)
        barGlowContent.frame = CGRect(
            x: -barFrame.minX, y: -barFrame.minY, width: bounds.width, height: bounds.height,
        )
        barGlowContent.target = glow.target
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        barGlowFade.frame = barGlow.bounds
        barGlowFade.locations = [0, NSNumber(value: Double(min(Self.barGlowDepth / max(barFrame.height, 1), 1)))]
        CATransaction.commit()
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        // The page and the bar stay usable around the card.
        let hit = super.hitTest(point, with: event)
        return hit === self ? nil : hit
    }

    /// The line with the control's glyph where `%@` stands.
    static func subtitle(_ format: String, symbol: String) -> NSAttributedString {
        let color = UIColor(white: 1, alpha: 0.5)
        let attributes: [NSAttributedString.Key: Any] = [.font: subtitleFont, .foregroundColor: color]
        let parts = format.components(separatedBy: "%@")
        let text = NSMutableAttributedString(string: parts[0], attributes: attributes)
        guard parts.count > 1 else { return text }
        let configuration = UIImage.SymbolConfiguration(font: subtitleFont, scale: .small)
        if let image = UIImage(systemName: symbol, withConfiguration: configuration)?
            .withTintColor(color, renderingMode: .alwaysOriginal)
        {
            text.append(NSAttributedString(attachment: NSTextAttachment(image: image)))
        }
        text.append(NSAttributedString(string: parts.dropFirst().joined(separator: ""), attributes: attributes))
        return text
    }

    private static func title(_ text: String) -> NSAttributedString {
        let style = NSMutableParagraphStyle()
        style.minimumLineHeight = titleLineHeight
        style.maximumLineHeight = titleLineHeight
        return NSAttributedString(string: text, attributes: [
            .font: titleFont, .foregroundColor: UIColor.white, .paragraphStyle: style,
        ])
    }

    /// Fades in while the card rises a little.
    func present() {
        alpha = 0
        glow.alpha = 0
        barGlow.alpha = 0
        card.transform = CGAffineTransform(translationX: 0, y: 12)
        counterBackground.transform = card.transform
        UIView.browserSpring(
            springDuration: 0.35,
            bounce: 0,
            initialSpringVelocity: 0,
            delay: 0,
            options: [.allowUserInteraction],
        ) {
            self.alpha = 1
            self.glow.alpha = 1
            self.barGlow.alpha = 1
            self.card.transform = .identity
            self.counterBackground.transform = .identity
        }
    }

    /// Fades out and removes itself.
    func dismiss() {
        isUserInteractionEnabled = false
        UIView.animate(
            withDuration: 0.2,
            delay: 0,
            options: [.allowUserInteraction, .curveEaseOut, .beginFromCurrentState],
        ) {
            self.alpha = 0
            self.glow.alpha = 0
            self.barGlow.alpha = 0
        } completion: { _ in
            self.glow.removeFromSuperview()
            self.barGlow.removeFromSuperview()
            self.removeFromSuperview()
        }
    }
}

// MARK: - BrowserMobileTipGlowView

/// A pink glow just above the control a tip is about and a fainter blue
/// one beside it, over the page.
final class BrowserMobileTipGlowView: UIView {
    // MARK: Private

    /// Each blob's color and peak opacity, its middle from the target (the
    /// blue one's sideways offset points toward the screen's middle) and
    /// its radii.
    private static let blobs: [(color: UIColor, alpha: CGFloat, offset: CGPoint, radii: CGSize)] = [
        (
            UIColor(red: 0.321, green: 0.348, blue: 0.82, alpha: 1), 0.4,
            CGPoint(x: 218, y: -67), CGSize(width: 215, height: 187),
        ),
        (
            UIColor(red: 0.823, green: 0.303, blue: 0.721, alpha: 1), 0.672,
            CGPoint(x: 31, y: -53), CGSize(width: 202, height: 116),
        ),
    ]

    // MARK: Internal

    /// The control's middle.
    var target = CGPoint.zero {
        didSet { setNeedsLayout() }
    }

    private let layers: [CAGradientLayer] = blobs.map { blob in
        let layer = CAGradientLayer()
        layer.type = .radial
        layer.colors = [
            blob.color.withAlphaComponent(blob.alpha).cgColor,
            blob.color.withAlphaComponent(blob.alpha * 0.6).cgColor,
            blob.color.withAlphaComponent(0).cgColor,
        ]
        layer.locations = [0, 0.45, 1]
        layer.startPoint = CGPoint(x: 0.5, y: 0.5)
        layer.endPoint = CGPoint(x: 1, y: 1)
        return layer
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        for layer in layers {
            self.layer.addSublayer(layer)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        // Offsets point away from the nearer side, toward the middle.
        let toward: CGFloat = target.x > bounds.midX ? -1 : 1
        for (layer, blob) in zip(layers, Self.blobs) {
            let middle = CGPoint(x: target.x + blob.offset.x * toward, y: target.y + blob.offset.y)
            layer.frame = CGRect(
                x: middle.x - blob.radii.width, y: middle.y - blob.radii.height,
                width: blob.radii.width * 2, height: blob.radii.height * 2,
            )
        }
        CATransaction.commit()
    }
}
