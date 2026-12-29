// BrowserMobileLoadErrorView.swift

import UIKit

// MARK: - BrowserMobileLoadErrorView

/// What shows in place of a page that failed to load: a sad face and the
/// error. Reloading stays in the page menu. It fills its own background and
/// centers its content inside `contentInsets`.
final class BrowserMobileLoadErrorView: UIView {
    // MARK: Internal

    static let background = UIColor {
        $0.userInterfaceStyle == .dark ? .black : UIColor(red: 234 / 255, green: 235 / 255, blue: 238 / 255, alpha: 1)
    }

    private static let faceColor = UIColor {
        $0.userInterfaceStyle == .dark
            ? UIColor(white: 52 / 255, alpha: 1)
            : UIColor(red: 190 / 255, green: 192 / 255, blue: 209 / 255, alpha: 1)
    }

    private static let titleColor = UIColor {
        $0.userInterfaceStyle == .dark
            ? UIColor(white: 254 / 255, alpha: 1)
            : UIColor(red: 14 / 255, green: 17 / 255, blue: 95 / 255, alpha: 1)
    }

    private static let messageColor = UIColor {
        $0.userInterfaceStyle == .dark
            ? UIColor(red: 137 / 255, green: 138 / 255, blue: 137 / 255, alpha: 1)
            : UIColor(red: 137 / 255, green: 139 / 255, blue: 166 / 255, alpha: 1)
    }

    /// From the face's bottom to the title's cap height, and from the
    /// title's baseline to the message's cap height.
    private static let faceToTitle: CGFloat = 70.7
    private static let titleToMessage: CGFloat = 30.3
    private static let messageToDetails: CGFloat = 20
    private static let sideInset: CGFloat = 40
    /// Room the words keep from a side inset, such as the camera column.
    private static let insetGap: CGFloat = 16
    /// The narrowest column of words that still centers on the whole view.
    private static let narrowestCentered: CGFloat = 240

    /// Insets of the area the content centers in, such as the status bar
    /// above and the bar below.
    var contentInsets = UIEdgeInsets.zero {
        didSet { if contentInsets != oldValue { setNeedsLayout() } }
    }

    // MARK: Private

    private let face = BrowserMobileLoadErrorFace()
    private let titleLabel = UILabel()
    private let messageLabel = UILabel()
    private let detailsLabel = UILabel()

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.loadError"
        backgroundColor = Self.background
        face.color = Self.faceColor
        refreshLanguage()
        titleLabel.font = UIFontMetrics(forTextStyle: .title1).scaledFont(for: .systemFont(
            ofSize: 28,
            weight: .semibold,
        ))
        titleLabel.adjustsFontForContentSizeCategory = true
        titleLabel.textColor = Self.titleColor
        titleLabel.textAlignment = .center
        titleLabel.numberOfLines = 0
        titleLabel.accessibilityTraits = .header
        messageLabel.font = UIFontMetrics(forTextStyle: .body).scaledFont(for: .systemFont(ofSize: 20))
        messageLabel.adjustsFontForContentSizeCategory = true
        messageLabel.textColor = Self.messageColor
        messageLabel.textAlignment = .center
        messageLabel.numberOfLines = 0
        detailsLabel.font = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: .systemFont(ofSize: 15))
        detailsLabel.adjustsFontForContentSizeCategory = true
        detailsLabel.textColor = Self.messageColor
        detailsLabel.textAlignment = .center
        detailsLabel.numberOfLines = 0
        detailsLabel.isHidden = true
        detailsLabel.accessibilityIdentifier = "browser.loadError.details"
        for view in [face, titleLabel, messageLabel, detailsLabel] as [UIView] {
            addSubview(view)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let area = bounds.inset(by: contentInsets)
        // The content centers on the whole view, as on iPhone Duo beside its
        // camera column, while a column of words that wide stays clear of
        // the side insets; only a narrower one centers in the area.
        let reach = min(bounds.midX - area.minX, area.maxX - bounds.midX) - Self.insetGap
        let centerX = 2 * reach >= Self.narrowestCentered ? bounds.midX : area.midX
        let width = max(
            centerX == bounds.midX
                ? min(2 * reach, bounds.width - 2 * Self.sideInset)
                : area.width - 2 * Self.sideInset,
            1,
        )
        let titleFont = titleLabel.font ?? .systemFont(ofSize: 28)
        let messageFont = messageLabel.font ?? .systemFont(ofSize: 20)
        let titleHeight = titleLabel.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        let messageHeight = messageLabel.isHidden
            ? 0
            : messageLabel.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        let detailsHeight = detailsLabel.isHidden
            ? 0
            : detailsLabel.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        // Labels put their first baseline an ascender below their top.
        let titleGap = Self.faceToTitle - (titleFont.ascender - titleFont.capHeight)
        let messageGap = Self.titleToMessage + titleFont.descender - (messageFont.ascender - messageFont.capHeight)
        let faceSize = BrowserMobileLoadErrorFace.size
        // The face and the words center in the area.
        var blockHeight = faceSize.height + titleGap + titleHeight + (messageLabel.isHidden
            ? 0
            : messageGap + messageHeight)
        if !detailsLabel.isHidden { blockHeight += Self.messageToDetails + detailsHeight }
        // On a short window the words matter more than the face.
        face.isHidden = !detailsLabel.isHidden && blockHeight > area.height
        if face.isHidden { blockHeight -= faceSize.height + titleGap }
        var y = (area.midY - blockHeight / 2).rounded()
        face.frame = CGRect(
            x: (centerX - faceSize.width / 2).rounded(),
            y: y,
            width: faceSize.width,
            height: faceSize.height,
        )
        if !face.isHidden { y += faceSize.height + titleGap }
        titleLabel.frame = CGRect(x: centerX - width / 2, y: y, width: width, height: titleHeight)
        y += titleHeight
        if !messageLabel.isHidden {
            y += messageGap
            messageLabel.frame = CGRect(x: centerX - width / 2, y: y, width: width, height: messageHeight)
            y += messageHeight
        }
        if !detailsLabel.isHidden {
            y += Self.messageToDetails
            detailsLabel.frame = CGRect(x: centerX - width / 2, y: y, width: width, height: detailsHeight)
        }
    }

    func refreshLanguage() {
        titleLabel.text = String(mobile: "Loading Error")
    }

    func setMessage(_ message: String?, details: String? = nil) {
        messageLabel.text = message
        messageLabel.isHidden = message?.isEmpty ?? true
        detailsLabel.text = details
        detailsLabel.isHidden = details?.isEmpty ?? true
        setNeedsLayout()
    }
}

// MARK: - BrowserMobileLoadErrorFace

/// Two crossed-out eyes over a frown, in thick round strokes.
private final class BrowserMobileLoadErrorFace: UIView {
    static let size = CGSize(width: 133, height: 142.3)

    private static let stroke: CGFloat = 20
    /// Half the length of each eye's arms along either axis.
    private static let eyeReach: CGFloat = 18.5
    private static let eyeCenters = [CGPoint(x: 28.5, y: 28.5), CGPoint(x: 104.5, y: 28.5)]
    private static let mouthRadius: CGFloat = 103
    /// Half the distance between the frown's two ends, and their height.
    private static let mouthHalfWidth: CGFloat = 51.85
    private static let mouthEndY: CGFloat = 132.3

    override static var layerClass: AnyClass { CAShapeLayer.self }

    var color = UIColor.gray {
        didSet { applyColor() }
    }

    private var shape: CAShapeLayer? { layer as? CAShapeLayer }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        shape?.fillColor = nil
        shape?.lineWidth = Self.stroke
        shape?.lineCap = .round
        shape?.path = Self.path()
        if #available(iOS 17,*) {
            registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (view: Self, _) in view.applyColor() }
        }
        applyColor()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if #available(iOS 17, *) { return }
        applyColor()
    }

    private static func path() -> CGPath {
        let path = CGMutablePath()
        for center in eyeCenters {
            path.move(to: CGPoint(x: center.x - eyeReach, y: center.y - eyeReach))
            path.addLine(to: CGPoint(x: center.x + eyeReach, y: center.y + eyeReach))
            path.move(to: CGPoint(x: center.x + eyeReach, y: center.y - eyeReach))
            path.addLine(to: CGPoint(x: center.x - eyeReach, y: center.y + eyeReach))
        }
        let half = asin(mouthHalfWidth / mouthRadius)
        let center = CGPoint(x: size.width / 2, y: mouthEndY + mouthRadius * cos(half))
        // Up is negative y: the frown runs over the top of its circle.
        path.move(to: CGPoint(x: center.x - mouthHalfWidth, y: mouthEndY))
        path.addArc(
            center: center, radius: mouthRadius,
            startAngle: -.pi / 2 - half, endAngle: -.pi / 2 + half, clockwise: false,
        )
        return path
    }

    private func applyColor() {
        shape?.strokeColor = color.resolvedColor(with: traitCollection).cgColor
    }
}
