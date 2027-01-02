// BrowserMobilePhoneBarView.swift

import UIKit

// MARK: - BrowserMobilePhoneBarView

/// The phone's bottom bar: the tab stack on the left, New Tab in the middle,
/// the page menu on the right. Scrolling down shrinks it to a strip over the
/// home indicator. Over the tab switcher the same bar shows Spaces and
/// Settings in place of the tab stack and the page menu.
final class BrowserMobilePhoneBarView: UIView {
    /// What a panel grows out of in the floating bar: the address's capsule, or New Tab's circle.
    enum PanelSource { case address, newTab }

    // MARK: Internal

    static let controlHeight: CGFloat = 40
    static let roundButtonSide: CGFloat = 34
    static let plusWidth: CGFloat = 76
    static let controlTopInset: CGFloat = 12
    /// From the end of the address's capsule to the middle of the button there.
    static let endInset: CGFloat = 24

    override var isHidden: Bool {
        didSet { showEdgeBlur() }
    }

    override var alpha: CGFloat {
        didSet { placeEdgeBlur() }
    }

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
    /// Under the floating buttons and whatever goes back into them, so it stands in the view the bar is in.
    let edgeBlur = BrowserMobileEdgeBlur()

    /// Docked to the screen's edge, or floating.
    var style = BrowserMobileBarStyle.docked {
        didSet { if style != oldValue { applyStyle() } }
    }

    /// The page is blurred under the docked bar and around the floating one.
    var blursPage = BrowserMobileBarBlur.isOn() {
        didSet { if blursPage != oldValue { showEdgeBlur() } }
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
            edgeBlur.isDark = isDark
            background.overrideUserInterfaceStyle = isDark ? .dark : .light
            applyTheme()
        }
    }

    var panelSource = PanelSource.address

    /// A finger comes down on the bar; a panel still closing over it gives way first.
    var onTouch: (() -> Void)?

    /// Off over the card stack, whose backdrop needs none, as the docked bar's material is.
    private var blursEdge = true
    private var collapse: CGFloat = 0
    /// A panel stands in for the piece of glass it grew out of, and covers the others.
    private var isSourceCovered = false
    private var sideCover: CGFloat = 0
    /// A closing panel's glass still stands in for the source's, under its controls, which show already.
    private var isGlassLent = false
    /// How far from its place the covered plus or name is, while it comes down with a closing panel's own.
    private var rideOffset = CGPoint.zero
    /// How many times wider than the bar's the closing panel's capsule is, if it has what is beside its own.
    private var rideSpread: CGFloat?
    /// The controls stand inside the glass, which moves and lights up under a finger with all it holds. They get in as
    /// a finger comes down on the bar at rest, and out before a panel, the switcher or scrolling takes them apart.
    private var isSeated = false
    /// How far a swipe past the last tab has pulled New Tab out of its place.
    private var pull: CGFloat = 0
    /// Clips the load line to the address's capsule.
    private let lineClip = UIView()
    /// The plus that stays behind and fades as New Tab changes places without travelling.
    private let plusEcho = UIImageView(image: UIImage(
        systemName: "plus", withConfiguration: UIImage.SymbolConfiguration(pointSize: 20, weight: .semibold),
    ))

    /// Spaces and Settings in the floating bar: inside the glass, so they go along as a sheet grows out of it. The
    /// buttons over it are bare.
    private lazy var glassGlyphs = [spacesButton, settingsButton].map { UIImageView(image: $0.image(for: .normal)) }

    /// The floating bar shows the page's address, with New Tab beside it, in the capsule the panels grow out of.
    var showsAddress: Bool { style == .address && !showsSwitcherControls }

    /// Pulled out of the capsule's end, New Tab pushes the name out at the other one.
    var pushedName: CGFloat { -pull * 0.625 }

    /// How far New Tab is from the middle of the capsule a panel grows out of.
    var plusShift: CGFloat {
        showsAddress && panelSource == .newTab ? plusPlace(in: panelFrame).x - panelFrame.midX : 0
    }

    /// The controls beside New Tab that show now: the tab stack and the page
    /// menu, or Spaces and Settings.
    var sideControls: [UIControl] {
        showsSwitcherControls ? [spacesButton, settingsButton] : [tabStack, moreButton]
    }

    /// The panel starts as the address itself.
    var panelShowsAddress: Bool { showsAddress && panelSource == .address }

    /// What the capsule a panel grows out of holds beside what the panel starts as. A pull has pushed it all out.
    var besidePanel: [BrowserMobileCapsuleGlyph] {
        guard showsAddress, pull == 0 else { return [] }
        let reload = BrowserMobileCapsuleGlyph(image: reloadButton.image(for: .normal), shift: reloadShift)
        guard panelSource == .address else { return [reload] }
        return [reload, BrowserMobileCapsuleGlyph(image: plusEcho.image, shift: -reloadShift)]
    }

    /// What the panel grows out of, in the bar's coordinates.
    var panelFrame: CGRect {
        style.isFloating ? floatingLayout.pulled(pull) : bounds
    }

    /// Where New Tab begins and where it goes as it is pulled all the way out.
    var pullTravel: CGFloat {
        let layout = floatingLayout
        // From the capsule's end it gets to the middle as letting go starts to open search.
        if showsAddress {
            return max(
                layout.address.width / 2 - Self.endInset,
                BrowserMobilePhoneViewController.pullReach(width: bounds.width),
            )
        }
        return layout.address.minX - layout.pulled(1).minX
    }

    // MARK: Private

    private var roundButtons: [UIButton] { [moreButton, spacesButton, settingsButton] }

    // MARK: Floating

    private var floatingLayout: BrowserMobileFloatingBarLayout {
        BrowserMobileFloatingBarLayout(
            size: bounds.size, insets: sideInsets ?? (safeAreaInsets.left, safeAreaInsets.right),
            safeBottom: safeBottom, centersPlus: !showsAddress,
        )
    }

    /// The bar with an address shrinks into a pill as the page scrolls; the buttons slide away as the docked bar does.
    private var shrink: CGFloat { style == .address ? collapse : 0 }

    /// How far below its place in the sliding bar the buttons' glass is. Liquid Glass barely fades and is gone at once
    /// with no alpha left, so it has to be off the screen by then, over the strip the bar stops at too.
    private var glassSink: CGFloat {
        style == .floating && !vanishes ? Self.height(safeBottom: safeBottom, collapsed: true) * collapse : 0
    }

    private var pieces: [BrowserMobileFloatingGlass.Piece] { [glass.leading, glass.trailing, glass.address] }

    /// The controls over the glass, back to front.
    private var glassControls: [UIView] {
        [addressButton, reloadButton, tabStack, plusButton, moreButton, spacesButton, settingsButton]
    }

    /// How far Reload is from the middle of the address's capsule; New Tab is as far on the other side.
    private var reloadShift: CGFloat { Self.endInset - panelFrame.width / 2 }

    override init(frame: CGRect) {
        super.init(frame: frame)
        background.isSolid = !blursPage
        accessibilityIdentifier = "browser.phoneBar"
        clipsToBounds = false
        showEdgeBlur()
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
        attachPress(to: plusButton, scale: 0.95, duration: 0.1)
        for button in roundButtons { attachPress(to: button, scale: 0.92, duration: 0.1) }
        attachPress(to: tabStack, scale: 0.85, duration: 0.3)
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

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        // Every touch in the window asks here. One on the page is about to scroll it, and would pay a frame for this.
        if event?.type == .touches, self.point(inside: point, with: event) {
            onTouch?()
            seat()
        }
        guard isSeated, isUserInteractionEnabled, alpha > 0.01, self.point(inside: point, with: event) else {
            return super.hitTest(point, with: event)
        }
        let piece = pieces.min { distance(from: point, to: $0) < distance(from: point, to: $1) }
        guard let piece else { return nil }
        // Between the buttons it is on the bar itself, which swipes.
        guard distance(from: point, to: piece) <= 4 else { return self }
        // A finger just beside the glass is on it.
        let inside = piece.bounds.insetBy(dx: 1, dy: 1)
        let local = convert(point, to: piece)
        return piece.hitTest(
            CGPoint(
                x: min(max(local.x, inside.minX), inside.maxX), y: min(max(local.y, inside.minY), inside.maxY),
            ),
            with: event,
        )
    }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        setNeedsLayout()
    }

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        // Between the pieces of glass a finger is on the page. The buttons, wide apart over the blur, have the whole
        // width as the docked bar does, its strip too.
        if style == .address {
            let reach: CGFloat = isCollapsed ? 12 : 4
            return [glass.leading, glass.trailing, glass.address].contains {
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
        let changes = shows != showsSwitcherControls
        if changes { unseat() }
        showsSwitcherControls = shows
        blursEdge = showsMaterial ?? !shows
        placeEdgeBlur()
        guard !style.isFloating else {
            if changes {
                if style == .address { leavePlusBehind() }
                if UIView.inheritedAnimationDuration > 0 { swapContents(forSwitcher: shows) }
            }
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
        if progress != 0 { unseat() }
        collapse = progress
        guard !style.isFloating else {
            layoutFloating()
            return
        }
        // Spaces and Settings are in the side controls' places on the home screen.
        for view in [plusButton] + (showsSwitcherControls ? [] : [tabStack, moreButton]) as [UIView] {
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

    /// What stands on the glass comes back over a closing panel's, which is the bar's own glass until it lands.
    func restoreSource() {
        unseat()
        isSourceCovered = false
        isGlassLent = true
        showFloating()
    }

    /// The controls come back after a panel stood in for them.
    func restoreControls() {
        endPull()
        isGlassLent = false
        isSourceCovered = false
        sideCover = 0
        guard !style.isFloating else {
            showFloating()
            return
        }
        sideControls.forEach { $0.alpha = 1 }
        plusButton.alpha = 1
    }

    /// The controls leave for a panel that stands in for them. Under a finger the floating bar's sides go with it, by
    /// `coverSides`.
    func hideControls(duration: TimeInterval, followsFinger: Bool = false) {
        guard style.isFloating else {
            plusButton.alpha = 0
            let controls = sideControls
            UIView.animate(withDuration: duration, delay: 0, options: [.allowUserInteraction, .beginFromCurrentState]) {
                controls.forEach { $0.alpha = 0 }
            }
            return
        }
        unseat()
        // The piece the panel grows out of turns into it at once; the panel spreads over the others as they fade.
        isSourceCovered = true
        isGlassLent = false
        UIView.performWithoutAnimation { layoutFloating() }
        guard !followsFinger else { return }
        sideCover = 1
        UIView.animate(
            withDuration: duration * 1.6,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            self.layoutFloating()
        }
    }

    /// The pieces beside the one a closing panel goes back into show again before it gets there.
    func restoreSides() {
        guard style.isFloating else { return }
        sideCover = 0
        showFloating()
    }

    /// How far a panel on its way up has taken the pieces beside its own, 0 to 1.
    func coverSides(_ share: CGFloat) {
        guard style.isFloating, isSourceCovered else { return }
        sideCover = min(max(share, 0), 1)
        showFloating()
    }

    /// Puts the covered plus or name where the closing panel's own is, at `point` in the bar. `land()`, called in the
    /// panel's animation, takes it home at the same pace, so as the two crossfade they look like one. What is beside it
    /// goes along where the panel has that too, in a capsule `spread` times wider than the bar's.
    func ride(from point: CGPoint, spread: CGFloat? = nil) {
        guard style.isFloating else { return }
        unseat()
        rideSpread = spread
        rideOffset = CGPoint(x: point.x - panelFrame.midX - plusShift, y: point.y - panelFrame.midY)
        UIView.performWithoutAnimation { placeFloating() }
    }

    func land() {
        guard style.isFloating else { return }
        rideOffset = .zero
        rideSpread = nil
        placeFloating()
    }

    /// Where a panel's field starts, in the panel laid out over the whole width.
    func panelCapsule(width: CGFloat) -> CGRect {
        guard style.isFloating else { return Self.capsuleFrame(width: width) }
        return panelFrame.offsetBy(dx: 0, dy: -panelFrame.minY)
    }

    /// The page's address and what its buttons can do.
    func updateAddress(_ title: String, isInsecure: Bool, isLoading: Bool) {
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
        if style.isFloating { layoutFloating() }
    }

    /// Moves the name with a swipe between tabs; the buttons inside its capsule leave its way.
    func slideAddress(_ share: CGFloat, neighbor: String? = nil) {
        guard style.isFloating else { return }
        addressButton.setSlide(share, neighbor: neighbor)
        layoutFloating()
    }

    /// A swipe past the last tab pulls New Tab out toward the other side, `share` of the way there.
    func pullPlus(_ share: CGFloat) {
        guard style.isFloating, share != pull else { return }
        unseat()
        pull = min(max(share, 0), 1)
        layoutFloating()
    }

    /// The panel the pulled New Tab turned into covers the bar, which stands as ever under it.
    func endPull() {
        guard pull != 0 else { return }
        UIView.performWithoutAnimation {
            pull = 0
            slideAddress(0)
        }
    }

    /// Stands the controls over the glass again, where they move and fade apart from it.
    func unseat() {
        guard isSeated else { return }
        isSeated = false
        move { _ in background.contentView }
    }

    /// The middle of a control in the bar, inside the glass or over it.
    func middle(of control: UIView) -> CGPoint {
        let frame = frame(of: control)
        return CGPoint(x: frame.midX, y: frame.midY)
    }

    /// Where a control stands in the bar, inside the glass or over it.
    func frame(of control: UIView) -> CGRect {
        let origin = isSeated ? origin(of: piece(of: control)) : .zero
        return control.frame.offsetBy(dx: origin.x, dy: origin.y)
    }

    /// The controls get into the glass, each where it stands.
    func seat() {
        guard style.isFloating, !isSeated, collapse == 0, pull == 0, rideOffset == .zero,
              !isSourceCovered, sideCover == 0, !isGlassLent else { return }
        // Not while the glass is on its way.
        let stands = pieces.allSatisfy { piece in
            guard let shown = piece.layer.presentation() else { return true }
            return abs(shown.bounds.width - piece.bounds.width) < 1 && abs(shown.position.x - piece.center.x) < 1
        }
        guard stands else { return }
        isSeated = true
        move { piece(of: $0).contentView }
    }

    /// The floating buttons' load line lies on the screen's bottom edge, however far down the bar has slid.
    func placeEdgeLine() {
        guard style == .floating else { return }
        let bottom = (superview?.bounds.height ?? frame.maxY) - frame.minY
        loadingLine.frame = CGRect(
            x: 0, y: bottom - BrowserMobileLoadingLine.glowAbove - BrowserMobileLoadingLine.thickness / 2,
            width: bounds.width, height: BrowserMobileLoadingLine.glowAbove + BrowserMobileLoadingLine.glowBelow,
        )
    }

    /// Under the bar where it stands now. The blur keeps its size and sinks below the screen's edge as scrolling takes
    /// the bar down: with the row, with the address's glass, which shrinks in a bar that stays, and wholly with a bar
    /// that vanishes.
    func layoutEdgeBlur() {
        let reach = BrowserMobileEdgeBlur.reach
        let left = vanishes ? 0 : BrowserMobileFloatingBarLayout.collapsedHeight(safeBottom: safeBottom)
        let sink = (style == .address ? bounds.height - left : 0) + (vanishes ? reach : 0)
        edgeBlur.frame = CGRect(
            x: frame.minX, y: frame.minY - reach + sink * collapse, width: frame.width, height: frame.height + reach,
        )
    }

    private func configureFloatingControls() {
        reloadButton.setImage(Self.floatingSymbol("arrow.clockwise"), for: .normal)
        reloadButton.accessibilityLabel = String(mobile: "Reload")
        reloadButton.accessibilityIdentifier = "browser.bar.reload"
        reloadButton.tintColor = .label
        attachPress(to: reloadButton, scale: 0.88, duration: 0.1)
        BrowserMobilePressFeedback.attach(to: addressButton, duration: 0.1) { _ in }
        addressButton.menuPreview = { [weak self] in self?.glass.address }
        lineClip.isUserInteractionEnabled = false
        lineClip.clipsToBounds = true
        lineClip.layer.cornerCurve = .continuous
        glass.address.contentView.addSubview(lineClip)
        plusEcho.alpha = 0
        plusEcho.tintColor = .label
        background.contentView.addSubview(plusEcho)
        for (glyph, piece) in zip(glassGlyphs, [glass.leading, glass.trailing]) {
            glyph.tintColor = .label
            glyph.alpha = 0
            glyph.center = CGPoint(x: piece.contentView.bounds.midX, y: piece.contentView.bounds.midY)
            glyph.autoresizingMask = [
                .flexibleLeftMargin, .flexibleRightMargin, .flexibleTopMargin, .flexibleBottomMargin,
            ]
            piece.contentView.addSubview(glyph)
        }
        for view in [addressButton, reloadButton] as [UIView] {
            view.isHidden = true
            background.contentView.addSubview(view)
        }
        for control in [addressButton, reloadButton, tabStack, plusButton] as [UIControl] + roundButtons {
            control.addAction(UIAction { [weak self, weak control] _ in
                control.map { self?.pressGlass(under: $0, true) }
            }, for: [.touchDown, .touchDragEnter])
            control.addAction(UIAction { [weak self, weak control] _ in
                control.map { self?.pressGlass(under: $0, false) }
            }, for: [.touchUpInside, .touchUpOutside, .touchCancel, .touchDragExit])
        }
    }

    /// On the docked bar a pressed control shrinks. On the floating one its glass swells instead, and takes it along.
    private func attachPress(to control: UIControl, scale: CGFloat, duration: TimeInterval) {
        BrowserMobilePressFeedback.attach(to: control, duration: duration) { [weak self, weak control] pressed in
            let shrinks = pressed && self?.style.isFloating == false
            control?.transform = shrinks ? CGAffineTransform(scaleX: scale, y: scale) : .identity
        }
    }

    private func pressGlass(under control: UIControl, _ pressed: Bool) {
        guard style.isFloating, let piece = pieces.first(where: { control.isDescendant(of: $0) }) else { return }
        glass.press(piece, pressed)
    }

    private func distance(from point: CGPoint, to piece: UIView) -> CGFloat {
        max(abs(point.x - piece.center.x) - piece.bounds.width / 2, 0)
    }

    /// The piece of glass `control` belongs to.
    private func piece(of control: UIView) -> BrowserMobileFloatingGlass.Piece {
        switch control {
        case spacesButton, tabStack: glass.leading
        case moreButton, settingsButton: glass.trailing
        default: glass.address
        }
    }

    private func move(to parent: (UIView) -> UIView) {
        UIView.performWithoutAnimation {
            for control in glassControls {
                let parent = parent(control)
                let origin = isSeated ? self.origin(of: piece(of: control)) : .zero
                let old = isSeated ? .zero : self.origin(of: piece(of: control))
                let center = control.center
                parent.addSubview(control)
                control.center = CGPoint(x: center.x + old.x - origin.x, y: center.y + old.y - origin.y)
            }
        }
    }

    /// Where a piece begins at rest, whatever a finger does to it.
    private func origin(of piece: UIView) -> CGPoint {
        CGPoint(x: piece.center.x - piece.bounds.width / 2, y: piece.center.y - piece.bounds.height / 2)
    }

    private func applyStyle() {
        unseat()
        let floats = style.isFloating
        glass.isHidden = !floats
        background.showsMaterial = !floats
        background.showsTopHairline = !floats
        tabStack.cardScale = floats ? 0.78 : 1
        insecureBadge.alpha = style == .address ? 0 : 1
        addressButton.isHidden = style != .address
        reloadButton.isHidden = style != .address
        showEdgeBlur()
        for (button, glyph) in zip([spacesButton, settingsButton], glassGlyphs) {
            button.setImage(floats ? nil : glyph.image, for: .normal)
        }
        if floats {
            pull = 0
            if plusCapsule.superview === plusButton { restoreCapsule() }
            // New Tab's capsule is too short for the line: without an address it runs along the screen's edge.
            if style == .address { lineClip.addSubview(loadingLine) } else { addSubview(loadingLine) }
        } else {
            addSubview(loadingLine)
            // The circle had it in its middle, which is not the capsule's.
            if plusCapsule.superview === plusButton { restoreCapsule() }
            setShowsSwitcherControls(showsSwitcherControls)
            setCollapseProgress(collapse)
        }
        applyTheme()
        setNeedsLayout()
        layoutIfNeeded()
    }

    private func layoutFloating() {
        placeFloating()
        showFloating()
    }

    /// New Tab stands in its new place at once, unseen, and a copy of its plus stays where it was; `showFloating`
    /// then fades one in and the other out.
    private func leavePlusBehind() {
        guard bounds.width > 0 else { return }
        UIView.performWithoutAnimation {
            plusEcho.center = plusButton.center
            plusEcho.alpha = plusButton.alpha
            plusButton.alpha = 0
            placePlus()
        }
    }

    /// What leaves the glass is gone before what comes gets to its place. The fades are the layers' own: inside a
    /// property animator, which opens the grid, UIKit stretches a shorter animation over the whole of it.
    private func swapContents(forSwitcher shows: Bool) {
        let ofPage: [UIView] = style == .address ? [addressButton, moreButton, reloadButton] : [moreButton]
        for view in (shows ? ofPage + [tabStack] : glassGlyphs) + [plusEcho] {
            let opacity = view.layer.presentation()?.opacity ?? view.layer.opacity
            UIView.performWithoutAnimation { view.alpha = 0 }
            fade(view, from: opacity, to: 0, duration: 0.07)
        }
        guard !shows else { return }
        for view in ofPage {
            UIView.performWithoutAnimation { view.alpha = 1 }
            fade(view, from: 0, to: 1, duration: 0.14, delay: 0.06)
        }
    }

    private func fade(_ view: UIView, from: Float, to: Float, duration: TimeInterval, delay: TimeInterval = 0) {
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = from
        fade.toValue = to
        fade.duration = duration
        fade.beginTime = view.layer.convertTime(CACurrentMediaTime(), from: nil) + delay
        fade.fillMode = .backwards
        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
        view.layer.add(fade, forKey: "contents")
    }

    /// What scrolling shrinks the bar into, or the place under the screen's edge it leaves for.
    private func pill(in layout: BrowserMobileFloatingBarLayout) -> CGRect {
        var pill = layout.mini(titleWidth: addressButton.shrunkWidth)
        if vanishes { pill.origin.y = bounds.height + 20 }
        return pill
    }

    private func placePlus() {
        let layout = floatingLayout
        let place = BrowserMobileFloatingBarLayout.mix(layout.pulled(pull), pill(in: layout), shrink)
            .offsetBy(dx: 0, dy: glassSink)
        plusButton.bounds.size = showsAddress
            ? CGSize(width: BrowserMobileFloatingBarLayout.side, height: BrowserMobileFloatingBarLayout.side)
            : CGSize(width: Self.plusWidth, height: Self.controlHeight)
        if plusCapsule.superview === plusButton {
            plusCapsule.center = CGPoint(x: plusButton.bounds.midX, y: plusButton.bounds.midY)
        }
        stand(plusButton, at: showsAddress ? plusPlace(in: place) : CGPoint(x: place.midX, y: place.midY))
        let offset = panelShowsAddress ? besideOffset(shift: -reloadShift) : rideOffset
        plusButton.center.x += offset.x
        plusButton.center.y += offset.y
    }

    /// How far what stands `shift` from the capsule's middle is from home as a closing panel brings it there.
    private func besideOffset(shift: CGFloat) -> CGPoint {
        guard let rideSpread else { return .zero }
        return CGPoint(x: rideOffset.x + (shift - plusShift) * (rideSpread - 1), y: rideOffset.y)
    }

    /// New Tab at the end of the address's capsule, or on its way to the middle under a finger.
    private func plusPlace(in capsule: CGRect) -> CGPoint {
        let end = capsule.maxX - Self.endInset
        return CGPoint(x: end + (capsule.midX - end) * pull, y: capsule.midY)
    }

    private func placeFloating() {
        guard bounds.width > 0 else { return }
        typealias Layout = BrowserMobileFloatingBarLayout
        let layout = floatingLayout
        let share = shrink
        let mini = pill(in: layout)
        // The side pieces run into the address and melt away inside it.
        let core = CGRect(x: mini.midX - 12, y: mini.midY - 12, width: 24, height: 24)
        let address = Layout.mix(layout.pulled(pull), mini, share).offsetBy(dx: 0, dy: glassSink)
        let leading = Layout.mix(layout.leading, core, share).offsetBy(dx: 0, dy: glassSink)
        let trailing = Layout.mix(layout.trailing, core, share).offsetBy(dx: 0, dy: glassSink)
        glass.address.place(address)
        glass.leading.place(leading)
        glass.trailing.place(trailing)
        lineClip.frame = CGRect(origin: .zero, size: address.size)
        lineClip.layer.cornerRadius = address.height / 2

        // Without an address in the bar there is no name to lay out in every frame of a scroll.
        if style == .address {
            // Beside New Tab the name comes down with it.
            let nameOffset = panelShowsAddress ? rideOffset : CGPoint(x: 0, y: showsAddress ? rideOffset.y : 0)
            // The page's own width over the switcher too: the name fades out whole as its capsule narrows.
            var page = layout
            page.centersPlus = false
            addressButton.openWidth = page.address.width
            addressButton.shrink = share
            addressButton.bounds = CGRect(origin: .zero, size: address.size)
            stand(addressButton, at: CGPoint(x: address.midX + nameOffset.x, y: address.midY + nameOffset.y))
            addressButton.setNeedsLayout()
            addressButton.layoutIfNeeded()
        }

        reloadButton.bounds.size = CGSize(width: Layout.side, height: Layout.side)
        for button in roundButtons { button.bounds.size = CGSize(
            width: Self.roundButtonSide,
            height: Self.roundButtonSide,
        ) }
        tabStack.bounds.size = CGSize(width: 56, height: Layout.side)
        func middle(_ rect: CGRect) -> CGPoint { CGPoint(x: rect.midX, y: rect.midY) }
        stand(tabStack, at: middle(leading))
        stand(spacesButton, at: middle(leading))
        stand(settingsButton, at: middle(trailing))
        placePlus()
        stand(moreButton, at: middle(trailing))
        let reloadOffset = besideOffset(shift: reloadShift)
        stand(reloadButton, at: CGPoint(
            x: address.minX + Self.endInset + reloadOffset.x, y: address.midY + reloadOffset.y,
        ))
        guard style == .address else { return placeEdgeLine() }
        loadingLine.frame = CGRect(
            x: 0, y: address.height - BrowserMobileLoadingLine.glowAbove - 1.5, width: address.width,
            height: BrowserMobileLoadingLine.glowAbove + BrowserMobileLoadingLine.glowBelow,
        )
    }

    /// `center` is in the bar.
    private func stand(_ control: UIView, at center: CGPoint) {
        let origin = isSeated ? origin(of: piece(of: control)) : .zero
        control.center = CGPoint(x: center.x - origin.x, y: center.y - origin.y)
    }

    /// What of the floating bar shows. It moves nothing, so a panel's crossfade leaves the ride home alone.
    private func showFloating() {
        /// UIKit goes through all a view holds each time, and the bar comes here in every frame a scroll moves it.
        func fade(_ view: UIView, to alpha: CGFloat) {
            if view.alpha != alpha { view.alpha = alpha }
        }
        let isPage = !showsSwitcherControls
        let slidesAway = style == .floating
        let glassShown = slidesAway ? 1 - collapse : 1
        let sidesShown = 1 - sideCover
        let sourceShown: CGFloat = isSourceCovered ? 0 : 1
        fade(glass.address, to: isGlassLent ? 0 : sourceShown * glassShown)
        fade(glass.trailing, to: sidesShown * glassShown)
        fade(glass.leading, to: sidesShown * glassShown)
        // The controls are gone by the middle of the way; the name stays to the end.
        let shown = slidesAway ? glassShown : 1 - min(collapse * 2.6, 1)
        func show(_ view: UIView, _ visible: Bool, alpha: CGFloat) {
            fade(view, to: visible ? alpha : 0)
            view.isUserInteractionEnabled = visible && collapse < 0.5 && !isSourceCovered
        }
        // The buttons in the address's capsule leave the way of a name a swipe moves.
        let aside = max(1 - abs(addressButton.slide) * 8, 0)
        show(addressButton, showsAddress, alpha: sourceShown)
        show(moreButton, isPage, alpha: shown * sidesShown)
        show(reloadButton, showsAddress, alpha: shown * aside * sourceShown)
        // It leaves the way of a name that goes to another tab's, and pushes the last one's itself.
        show(plusButton, true, alpha: shown * sourceShown * (showsAddress && pull == 0 ? aside : 1))
        show(tabStack, isPage, alpha: shown * sidesShown)
        show(spacesButton, !isPage, alpha: shown * sidesShown)
        show(settingsButton, !isPage, alpha: shown * sidesShown)
        for glyph in glassGlyphs { fade(glyph, to: isPage ? 0 : shown) }
        fade(plusEcho, to: 0)
        fade(lineClip, to: isPage ? 1 : 0)
    }

    private func placeEdgeBlur() {
        edgeBlur.share = blursEdge ? alpha : 0
    }

    private func showEdgeBlur() {
        background.isSolid = !blursPage
        let hides = isHidden || !style.isFloating || !blursPage
        if edgeBlur.isHidden != hides { edgeBlur.isHidden = hides }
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
