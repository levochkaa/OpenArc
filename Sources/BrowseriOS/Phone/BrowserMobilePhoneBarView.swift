// BrowserMobilePhoneBarView.swift

import UIKit

// MARK: - BrowserMobilePhoneBarView

/// The phone's bottom bar: the tab stack on the left, New Tab in the middle,
/// the page menu on the right. Scrolling down shrinks it to a strip over the
/// home indicator. Over the tab switcher the same bar shows Spaces and
/// Settings in place of the tab stack and the page menu.
final class BrowserMobilePhoneBarView: UIView {
    // MARK: Internal

    static let controlHeight: CGFloat = 40
    static let roundButtonSide: CGFloat = 34
    static let plusWidth: CGFloat = 76
    static let controlTopInset: CGFloat = 12

    /// The material over the page under the bar: it turns light over light
    /// pages and dark over dark ones, and the controls inside follow.
    let background = BrowserMobileBarMaterial()
    let tabStack = BrowserMobileTabStackButton()
    let loadingLine = BrowserMobileLoadingLine()
    let plusButton = UIButton(type: .custom)
    /// The button keeps its gestures while the page menu borrows its visible capsule.
    let plusCapsule = UIView()
    let plusGlyph = UIImageView(image: UIImage(
        systemName: "plus", withConfiguration: UIImage.SymbolConfiguration(pointSize: 20, weight: .semibold),
    ))

    let moreButton = UIButton(type: .custom)
    let spacesButton = UIButton(type: .custom)
    let settingsButton = UIButton(type: .custom)
    /// Marks the page menu button while the page came over plain http.
    let insecureBadge = UIView()
    /// Brings the collapsed bar back. It is off while the controls show, so
    /// it never takes their taps.
    let expandRecognizer = UITapGestureRecognizer()

    private(set) var isCollapsed = false

    /// The side insets the side controls keep clear of. Nil takes the safe
    /// area's; a status column at the side (iPhone Duo) ends far above the
    /// bar, so the controller leaves its inset out.
    var sideInsets: (left: CGFloat, right: CGFloat)? {
        didSet {
            guard sideInsets?.left != oldValue?.left || sideInsets?.right != oldValue?.right else { return }
            setNeedsLayout()
        }
    }

    /// Spaces and Settings in place of the tab stack and the page menu.
    private(set) var showsSwitcherControls = false

    /// Dark glass and light glyphs over a dark page.
    var isDark = false {
        didSet {
            guard isDark != oldValue else { return }
            background.overrideUserInterfaceStyle = isDark ? .dark : .light
            applyTheme()
        }
    }

    /// The controls beside New Tab that show now: the tab stack and the page
    /// menu, or Spaces and Settings.
    var sideControls: [UIControl] {
        showsSwitcherControls ? [spacesButton, settingsButton] : [tabStack, moreButton]
    }

    // MARK: Private

    private var roundButtons: [UIButton] { [moreButton, spacesButton, settingsButton] }

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.phoneBar"
        clipsToBounds = false
        tabStack.accessibilityIdentifier = "browser.showTabs"
        plusButton.accessibilityIdentifier = "browser.newTab"
        plusCapsule.layer.cornerCurve = .continuous
        plusCapsule.clipsToBounds = true
        plusCapsule.addSubview(plusGlyph)
        restoreCapsule()
        moreButton.accessibilityIdentifier = "browser.pageMenu"
        moreButton.setImage(
            UIImage(
                systemName: "chevron.up",
                withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .bold),
            ),
            for: .normal,
        )
        moreButton.layer.cornerRadius = Self.roundButtonSide / 2
        insecureBadge.isUserInteractionEnabled = false
        insecureBadge.layer.shadowColor = UIColor.black.cgColor
        insecureBadge.layer.shadowOffset = .zero
        insecureBadge.layer.shadowRadius = 3
        insecureBadge.isHidden = true
        insecureBadge.bounds = CGRect(x: 0, y: 0, width: 18.7, height: 18.7)
        insecureBadge.layer.cornerRadius = 18.7 / 2
        let lock = UIImageView(image: UIImage(
            systemName: "lock.slash.fill", withConfiguration: UIImage.SymbolConfiguration(
                pointSize: 9,
                weight: .semibold,
            ),
        ))
        lock.tintColor = UIColor(red: 0.545, green: 0.545, blue: 0.565, alpha: 1)
        lock.center = CGPoint(x: 18.7 / 2, y: 18.7 / 2)
        insecureBadge.addSubview(lock)
        moreButton.addSubview(insecureBadge)
        refreshLanguage()
        for (button, symbol, size, id) in [
            (spacesButton, "desktopcomputer", 16, "browser.spaces"),
            (settingsButton, "gear", 18, "browser.settings"),
        ] as [(UIButton, String, CGFloat, String)] {
            button.setImage(
                UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(
                    pointSize: size, weight: .medium,
                )),
                for: .normal,
            )
            button.accessibilityIdentifier = id
            button.layer.cornerRadius = Self.roundButtonSide / 2
            button.alpha = 0
            button.isUserInteractionEnabled = false
        }
        for button in (roundButtons as [UIView]) + [plusCapsule] {
            button.layer.borderWidth = 1 / 3
        }
        // Pressed, New Tab gives a little, the round buttons more and the
        // tab stack most, slowly.
        BrowserMobilePressFeedback.attach(to: plusButton, scale: 0.95, duration: 0.1)
        for button in roundButtons {
            BrowserMobilePressFeedback.attach(to: button, scale: 0.92, duration: 0.1)
        }
        BrowserMobilePressFeedback.attach(to: tabStack, scale: 0.85, duration: 0.3)
        expandRecognizer.isEnabled = false
        addGestureRecognizer(expandRecognizer)
        background.overrideUserInterfaceStyle = .light
        background.showsTopHairline = true
        addSubview(background)
        if #available(iOS 17,*) {
            background.contentView.registerForTraitChanges([UITraitUserInterfaceStyle.self]) {
                [weak self] (_: UIView, _: UITraitCollection) in self?.applyTheme()
            }
        }
        background.contentView.addSubview(tabStack)
        background.contentView.addSubview(plusButton)
        background.contentView.addSubview(moreButton)
        background.contentView.addSubview(spacesButton)
        background.contentView.addSubview(settingsButton)
        addSubview(loadingLine)
        applyTheme()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        background.frame = bounds
        loadingLine.frame = CGRect(
            x: 0, y: -BrowserMobileLoadingLine.glowAbove, width: bounds.width,
            height: BrowserMobileLoadingLine.glowAbove + BrowserMobileLoadingLine.glowBelow,
        )
        let centerY = Self.controlTopInset + Self.controlHeight / 2
        let capsule = Self.capsuleFrame(width: bounds.width)
        plusButton.bounds = CGRect(origin: .zero, size: capsule.size)
        plusButton.center = CGPoint(x: capsule.midX, y: capsule.midY)
        // Beside a side inset (landscape) the side controls move in, most of
        // the inset on the left and all but 8 points of it on the right.
        let insets = sideInsets ?? (safeAreaInsets.left, safeAreaInsets.right)
        let left = max(insets.left - 24, 0)
        let right = max(insets.right - 8, 0)
        moreButton.bounds = CGRect(x: 0, y: 0, width: Self.roundButtonSide, height: Self.roundButtonSide)
        moreButton.center = CGPoint(x: bounds.maxX - right - 24 - Self.roundButtonSide / 2, y: centerY)
        insecureBadge.center = CGPoint(x: Self.roundButtonSide / 2 + 12.8, y: Self.roundButtonSide / 2 - 13.2)
        settingsButton.frame = moreButton.frame
        spacesButton.bounds = moreButton.bounds
        spacesButton.center = CGPoint(x: left + 24 + Self.roundButtonSide / 2, y: centerY)
        tabStack.bounds = CGRect(x: 0, y: 0, width: 76, height: 64)
        tabStack.center = CGPoint(x: left + 9 + 38, y: centerY)
    }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        setNeedsLayout()
    }

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        // The tab stack's cards lean past the bar's top edge.
        super.point(inside: point, with: event) || tabStack.frame.contains(point)
    }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if #available(iOS 17, *) { return }
        applyTheme()
    }

    static func capsuleFrame(width: CGFloat) -> CGRect {
        CGRect(x: (width - plusWidth) / 2, y: controlTopInset, width: plusWidth, height: controlHeight)
    }

    /// Height for the bar above `safeBottom`: room for the controls and the
    /// home indicator, or only the indicator's strip when collapsed.
    static func height(safeBottom: CGFloat, collapsed: Bool) -> CGFloat {
        let strip = max(safeBottom, 12)
        return collapsed ? strip : controlTopInset + controlHeight + max(safeBottom - 10, 12)
    }

    func refreshLanguage() {
        tabStack.accessibilityLabel = String(mobile: "Tabs")
        plusButton.accessibilityLabel = String(mobile: "New Tab")
        moreButton.accessibilityLabel = String(mobile: "Page Menu")
        spacesButton.accessibilityLabel = String(mobile: "Spaces")
        settingsButton.accessibilityLabel = String(mobile: "Settings")
        nameStrip()
    }

    /// Swaps the tab stack and the page menu for Spaces and Settings; call it
    /// inside an animation to crossfade them, the bar's material with them.
    func setShowsSwitcherControls(_ shows: Bool, showsMaterial: Bool? = nil) {
        showsSwitcherControls = shows
        // Keep the material over scrolling tiles. The card stack has its own backdrop.
        background.showsMaterial = showsMaterial ?? !shows
        for (view, visible) in [
            (tabStack, !shows), (moreButton, !shows), (spacesButton, shows), (settingsButton, shows),
        ] as [(UIView, Bool)] {
            view.alpha = visible ? 1 : 0
            view.isUserInteractionEnabled = visible
        }
    }

    func setCollapsed(_ collapsed: Bool) {
        setCollapseProgress(collapsed ? 1 : 0)
    }

    /// How far the bar has slid toward its strip, 0 to 1: the controls fade
    /// as it goes, and a tap on the strip expands it only once it is all the
    /// way down.
    func setCollapseProgress(_ progress: CGFloat) {
        let progress = min(max(progress, 0), 1)
        isCollapsed = progress >= 1
        expandRecognizer.isEnabled = isCollapsed
        // The strip is one button for VoiceOver; the open bar is only what holds its controls.
        isAccessibilityElement = isCollapsed
        accessibilityTraits = isCollapsed ? .button : .none
        nameStrip()
        for view in [tabStack, plusButton, moreButton] as [UIView] {
            view.alpha = 1 - progress
            view.isUserInteractionEnabled = progress < 0.5
        }
    }

    func restoreCapsule() {
        plusButton.addSubview(plusCapsule)
        plusCapsule.isUserInteractionEnabled = false
        plusCapsule.frame = CGRect(x: 0, y: 0, width: Self.plusWidth, height: Self.controlHeight)
        plusCapsule.layer.cornerRadius = Self.controlHeight / 2
        plusGlyph.center = CGPoint(x: plusCapsule.bounds.midX, y: plusCapsule.bounds.midY)
        plusGlyph.alpha = 1
    }

    private func nameStrip() {
        accessibilityLabel = isCollapsed ? String(mobile: "Show Toolbar") : nil
    }

    private func applyTheme() {
        for button in (roundButtons as [UIView]) + [plusCapsule] {
            button.backgroundColor = BrowserMobileBackdrop.buttonFill
            button.layer.borderColor = BrowserMobileBackdrop.buttonBorder
                .resolvedColor(with: background.contentView.traitCollection)
                .cgColor
            button.tintColor = BrowserMobileBackdrop.glyph
        }
        // A white badge with a soft shadow on the light bar, a black one on the dark bar.
        insecureBadge.backgroundColor = isDark ? .black : .white
        insecureBadge.layer.shadowOpacity = isDark ? 0 : 0.14
    }
}

// MARK: - BrowserMobileTabStackButton

/// Two small tilted pictures of the tabs before this one; tapping opens the switcher.
/// A card with no tab behind it stays as a blank translucent card, so the
/// stack always shows two. A blank front card hides the back one where they
/// overlap, as a picture would.
final class BrowserMobileTabStackButton: UIControl {
    // MARK: Internal

    static let cardSize = CGSize(width: 25.8, height: 29.3)
    static let cardRadius: CGFloat = 3.35

    /// Centers of the two cards relative to the button's center.
    static let frontOffset = CGPoint(x: 7.1, y: -5.1)
    static let backOffset = CGPoint(x: -7.3, y: 3.8)
    static let frontAngle: CGFloat = 8.7 * .pi / 180
    static let backAngle: CGFloat = -19.4 * .pi / 180

    // MARK: Private

    private static let blankFill = UIColor {
        $0.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: 0.12) : UIColor(white: 0, alpha: 0.08)
    }

    private static let edge = UIColor {
        $0.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: 0.14) : UIColor(white: 0, alpha: 0.14)
    }

    let front = BrowserMobileTabStackButton.card()
    let back = BrowserMobileTabStackButton.card()
    /// Shares of the pictures' width to leave out at each side: the page's
    /// side insets, such as the strip beside the camera on iPhone Duo.
    var sideCrop: (left: CGFloat, right: CGFloat) = (0, 0)
    /// The status bar's strip at the pictures' top to leave out, as a share
    /// of their width, so they match the switcher's cards that fly into them.
    var topCrop: CGFloat = 0

    override init(frame: CGRect) {
        super.init(frame: frame)
        addSubview(back)
        addSubview(front)
        isAccessibilityElement = true
        accessibilityTraits = .button
        if #available(iOS 17,*) {
            registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Self, _) in self.applyCardColors() }
        }
        applyCardColors()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        for (card, offset, angle) in [
            (front, Self.frontOffset, Self.frontAngle), (back, Self.backOffset, Self.backAngle),
        ] {
            card.transform = .identity
            card.bounds = CGRect(origin: .zero, size: Self.cardSize)
            card.center = CGPoint(x: center.x + offset.x, y: center.y + offset.y)
            card.transform = CGAffineTransform(rotationAngle: angle)
        }
        updateBackMask()
    }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if #available(iOS 17, *) { return }
        applyCardColors()
    }

    private static func card() -> UIImageView {
        let view = UIImageView()
        view.contentMode = .scaleAspectFill
        view.layer.cornerRadius = cardRadius
        view.layer.cornerCurve = .continuous
        view.layer.masksToBounds = true
        view.layer.borderWidth = 0.5
        view.isUserInteractionEnabled = false
        return view
    }

    /// The back card slides out from under the front one to its place, as
    /// when a tab joins the stack behind the page.
    func fanOutBack() {
        layoutIfNeeded()
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        back.center = CGPoint(x: center.x + Self.frontOffset.x, y: center.y + Self.frontOffset.y)
        back.transform = CGAffineTransform(rotationAngle: Self.frontAngle)
        // The cut-out fits only the resting cards.
        back.layer.mask = nil
        // Starting at the spring's own pace (velocity = 2π / duration), the
        // card closes the gap at a steady 1 − e^(−22t) with no slow start.
        UIView.browserSpring(
            springDuration: 0.285, bounce: 0, initialSpringVelocity: 22, delay: 1 / 60,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            self.back.center = CGPoint(x: center.x + Self.backOffset.x, y: center.y + Self.backOffset.y)
            self.back.transform = CGAffineTransform(rotationAngle: Self.backAngle)
        } completion: { _ in
            self.updateBackMask()
        }
    }

    func setImages(front frontImage: UIImage?, back backImage: UIImage?) {
        fill(front, frontImage)
        fill(back, backImage)
        applyCardColors()
    }

    private func fill(_ view: UIImageView, _ image: UIImage?) {
        view.image = image
        // Keep the page's top in view; the bottom is cut off. A page wider
        // than the card's shape, as in landscape, fills its height instead
        // and loses its sides evenly.
        if let image, image.size.width > 0 {
            var share = max(1 - sideCrop.left - sideCrop.right, 0.1)
            var left = sideCrop.left
            let top = min(image.size.width * topCrop / max(image.size.height, 1), 0.5)
            let available = image.size.height * (1 - top)
            var visibleHeight = image.size.width * share * Self.cardSize.height / Self.cardSize.width
            if visibleHeight > available {
                let narrowed = share * available / visibleHeight
                left += (share - narrowed) / 2
                share = narrowed
                visibleHeight = available
            }
            view.layer.contentsRect = CGRect(
                x: left, y: top, width: share, height: visibleHeight / image.size.height,
            )
            view.contentMode = .scaleToFill
        } else {
            view.layer.contentsRect = CGRect(x: 0, y: 0, width: 1, height: 1)
        }
    }

    private func applyCardColors() {
        for card in [front, back] {
            card.backgroundColor = card.image == nil ? Self.blankFill : .white
            card.layer.borderColor = Self.edge.resolvedColor(with: traitCollection).cgColor
        }
        updateBackMask()
    }

    /// Cuts the blank front card's shape out of the back card, so the two
    /// translucent cards do not add up where they overlap. A front picture
    /// covers the back card by itself.
    private func updateBackMask() {
        guard front.image == nil else {
            back.layer.mask = nil
            return
        }
        let size = Self.cardSize
        // The front card's outline in the back card's own space.
        let toScreen = CGAffineTransform(translationX: front.center.x, y: front.center.y)
            .rotated(by: Self.frontAngle)
            .translatedBy(x: -size.width / 2, y: -size.height / 2)
        let toBack = CGAffineTransform(translationX: size.width / 2, y: size.height / 2)
            .rotated(by: -Self.backAngle)
            .translatedBy(x: -back.center.x, y: -back.center.y)
        let outline = UIBezierPath(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: Self.cardRadius)
        outline.apply(toScreen.concatenating(toBack))
        let path = UIBezierPath(rect: CGRect(origin: .zero, size: size).insetBy(dx: -2, dy: -2))
        path.append(outline)
        let mask = back.layer.mask as? CAShapeLayer ?? CAShapeLayer()
        mask.fillRule = .evenOdd
        mask.path = path.cgPath
        back.layer.mask = mask
    }
}
