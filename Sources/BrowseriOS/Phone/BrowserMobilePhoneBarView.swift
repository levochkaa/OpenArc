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

    /// The floating bar's glass, under the controls, and what only it shows.
    let glass = BrowserMobileFloatingGlass()
    let addressButton = BrowserMobileAddressButton()
    let reloadButton = UIButton(type: .custom)
    let backButton = UIButton(type: .custom)
    let forwardButton = UIButton(type: .custom)

    /// Docked to the screen's edge, or one of the floating bars.
    var style = BrowserMobileBarStyle.docked {
        didSet { if style != oldValue { applyStyle() } }
    }

    /// The home indicator's strip under the floating bar.
    var safeBottom: CGFloat = 0 {
        didSet { if safeBottom != oldValue { setNeedsLayout() } }
    }

    /// Scrolling takes the floating bar off the screen, with no small pill left.
    var vanishes = false {
        didSet { if vanishes != oldValue { setNeedsLayout() } }
    }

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
            glass.overrideUserInterfaceStyle = isDark ? .dark : .light
            background.overrideUserInterfaceStyle = isDark ? .dark : .light
            applyTheme()
        }
    }

    private var collapse: CGFloat = 0
    /// A panel that grew out of the floating bar stands in for it.
    private var isUnderPanel = false

    /// The floating bar shows the page's address, which the panels grow out of.
    var showsAddress: Bool { style.isFloating && !showsSwitcherControls }

    /// The controls beside New Tab that show now: the tab stack and the page
    /// menu, or Spaces and Settings.
    var sideControls: [UIControl] {
        showsSwitcherControls ? [spacesButton, settingsButton] : [tabStack, moreButton]
    }

    /// The bar's glass in its own coordinates: a panel grows out of it.
    var panelFrame: CGRect { style.isFloating ? floatingLayout.whole : bounds }

    // MARK: Private

    private var roundButtons: [UIButton] { [moreButton, spacesButton, settingsButton] }

    // MARK: Floating

    private var floatingLayout: BrowserMobileFloatingBarLayout {
        BrowserMobileFloatingBarLayout(
            style: style, size: bounds.size, insets: sideInsets ?? (safeAreaInsets.left, safeAreaInsets.right),
            safeBottom: safeBottom, showsSwitcher: showsSwitcherControls,
        )
    }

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
        glass.overrideUserInterfaceStyle = .light
        glass.isHidden = true
        addSubview(glass)
        addSubview(background)
        if #available(iOS 17,*) {
            background.contentView.registerForTraitChanges([UITraitUserInterfaceStyle.self]) {
                [weak self] (_: UIView, _: UITraitCollection) in self?.applyTheme()
            }
        }
        configureFloatingControls()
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
        glass.frame = bounds
        guard !style.isFloating else { return layoutFloating() }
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
        // Between the pieces of glass a finger is on the page.
        if style.isFloating {
            let reach: CGFloat = isCollapsed ? 12 : 4
            return [glass.leading, glass.trailing, glass.address, glass.tools].contains {
                !$0.isHidden && $0.frame.insetBy(dx: -reach, dy: -reach).contains(point)
            }
        }
        // The tab stack's cards lean past the bar's top edge.
        return super.point(inside: point, with: event) || tabStack.frame.contains(point)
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

    private static func floatingSymbol(_ name: String) -> UIImage? {
        UIImage(systemName: name, withConfiguration: UIImage.SymbolConfiguration(pointSize: 16, weight: .semibold))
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
        guard !style.isFloating else {
            layoutFloating()
            return
        }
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
        collapse = progress
        guard !style.isFloating else {
            layoutFloating()
            return
        }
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
        plusGlyph.isHidden = false
        if style.isFloating {
            plusCapsule.backgroundColor = .clear
            plusCapsule.layer.borderWidth = 0
        }
    }

    /// The controls come back after a panel stood in for them.
    func restoreControls() {
        isUnderPanel = false
        guard !style.isFloating else {
            glass.alpha = 1
            layoutFloating()
            return
        }
        sideControls.forEach { $0.alpha = 1 }
        plusButton.alpha = 1
    }

    /// The controls leave for a panel that stands in for them.
    func hideControls(duration: TimeInterval) {
        guard style.isFloating else {
            plusButton.alpha = 0
            let controls = sideControls
            UIView.animate(withDuration: duration, delay: 0, options: [.beginFromCurrentState]) {
                controls.forEach { $0.alpha = 0 }
            }
            return
        }
        isUnderPanel = true
        UIView.animate(withDuration: duration, delay: 0, options: [.beginFromCurrentState]) {
            self.glass.alpha = 0
            self.layoutFloating()
        }
    }

    /// Where a panel's field starts, in the panel laid out over the whole width.
    func panelCapsule(width: CGFloat) -> CGRect {
        guard style.isFloating else { return Self.capsuleFrame(width: width) }
        return floatingLayout.address.offsetBy(dx: 0, dy: -floatingLayout.whole.minY)
    }

    /// The page's address and what its buttons can do.
    func updateAddress(_ title: String, isInsecure: Bool, isLoading: Bool, canGoBack: Bool, canGoForward: Bool) {
        if addressButton.title != title, style.isFloating, window != nil, !addressButton.title.isEmpty,
           addressButton.slide == 0
        {
            UIView.transition(with: addressButton, duration: 0.2, options: [
                .transitionCrossDissolve, .allowUserInteraction,
            ]) { self.addressButton.title = title }
        } else {
            addressButton.title = title
        }
        addressButton.isInsecure = isInsecure
        reloadButton.setImage(Self.floatingSymbol(isLoading ? "xmark" : "arrow.clockwise"), for: .normal)
        reloadButton.accessibilityLabel = isLoading ? String(mobile: "Stop") : String(mobile: "Reload")
        backButton.isEnabled = canGoBack
        forwardButton.isEnabled = canGoForward
        if style.isFloating { layoutFloating() }
    }

    /// Moves the name with a swipe between tabs; the buttons inside its capsule leave its way.
    func slideAddress(_ share: CGFloat, neighbor: String? = nil) {
        guard style.isFloating else { return }
        addressButton.setSlide(share, neighbor: neighbor)
        layoutFloating()
    }

    private func configureFloatingControls() {
        for (button, symbol, name, id) in [
            (reloadButton, "arrow.clockwise", String(mobile: "Reload"), "browser.bar.reload"),
            (backButton, "chevron.backward", String(mobile: "Back"), "browser.bar.back"),
            (forwardButton, "chevron.forward", String(mobile: "Forward"), "browser.bar.forward"),
        ] {
            button.setImage(Self.floatingSymbol(symbol), for: .normal)
            button.accessibilityLabel = name
            button.accessibilityIdentifier = id
            button.tintColor = .label
            BrowserMobilePressFeedback.attach(to: button, scale: 0.88, duration: 0.1)
        }
        BrowserMobilePressFeedback.attach(to: addressButton, duration: 0.1) { _ in }
        for view in [addressButton, reloadButton, backButton, forwardButton] as [UIView] {
            view.alpha = 0
            view.isUserInteractionEnabled = false
            background.contentView.addSubview(view)
        }
        for control in [addressButton, reloadButton, backButton, forwardButton, tabStack, plusButton]
            as [UIControl] + roundButtons
        {
            control.addAction(UIAction { [weak self, weak control] _ in
                control.map { self?.pressGlass(under: $0, true) }
            }, for: [.touchDown, .touchDragEnter])
            control.addAction(UIAction { [weak self, weak control] _ in
                control.map { self?.pressGlass(under: $0, false) }
            }, for: [.touchUpInside, .touchUpOutside, .touchCancel, .touchDragExit])
        }
    }

    private func pressGlass(under control: UIControl, _ pressed: Bool) {
        guard style.isFloating else { return }
        let middle = control.center
        let piece = [glass.leading, glass.trailing, glass.address, glass.tools].first {
            !$0.isHidden && $0.frame.contains(middle)
        }
        guard let piece else { return }
        glass.press(piece, pressed)
    }

    private func applyStyle() {
        let floats = style.isFloating
        glass.isHidden = !floats
        background.showsMaterial = !floats
        background.showsTopHairline = !floats
        tabStack.cardScale = floats ? 0.78 : 1
        insecureBadge.alpha = floats ? 0 : 1
        if floats {
            glass.address.contentView.addSubview(loadingLine)
            glass.address.contentView.clipsToBounds = true
            glass.address.contentView.layer.cornerCurve = .continuous
        } else {
            addSubview(loadingLine)
            for view in [addressButton, reloadButton, backButton, forwardButton] as [UIView] {
                view.alpha = 0
                view.isUserInteractionEnabled = false
            }
            setShowsSwitcherControls(showsSwitcherControls)
            setCollapseProgress(collapse)
        }
        applyTheme()
        setNeedsLayout()
        layoutIfNeeded()
    }

    private func layoutFloating() {
        guard bounds.width > 0 else { return }
        typealias Layout = BrowserMobileFloatingBarLayout
        let layout = floatingLayout
        let share = collapse
        var mini = layout.mini(titleWidth: addressButton.shrunkWidth)
        if vanishes { mini.origin.y = bounds.height + 20 }
        // The side pieces run into the address and melt away inside it.
        let core = CGRect(x: mini.midX - 12, y: mini.midY - 12, width: 24, height: 24)
        let address = Layout.mix(layout.address, mini, share)
        let leading = Layout.mix(layout.leading, core, share)
        let trailing = Layout.mix(layout.trailing, core, share)
        let tools = Layout.mix(layout.row, core, share)
        glass.address.place(address)
        glass.leading.place(leading)
        glass.trailing.place(trailing)
        glass.tools.place(tools)
        let hasSides = style == .compact || style == .newTab || style == .stacked && showsSwitcherControls
        glass.leading.isHidden = !hasSides
        glass.trailing.isHidden = !hasSides
        glass.tools.isHidden = style != .stacked || showsSwitcherControls
        glass.address.contentView.layer.cornerRadius = address.height / 2

        let isRow = !showsSwitcherControls
        addressButton.openWidth = layout.address.width
        addressButton.sideRoom = style == .capsule ? 60 : 40
        addressButton.shrink = share
        addressButton.frame = address
        addressButton.setNeedsLayout()
        addressButton.layoutIfNeeded()

        let side = CGSize(width: Layout.side, height: Layout.side)
        for button in [reloadButton, backButton, forwardButton] { button.bounds.size = side }
        for button in roundButtons { button.bounds.size = CGSize(
            width: Self.roundButtonSide,
            height: Self.roundButtonSide,
        ) }
        tabStack.bounds.size = CGSize(width: 56, height: Layout.side)
        plusButton.bounds.size = CGSize(width: Self.plusWidth, height: Self.controlHeight)
        func middle(_ rect: CGRect) -> CGPoint { CGPoint(x: rect.midX, y: rect.midY) }
        func slot(_ index: CGFloat) -> CGPoint {
            let inset = 32 * (1 - share)
            return CGPoint(x: tools.minX + inset + (tools.width - inset * 2) * index / 4, y: tools.midY)
        }
        reloadButton.center = CGPoint(x: address.maxX - 24, y: address.midY)
        backButton.center = slot(0)
        forwardButton.center = slot(1)
        switch style {
        case .docked: break
        case .compact:
            tabStack.center = middle(leading)
            moreButton.center = middle(trailing)
            plusButton.center = middle(address)
        case .newTab:
            tabStack.center = middle(leading)
            moreButton.center = CGPoint(x: address.minX + 24, y: address.midY)
            plusButton.center = showsSwitcherControls ? middle(address) : middle(trailing)
        case .capsule:
            tabStack.center = CGPoint(x: address.minX + 32, y: address.midY)
            moreButton.center = CGPoint(x: address.maxX - 28, y: address.midY)
            plusButton.center = middle(address)
        case .stacked:
            plusButton.center = showsSwitcherControls ? middle(address) : slot(2)
            tabStack.center = slot(3)
            moreButton.center = slot(4)
        }
        let ends = style == .capsule
            ? (CGPoint(x: address.minX + 32, y: address.midY), CGPoint(x: address.maxX - 32, y: address.midY))
            : (middle(leading), middle(trailing))
        spacesButton.center = ends.0
        settingsButton.center = ends.1

        // The controls are gone by the middle of the way; the name stays to the end.
        let shown = isUnderPanel ? 0 : 1 - min(share * 2.6, 1)
        func show(_ view: UIView, _ visible: Bool, alpha: CGFloat? = nil) {
            view.alpha = visible ? alpha ?? shown : 0
            view.isUserInteractionEnabled = visible && share < 0.5 && !isUnderPanel
        }
        show(addressButton, isRow, alpha: isUnderPanel ? 0 : 1)
        show(tabStack, isRow)
        let aside = max(1 - abs(addressButton.slide) * 8, 0)
        show(moreButton, isRow, alpha: style == .newTab ? shown * aside : shown)
        show(plusButton, showsSwitcherControls || style == .newTab || style == .stacked)
        show(reloadButton, isRow && style != .capsule, alpha: shown * aside)
        show(backButton, isRow && style == .stacked, alpha: backButton.isEnabled ? shown : shown * 0.3)
        show(forwardButton, isRow && style == .stacked, alpha: forwardButton.isEnabled ? shown : shown * 0.3)
        show(spacesButton, showsSwitcherControls)
        show(settingsButton, showsSwitcherControls)
        glass.address.contentView.alpha = isRow ? 1 : 0
        loadingLine.frame = CGRect(
            x: 0, y: address.height - BrowserMobileLoadingLine.glowAbove - 1.5, width: address.width,
            height: BrowserMobileLoadingLine.glowAbove + BrowserMobileLoadingLine.glowBelow,
        )
    }

    private func nameStrip() {
        accessibilityLabel = isCollapsed ? String(mobile: "Show Toolbar") : nil
    }

    private func applyTheme() {
        for button in (roundButtons as [UIView]) + [plusCapsule] {
            // On glass the controls are bare glyphs.
            button.backgroundColor = style.isFloating ? .clear : BrowserMobileBackdrop.buttonFill
            button.layer.borderWidth = style.isFloating ? 0 : 1 / 3
            button.layer.borderColor = BrowserMobileBackdrop.buttonBorder
                .resolvedColor(with: background.contentView.traitCollection)
                .cgColor
            button.tintColor = style.isFloating ? .label : BrowserMobileBackdrop.glyph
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
    /// Smaller cards in the floating bar.
    var cardScale: CGFloat = 1 {
        didSet { if cardScale != oldValue { setNeedsLayout() } }
    }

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
            card.center = CGPoint(x: center.x + offset.x * cardScale, y: center.y + offset.y * cardScale)
            card.transform = CGAffineTransform(rotationAngle: angle).scaledBy(x: cardScale, y: cardScale)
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
        let scale = cardScale
        back.center = CGPoint(x: center.x + Self.frontOffset.x * scale, y: center.y + Self.frontOffset.y * scale)
        back.transform = CGAffineTransform(rotationAngle: Self.frontAngle).scaledBy(x: scale, y: scale)
        // The cut-out fits only the resting cards.
        back.layer.mask = nil
        // Starting at the spring's own pace (velocity = 2π / duration), the
        // card closes the gap at a steady 1 − e^(−22t) with no slow start.
        UIView.browserSpring(
            springDuration: 0.285, bounce: 0, initialSpringVelocity: 22, delay: 1 / 60,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            self.back.center = CGPoint(x: center.x + Self.backOffset.x * scale, y: center.y + Self.backOffset.y * scale)
            self.back.transform = CGAffineTransform(rotationAngle: Self.backAngle).scaledBy(x: scale, y: scale)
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
            .scaledBy(x: cardScale, y: cardScale)
            .translatedBy(x: -size.width / 2, y: -size.height / 2)
        let toBack = CGAffineTransform(translationX: size.width / 2, y: size.height / 2)
            .scaledBy(x: 1 / cardScale, y: 1 / cardScale)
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
