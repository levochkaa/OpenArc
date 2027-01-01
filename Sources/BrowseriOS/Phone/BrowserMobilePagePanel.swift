// BrowserMobilePagePanel.swift

import UIKit

// MARK: - BrowserMobileAddressRow

/// The page menu's address row: its capsule in the panel, and the name it shows with the name's middle.
struct BrowserMobileAddressRow {
    let frame: CGRect
    let name: String
    let nameMidX: CGFloat
}

// MARK: - BrowserMobilePagePanel

/// The page menu that grows out of the bar: address row with navigation,
/// tiles for page actions, Summarize, the cards that open in place (Display
/// Options, Site Settings and Extensions), and Downloads. The address row starts as
/// the bar's New Tab capsule and widens as the panel rises; the rest scrolls
/// on a screen too short for it.
final class BrowserMobilePagePanel: UIView {
    // MARK: Internal

    struct Tile {
        let title: String
        let symbol: String
        let identifier: String
        let isEnabled: Bool
        /// Shown on a tap instead of running `action`.
        var menu: UIMenu?
        let action: () -> Void
    }

    /// What Display Options show for the current page; nil for a page they
    /// do not apply to.
    struct DisplayOptions {
        let zoomPercent: Int
        let canZoomOut: Bool
        let canZoomIn: Bool
        let prefersDesktop: Bool
        var canTranslate = true
        var isTranslated = false
        /// A file has no other version of itself to ask for.
        var canRequestSite = true
    }

    /// A choice for the page's site.
    struct Switch {
        let title: String
        let symbol: String
        let identifier: String
        let isOn: Bool
        var isEnabled = true
        /// Stands in the Blocking card, not among the Display Options.
        var isBlocking = false
        let action: (Bool) -> Void
    }

    /// An extension's button for the page.
    struct ExtensionAction {
        let title: String
        let image: UIImage?
        let badge: String
        let identifier: String
        let isEnabled: Bool
        let action: () -> Void
    }

    static let margin: CGFloat = 16
    /// The widest the rows get: on a wide screen (landscape, an open iPhone
    /// Duo) they stay a centered column.
    static let maxContentWidth: CGFloat = 601
    static let topInset: CGFloat = 16
    static let rowHeight: CGFloat = 48
    static let tileSide: CGFloat = 80
    /// Rows inside an open card.
    static let optionHeight: CGFloat = 49
    static let groupSpacing: CGFloat = 8

    private static let tileActionIdentifier = UIAction.Identifier("browser.pagePanel.tileAction")

    /// Where the scrolling part begins. What is in it is measured from there.
    private static let bodyTop = topInset + rowHeight + 8
    private static let tileTop: CGFloat = 8
    private static let tileLabelTop = tileTop + tileSide + 6
    private static let tileLabelHeight: CGFloat = 18
    private static let summaryTop = tileLabelTop + tileLabelHeight + groupSpacing

    var onBack: (() -> Void)?
    var onForward: (() -> Void)?
    var onAddress: (() -> Void)?
    var onCopy: (() -> Void)?
    var onReload: (() -> Void)?
    var onZoomOut: (() -> Void)?
    var onZoomIn: (() -> Void)?
    var onToggleDesktop: (() -> Void)?
    var onSummarize: (() -> Void)?
    var onTranslate: (() -> Void)?
    var onAppSettings: (() -> Void)?
    var onManageExtensions: (() -> Void)?
    var onDownloads: (() -> Void)?
    /// A card opened or closed; the owner resizes the panel to
    /// `contentHeight(width:)` inside the animation it is given.
    var onContentHeightChange: ((_ animations: @escaping () -> Void) -> Void)?

    /// The home indicator's strip under the last card.
    var bottomInset: CGFloat = 0 { didSet { setNeedsLayout() } }

    // MARK: Private

    private weak var sourceBar: BrowserMobilePhoneBarView?
    private var addressExpanded = false
    /// Where the row goes as it turns into the search field.
    private var fieldFrame: CGRect?
    private let addressContent = UIView()
    /// Everything under the address row.
    private let body = BrowserMobilePagePanelScrollView()
    private var backButton = UIButton()
    private var forwardButton = UIButton()
    private let hostButton = UIButton(type: .system)
    /// The address as the row shows it: an http page's gray "Not Secure -"
    /// and the host, which loses its start under a fade when it is too long,
    /// as its end names who owns the site. An address without a host loses its end.
    private let addressText = UIView()
    private let insecureLabel = UILabel()
    private let hostName = BrowserMobileSiteName()
    private var copyButton = UIButton()
    private var reloadButton = UIButton()
    private var tiles = [UIButton]()

    private var tileLabels = [UILabel]()
    /// The light each tile takes on while pressed.
    private var tileHighlights = [UIView]()

    private let displayGroup = BrowserMobilePagePanelGroup()
    private let zoomRow = BrowserMobilePagePanelRow()
    private let zoomStepper = UIView()
    private let zoomOutButton = UIButton(type: .system)
    private let zoomInButton = UIButton(type: .system)
    private let zoomDivider = UIView()
    private let desktopRow = BrowserMobilePagePanelRow()
    private let translateRow = BrowserMobilePagePanelRow()
    private let summaryCard = UIView()
    private let summaryRow = BrowserMobilePagePanelRow()
    /// The browser's own, not the page's: the menu's last card, on for any page.
    private let appCard = UIView()
    private let downloadsRow = BrowserMobilePagePanelRow()
    private let appSettingsRow = BrowserMobilePagePanelRow()
    private let appSeparator = UIView()
    private let blockingGroup = BrowserMobilePagePanelGroup()
    private var blockingRows = [BrowserMobilePagePanelRow]()
    /// The site's choices among the Display Options.
    private var siteRows = [BrowserMobilePagePanelRow]()
    private let extensionsGroup = BrowserMobilePagePanelGroup()
    private var extensionRows = [BrowserMobilePagePanelRow]()
    private let noExtensionsRow = BrowserMobilePagePanelRow()
    private let manageRow = BrowserMobilePagePanelRow()

    private let ownCapsule = UIView()

    var isExpanded: Bool { groups.contains(where: \.isExpanded) }

    /// The page's name, which closes with the address row.
    var collapsedGlyph: UIView { addressContent }

    /// The address row as it stands, for the search field that takes its place.
    var addressRow: BrowserMobileAddressRow? {
        guard let bar = sourceBar else { return nil }
        let row = capsule(of: bar)
        let name = hostName.convert(hostName.bounds, to: self)
        return .init(frame: row.frame, name: hostName.text, nameMidX: name.midX)
    }

    /// The cards that open in place, top to bottom.
    private var groups: [BrowserMobilePagePanelGroup] {
        allGroups.filter { !$0.isHidden }
    }

    private var allGroups: [BrowserMobilePagePanelGroup] { [displayGroup, blockingGroup, extensionsGroup] }

    /// The rows Display Options open for any page, top to bottom.
    private var optionRows: [BrowserMobilePagePanelRow] { if #available(iOS 18,*) { return [
        translateRow,
        zoomRow,
        desktopRow,
    ] }
    return [zoomRow, desktopRow]
    }

    /// How far the rows can scroll.
    private var bodyOverflow: CGFloat { max(body.contentSize.height - body.bounds.height, 0) }

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.pageMenuPanel"
        body.contentInsetAdjustmentBehavior = .never
        body.showsVerticalScrollIndicator = false
        // A row answers a finger at once and lets go when the finger scrolls.
        body.delaysContentTouches = false
        addSubview(body)
        self.backButton = rowButton("chevron.left", "Back", "browser.back") { [weak self] in self?.onBack?() }
        self.forwardButton = rowButton("chevron.right", "Forward", "browser.forward") { [weak self] in
            self?.onForward?()
        }
        self.copyButton = rowButton("link", "Copy Link", "browser.copyLink") { [weak self] in self?.onCopy?() }
        self.reloadButton = rowButton("arrow.clockwise", "Reload", "browser.reload") { [weak self] in
            self?.onReload?()
        }
        hostButton.titleLabel?.font = .systemFont(ofSize: 17, weight: .medium)
        hostButton.titleLabel?.lineBreakMode = .byTruncatingHead
        hostButton.accessibilityIdentifier = "browser.address"
        hostButton.addAction(UIAction { [weak self] _ in self?.onAddress?() }, for: .touchUpInside)
        BrowserMobilePressFeedback.attach(to: hostButton, duration: nil) { _ in }
        for view in [backButton, forwardButton, hostButton, copyButton, reloadButton] {
            addressContent.addSubview(view)
        }
        // The warning is a step smaller and lighter than the host.
        insecureLabel.font = .systemFont(ofSize: 16, weight: .regular)
        insecureLabel.textColor = .secondaryLabel
        insecureLabel.text = String(mobile: "Not Secure") + " - "
        addressText.isUserInteractionEnabled = false
        addressText.addSubview(insecureLabel)
        addressText.addSubview(hostName)
        addressContent.addSubview(addressText)
        configureDisplayOptions()
        summaryRow.configure(title: String(mobile: "Summarize"), symbol: "sparkles", identifier: "browser.summarize")
        summaryRow.addAction(UIAction { [weak self] _ in self?.onSummarize?() }, for: .touchUpInside)
        summaryCard.addSubview(summaryRow)
        downloadsRow.configure(title: String(mobile: "Downloads"), symbol: "folder", identifier: "browser.downloads")
        downloadsRow.addAction(UIAction { [weak self] _ in self?.onDownloads?() }, for: .touchUpInside)
        for view in [downloadsRow, appSettingsRow, appSeparator] { appCard.addSubview(view) }
        appSeparator.isUserInteractionEnabled = false
        appSettingsRow.configure(
            title: String(mobile: "App Settings"), symbol: "gearshape", identifier: "browser.appSettings",
        )
        appSettingsRow.addAction(UIAction { [weak self] _ in self?.onAppSettings?() }, for: .touchUpInside)
        blockingGroup.header.configure(
            title: String(mobile: "Blocking"), symbol: "checkmark.shield", identifier: "browser.blocking",
        )
        extensionsGroup.header.configure(
            title: String(mobile: "Extensions"), symbol: "puzzlepiece.extension", identifier: "browser.extensions",
        )
        noExtensionsRow.configure(
            title: String(mobile: "No Extensions"), symbol: "puzzlepiece.extension",
            identifier: "browser.extensionActions.none",
        )
        noExtensionsRow.detail = String(
            mobile: "Open an extension’s page in the Chrome Web Store or on addons.mozilla.org and tap Add to OpenArc.",
        )
        noExtensionsRow.isUserInteractionEnabled = false
        noExtensionsRow.accessibilityTraits = .staticText
        manageRow.configure(
            title: String(mobile: "Manage Extensions"), symbol: "gearshape",
            identifier: "browser.extensionActions.manage",
        )
        manageRow.addAction(UIAction { [weak self] _ in self?.onManageExtensions?() }, for: .touchUpInside)
        extensionsGroup.rows = [noExtensionsRow, manageRow]
        if #unavailable(iOS 18.4) { extensionsGroup.isHidden = true }
        for card in [summaryCard, appCard] {
            BrowserMobilePagePanelGroup.shapeCard(card)
            body.addSubview(card)
        }
        for group in allGroups {
            group.header.addAction(
                UIAction { [weak self, unowned group] _ in self?.toggle(group) }, for: .touchUpInside,
            )
            body.addSubview(group)
        }
        collapse()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let width = columnWidth(bounds.width)
        let inset = ((bounds.width - width) / 2).rounded()
        body.frame = CGRect(
            x: 0, y: Self.bodyTop, width: bounds.width, height: max(bounds.height - Self.bodyTop, 0),
        )
        body.contentSize = CGSize(width: bounds.width, height: bodyHeight(column: width) + bottomInset)
        body.isScrollEnabled = body.contentSize.height > body.bounds.height + 0.5
        if body.contentOffset.y > bodyOverflow { body.contentOffset.y = bodyOverflow }
        if let bar = sourceBar {
            let full = CGRect(x: inset, y: Self.topInset, width: width, height: Self.rowHeight)
            let row = capsule(of: bar)
            row.frame = fieldFrame ?? (addressExpanded ? full : bar.panelCapsule(width: bounds.width))
            row.layer.cornerRadius = row.bounds.height / 2
            // Clip the full row symmetrically so the host never reflows during the morph.
            addressContent.bounds = CGRect(origin: .zero, size: full.size)
            addressContent.center = CGPoint(x: row.bounds.midX, y: row.bounds.midY)
            if !bar.showsAddress { bar.plusGlyph.center = addressContent.center }
        }
        let side: CGFloat = 40
        let midY = Self.rowHeight / 2
        backButton.frame = CGRect(x: 6, y: midY - side / 2, width: side, height: side)
        forwardButton.frame = CGRect(x: 45, y: midY - side / 2, width: side, height: side)
        reloadButton.frame = CGRect(x: width - 6 - side, y: midY - side / 2, width: side, height: side)
        copyButton.frame = CGRect(x: width - 45 - side, y: midY - side / 2, width: side, height: side)
        let hostInset: CGFloat = 88
        hostButton.frame = CGRect(x: hostInset, y: 0, width: width - hostInset * 2, height: Self.rowHeight)
        layoutAddressText()
        let count = CGFloat(max(tiles.count, 1))
        let spacing = (width - Self.tileSide * count) / max(count - 1, 1)
        for (index, (tile, label)) in zip(tiles, tileLabels).enumerated() {
            let x = inset + CGFloat(index) * (Self.tileSide + spacing)
            tile.frame = CGRect(x: x, y: Self.tileTop, width: Self.tileSide, height: Self.tileSide)
            label.frame = CGRect(
                x: x - 8, y: Self.tileLabelTop, width: Self.tileSide + 16, height: Self.tileLabelHeight,
            )
        }
        summaryCard.frame = CGRect(x: inset, y: Self.summaryTop, width: width, height: Self.rowHeight)
        summaryRow.frame = summaryCard.bounds
        var y = summaryCard.frame.maxY + Self.groupSpacing
        for group in groups {
            group.frame = CGRect(x: inset, y: y, width: width, height: group.height(width: width))
            group.setNeedsLayout()
            group.layoutIfNeeded()
            y = group.frame.maxY + Self.groupSpacing
        }
        let hairline = 1 / max(traitCollection.displayScale, 1)
        appCard.frame = CGRect(x: inset, y: y, width: width, height: Self.rowHeight * 2)
        downloadsRow.frame = CGRect(x: 0, y: 0, width: width, height: Self.rowHeight)
        appSettingsRow.frame = CGRect(x: 0, y: Self.rowHeight, width: width, height: Self.rowHeight)
        appSeparator.frame = CGRect(x: 0, y: Self.rowHeight, width: width, height: hairline)
        zoomStepper.frame = CGRect(x: width - 10 - 88, y: (Self.optionHeight - 32) / 2, width: 88, height: 32)
        zoomOutButton.frame = CGRect(x: 0, y: 0, width: 44, height: 32)
        zoomInButton.frame = CGRect(x: 44, y: 0, width: 44, height: 32)
        zoomDivider.frame = CGRect(x: 44 - hairline / 2, y: 7, width: hairline, height: 18)
    }

    /// Height of the panel's content above the home indicator.
    func contentHeight(width: CGFloat) -> CGFloat {
        Self.bodyTop + bodyHeight(column: columnWidth(width))
    }

    /// Whether a drag from `point` moves the panel and does not scroll its rows.
    func dragMovesPanel(at point: CGPoint, downward: Bool) -> Bool {
        !body.isScrollEnabled || point.y < body.frame.minY || downward && body.contentOffset.y <= 0
    }

    /// The menu always opens at its smallest: every card closed, at its top. Goes before its height is measured.
    func collapse() {
        for group in groups {
            group.isExpanded = false
            group.showRows(false)
        }
        body.contentOffset = .zero
        setNeedsLayout()
    }

    /// Move only the visible capsule. The New Tab button and its recognizers stay on the bar.
    func takeCapsule(from bar: BrowserMobilePhoneBarView) {
        sourceBar = bar
        let capsule = capsule(of: bar)
        addSubview(capsule)
        capsule.isUserInteractionEnabled = true
        capsule.addSubview(addressContent)
        applyNameColor()
        setAddressExpanded(false)
    }

    func returnCapsule() {
        if fieldFrame != nil, let bar = sourceBar {
            fieldFrame = nil
            capsule(of: bar).alpha = 1
            overrideUserInterfaceStyle = .unspecified
            isUserInteractionEnabled = true
        }
        addressContent.removeFromSuperview()
        if ownCapsule.superview == nil { sourceBar?.restoreCapsule() }
        ownCapsule.removeFromSuperview()
        sourceBar = nil
    }

    func setAddressExpanded(_ expanded: Bool) {
        guard let bar = sourceBar else { return }
        addressExpanded = expanded
        // Closed, the row is the bar's own glass.
        if bar.style.isFloating {
            capsule(of: bar).backgroundColor = expanded ? BrowserMobileBackdrop.buttonFill : .clear
        }
        setNeedsLayout()
        layoutIfNeeded()
        let glyph = bar.plusGlyph
        let controls = [backButton, forwardButton, copyButton, reloadButton]
        let opacity: CGFloat = expanded ? 1 : 0
        let duration = UIView.inheritedAnimationDuration
        let hostOpacity = bar.showsAddress ? 1 : opacity
        // Beside a floating bar's address New Tab has a place of its own and keeps its plus.
        let plusOpacity = bar.showsAddress ? 1 : 1 - opacity
        guard duration > 0 else {
            glyph.alpha = plusOpacity
            addressContent.alpha = hostOpacity
            insecureLabel.alpha = bar.showsAddress ? opacity : 1
            controls.forEach { $0.alpha = opacity }
            body.alpha = opacity
            return
        }

        // The centered host and the plus take turns. Keep the outer icons hidden
        // until the capsule is wide enough to contain them.
        UIView.animateKeyframes(
            withDuration: duration,
            delay: 0,
            options: [.beginFromCurrentState, .allowUserInteraction],
        ) {
            UIView.addKeyframe(withRelativeStartTime: expanded ? 0 : 0.32, relativeDuration: expanded ? 0.30 : 0.55) {
                glyph.alpha = plusOpacity
            }
            UIView.addKeyframe(withRelativeStartTime: expanded ? 0.30 : 0, relativeDuration: expanded ? 0.52 : 0.32) {
                self.addressContent.alpha = hostOpacity
                self.insecureLabel.alpha = bar.showsAddress ? opacity : 1
            }
            UIView.addKeyframe(withRelativeStartTime: expanded ? 0.93 : 0, relativeDuration: expanded ? 0.07 : 0.06) {
                controls.forEach { $0.alpha = opacity }
            }
            guard !bar.showsAddress else { return }
            UIView.addKeyframe(withRelativeStartTime: 0, relativeDuration: expanded ? 0.56 : 0.30) {
                self.body.alpha = opacity
            }
        }
        guard bar.showsAddress else { return }
        // Out of a floating bar's address the panel starts narrower than its rows, which wait until they fit.
        UIView.animate(withDuration: expanded ? 0.18 : 0.08, delay: expanded ? 0.09 : 0, options: [
            .beginFromCurrentState, .allowUserInteraction, .overrideInheritedDuration, .overrideInheritedCurve,
        ]) {
            self.body.alpha = opacity
        }
    }

    /// The row turns into the search field at `frame`: call it inside the animation that moves the field. The name
    /// goes to `nameMidX`, its place in the whole address.
    func turnIntoField(at frame: CGRect, nameMidX: CGFloat?, nameScale: CGFloat) {
        guard sourceBar != nil else { return }
        fieldFrame = frame
        setNeedsLayout()
        layoutIfNeeded()
        let resting = hostName.convert(CGPoint(x: hostName.bounds.midX, y: 0), to: self).x
        hostName.transform = CGAffineTransform(translationX: (nameMidX ?? resting) - resting, y: 0)
            .scaledBy(x: nameScale, y: nameScale)
    }

    /// The rows are gone before search's come, and the name gives way to the same name in the field.
    func fadeIntoField() {
        guard let bar = sourceBar else { return }
        let row = capsule(of: bar)
        UIView.animate(
            withDuration: 0.1,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseOut],
        ) {
            self.body.alpha = 0
            for view in [self.backButton, self.forwardButton, self.copyButton, self.reloadButton, self.insecureLabel] {
                view.alpha = 0
            }
        }
        UIView.animate(
            withDuration: 0.12,
            delay: 0.06,
            options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseInOut],
        ) {
            row.alpha = 0
        }
    }

    /// The tile a sheet it opens grows out of.
    func tile(identifier: String) -> UIView? {
        tiles.first { $0.accessibilityIdentifier == identifier }
    }

    func update(
        host: String, isWebHost: Bool = true, isInsecure: Bool = false,
        canGoBack: Bool, canGoForward: Bool, isLoading: Bool, canCopy: Bool, canReload: Bool,
        tiles newTiles: [Tile], display: DisplayOptions?, siteSettings: [Switch]?, extensions: [ExtensionAction] = [],
    ) {
        let fill = BrowserMobileBackdrop.buttonFill
        let border = BrowserMobileBackdrop.buttonBorder.resolvedColor(with: traitCollection).cgColor
        let glyph = BrowserMobileBackdrop.glyph
        // The button keeps only the placeholder; a host is drawn by the
        // labels over it, so a long one can fade out.
        hostButton.setTitle(
            host.isEmpty ? String(mobile: "Search or enter address") : nil,
            for: .normal,
        )
        hostButton.setTitleColor(.secondaryLabel, for: .normal)
        hostButton.accessibilityLabel = host.isEmpty
            ? nil
            : (isInsecure ? String(mobile: "Not Secure") + ", " + host : host)
        addressText.isHidden = host.isEmpty
        insecureLabel.isHidden = !isInsecure
        hostName.text = host
        hostName.keepsEnd = isWebHost
        applyNameColor()
        layoutAddressText()
        backButton.isEnabled = canGoBack
        forwardButton.isEnabled = canGoForward
        copyButton.isEnabled = canCopy
        reloadButton.isEnabled = canReload
        reloadButton.setImage(symbol(isLoading ? "xmark" : "arrow.clockwise"), for: .normal)
        reloadButton.accessibilityLabel = isLoading
            ? String(mobile: "Stop Loading")
            : String(mobile: "Reload")
        for button in [backButton, forwardButton, copyButton, reloadButton] {
            button.tintColor = glyph
        }
        if newTiles.count != tiles.count {
            tiles.forEach { $0.removeFromSuperview() }
            tileLabels.forEach { $0.removeFromSuperview() }
            tiles = newTiles.map { _ in UIButton(type: .custom) }
            tileHighlights = tiles.map { tile in
                let highlight = UIView(frame: tile.bounds)
                highlight.autoresizingMask = [.flexibleWidth, .flexibleHeight]
                highlight.backgroundColor = BrowserMobilePagePanelRow.pressedFill
                highlight.layer.cornerRadius = 16
                highlight.layer.cornerCurve = .continuous
                highlight.isUserInteractionEnabled = false
                highlight.alpha = 0
                tile.insertSubview(highlight, at: 0)
                return highlight
            }
            tileLabels = newTiles.map { _ in UILabel() }
            tiles.forEach(body.addSubview)
            tileLabels.forEach(body.addSubview)
            setNeedsLayout()
        }
        for (index, tile) in newTiles.enumerated() {
            let button = tiles[index]
            button.accessibilityIdentifier = tile.identifier
            button.accessibilityLabel = tile.title
            button.setImage(
                UIImage(systemName: tile.symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 22)),
                for: .normal,
            )
            button.tintColor = glyph
            button.backgroundColor = fill
            button.layer.cornerRadius = 16
            button.layer.cornerCurve = .continuous
            button.layer.borderWidth = 1 / 3
            button.layer.borderColor = border
            button.isEnabled = tile.isEnabled
            button.alpha = tile.isEnabled ? 1 : 0.45
            button.removeTarget(nil, action: nil, for: .allEvents)
            // The same identifier replaces the action set by the last update.
            button.addAction(
                UIAction(identifier: Self.tileActionIdentifier) { _ in
                    if tile.menu == nil { tile.action() }
                },
                for: .touchUpInside,
            )
            button.menu = tile.menu
            button.showsMenuAsPrimaryAction = tile.menu != nil
            // Top to bottom as written, even when the menu opens upward.
            if #available(iOS 16,*) { button.preferredMenuElementOrder = .fixed }
            let label = tileLabels[index]
            let highlight = tileHighlights[index]
            // The tile and its title give together under the finger, and the
            // tile lights up.
            BrowserMobilePressFeedback.attach(to: button, duration: 0.07) { [weak button, weak label] pressed in
                guard let button, let label else { return }
                UIView.performWithoutAnimation { highlight.alpha = pressed ? 1 : 0 }
                let scale: CGFloat = pressed ? 0.95 : 1
                let top = button.center.y - button.bounds.height / 2
                let bottom = label.center.y + label.bounds.height / 2
                let middle = CGPoint(x: button.center.x, y: (top + bottom) / 2)
                for view in [button, label] as [UIView] {
                    view.transform = CGAffineTransform(
                        translationX: (scale - 1) * (view.center.x - middle.x),
                        y: (scale - 1) * (view.center.y - middle.y),
                    ).scaledBy(x: scale, y: scale)
                }
            }
            label.text = tile.title
            label.font = .systemFont(ofSize: 12, weight: .medium)
            label.textAlignment = .center
            label.adjustsFontSizeToFitWidth = true
            label.minimumScaleFactor = 0.8
            label.textColor = glyph.withAlphaComponent(0.9)
            label.alpha = button.alpha
        }
        for card in [summaryCard, appCard] + allGroups {
            card.backgroundColor = fill
            card.layer.borderColor = border
        }
        let height = contentHeight(width: bounds.width)
        updateSiteSettings(siteSettings)
        updateExtensions(extensions)
        summaryRow.tintColor = glyph
        for row in [downloadsRow, appSettingsRow] { row.tintColor = glyph }
        appSeparator.backgroundColor = glyph.withAlphaComponent(0.15)
        for group in allGroups { group.applyColor(glyph) }
        zoomStepper.backgroundColor = fill
        zoomDivider.backgroundColor = glyph.withAlphaComponent(0.2)
        zoomOutButton.tintColor = glyph
        zoomInButton.tintColor = glyph
        displayGroup.isEnabled = display != nil
        if let display {
            zoomOutButton.isEnabled = display.canZoomOut
            zoomInButton.isEnabled = display.canZoomIn
            zoomOutButton.accessibilityValue = "\(display.zoomPercent)%"
            zoomInButton.accessibilityValue = "\(display.zoomPercent)%"
            desktopRow.configure(
                title: display.prefersDesktop
                    ? String(mobile: "Request Mobile Site")
                    : String(mobile: "Request Desktop Site"),
                symbol: display.prefersDesktop ? "iphone" : "laptopcomputer", identifier: "browser.desktopSite",
            )
            desktopRow.isEnabled = display.canRequestSite
            translateRow.configure(
                title: display.isTranslated
                    ? String(mobile: "View Original Site")
                    : String(mobile: "Translate"),
                symbol: "globe.americas.fill", identifier: "browser.translate",
            )
            translateRow.isEnabled = display.canTranslate || display.isTranslated
        }
        summaryRow.isEnabled = display != nil
        summaryRow.alpha = summaryRow.isEnabled ? 1 : 0.45
        for group in groups { group.showRows(group.isExpanded) }
        // An extension came or went under the open card.
        if contentHeight(width: bounds.width) != height { resize() }
    }

    /// The address row's capsule: the docked bar lends its New Tab one. The floating bar shows the address already,
    /// and its New Tab stays where it is.
    private func capsule(of bar: BrowserMobilePhoneBarView) -> UIView {
        guard bar.showsAddress else { return bar.plusCapsule }
        ownCapsule.layer.cornerCurve = .continuous
        ownCapsule.clipsToBounds = true
        return ownCapsule
    }

    private func columnWidth(_ width: CGFloat) -> CGFloat { min(width - Self.margin * 2, Self.maxContentWidth) }

    private func bodyHeight(column: CGFloat) -> CGFloat {
        groups.reduce(Self.summaryTop + Self.rowHeight) { $0 + Self.groupSpacing + $1.height(width: column) }
            + Self.groupSpacing + Self.rowHeight * 2
    }

    private func updateSiteSettings(_ switches: [Switch]?) {
        let display = (switches ?? []).filter { !$0.isBlocking }
        if display.count != siteRows.count {
            siteRows = display.map { _ in BrowserMobilePagePanelRow() }
            displayGroup.rows = optionRows + siteRows
        }
        show(display, in: siteRows)
        blockingGroup.isEnabled = switches != nil
        guard let blocking = switches?.filter(\.isBlocking) else { return }
        if blocking.count != blockingRows.count {
            blockingRows = blocking.map { _ in BrowserMobilePagePanelRow() }
            blockingGroup.rows = blockingRows
        }
        show(blocking, in: blockingRows)
    }

    private func show(_ switches: [Switch], in rows: [BrowserMobilePagePanelRow]) {
        for (row, item) in zip(rows, switches) {
            row.configure(title: item.title, symbol: item.symbol, identifier: item.identifier + ".row")
            row.setSwitch(isOn: item.isOn, identifier: item.identifier, action: item.action)
            row.isEnabled = item.isEnabled
        }
    }

    private func updateExtensions(_ actions: [ExtensionAction]) {
        if actions.count != extensionRows.count {
            extensionRows = actions.map { _ in BrowserMobilePagePanelRow() }
            extensionsGroup.rows = (extensionRows.isEmpty ? [noExtensionsRow] : extensionRows) + [manageRow]
        }
        for (row, item) in zip(extensionRows, actions) {
            row.configure(title: item.title, image: item.image, identifier: item.identifier)
            row.setBadge(item.badge)
            row.isEnabled = item.isEnabled
            row.addAction(UIAction(identifier: Self.tileActionIdentifier) { _ in item.action() }, for: .touchUpInside)
        }
    }

    /// Out of a floating bar's address the name stays the one the bar has.
    private func applyNameColor() {
        hostName.textColor = sourceBar?.showsAddress == true ? .label : BrowserMobileBackdrop.glyph
    }

    /// Centers "Not Secure -" and the host in the button's place while they
    /// fit; otherwise the prefix starts at its left edge and the host keeps
    /// its end, its start fading out over 16 points. Another address keeps
    /// its start and fades at its end.
    private func layoutAddressText() {
        // On its way into the field the name keeps its layout and only moves.
        guard fieldFrame == nil else { return }
        addressText.frame = hostButton.frame
        let width = addressText.bounds.width
        let height = addressText.bounds.height
        let prefix = insecureLabel.isHidden ? 0 : ceil(insecureLabel.intrinsicContentSize.width)
        let hostWidth = hostName.textWidth
        if !addressExpanded, let bar = sourceBar, bar.showsAddress {
            // On the bar's glass the name is the bar's own: its size, and its room between the buttons and the lock.
            let room = BrowserMobileAddressButton.room(
                in: bar.panelCapsule(width: bounds.width).width, isInsecure: !insecureLabel.isHidden,
            )
            let onBar = hostName.width(in: hostName.barFont(in: room))
            let scale = onBar / max(hostWidth, 1)
            let shown = hostName.shown(of: onBar, in: room) / max(scale, 0.1)
            let middle = width / 2 + (insecureLabel.isHidden ? 0 : BrowserMobileAddressButton.lockWidth / 2)
            hostName.place(width: shown, height: height, center: CGPoint(x: middle, y: height / 2), scale: scale)
            insecureLabel.frame = CGRect(x: middle - shown * scale / 2 - prefix, y: 0, width: prefix, height: height)
            return
        }
        let shown = max(min(hostWidth, width - prefix), 0)
        let x = ((width - prefix - shown) / 2).rounded()
        insecureLabel.frame = CGRect(x: x, y: 0, width: prefix, height: height)
        hostName.place(width: shown, height: height, center: CGPoint(x: x + prefix + shown / 2, y: height / 2))
    }

    private func configureDisplayOptions() {
        zoomRow.trailingInset = 110
        displayGroup.header.configure(
            title: String(mobile: "Display Options"), symbol: "doc.richtext",
            identifier: "browser.displayOptions",
        )
        zoomRow.configure(
            title: String(mobile: "Page Zoom"), symbol: "textformat.size",
            identifier: "browser.pageZoom",
        )
        // Its two buttons speak for themselves.
        zoomRow.isAccessibilityElement = false
        zoomStepper.layer.cornerRadius = 9
        zoomStepper.layer.cornerCurve = .continuous
        zoomDivider.isUserInteractionEnabled = false
        zoomStepper.addSubview(zoomDivider)
        for (button, symbolName, title, id, action) in [
            (
                zoomOutButton,
                "minus",
                String(mobile: "Smaller Text"),
                "browser.zoomOut",
                { [weak self] in self?.onZoomOut?() },
            ),
            (
                zoomInButton,
                "plus",
                String(mobile: "Larger Text"),
                "browser.zoomIn",
                { [weak self] in self?.onZoomIn?() },
            ),
        ] as [(UIButton, String, String, String, () -> Void)] {
            button.setImage(
                UIImage(systemName: symbolName, withConfiguration: UIImage.SymbolConfiguration(
                    pointSize: 15, weight: .semibold,
                )),
                for: .normal,
            )
            button.accessibilityLabel = title
            button.accessibilityIdentifier = id
            button.addAction(UIAction { _ in action() }, for: .touchUpInside)
            BrowserMobilePressFeedback.attach(to: button, scale: 0.88, duration: 0.1)
            zoomStepper.addSubview(button)
        }
        let divider = UIView(frame: CGRect(x: 43.5, y: 8, width: 1, height: 16))
        divider.backgroundColor = UIColor.separator
        zoomStepper.addSubview(divider)
        zoomRow.addSubview(zoomStepper)
        desktopRow.addAction(UIAction { [weak self] _ in self?.onToggleDesktop?() }, for: .touchUpInside)
        translateRow.addAction(UIAction { [weak self] _ in self?.onTranslate?() }, for: .touchUpInside)
        displayGroup.rows = optionRows
    }

    /// Opens or closes a card in place. One is open at a time.
    private func toggle(_ group: BrowserMobilePagePanelGroup) {
        let expands = !group.isExpanded
        for other in groups where other.isExpanded || other === group {
            let isExpanded = other === group && expands
            other.isExpanded = isExpanded
            UIView.animate(
                withDuration: isExpanded ? 0.15 : 0.1,
                delay: isExpanded ? 0.03 : 0,
                options: [
                    .allowUserInteraction,
                    .beginFromCurrentState,
                ],
            ) {
                other.showRows(isExpanded)
            }
        }
        resize(showing: expands ? group : nil)
    }

    /// `showing`: the card to bring onto the screen whole, or from its header when it is taller.
    private func resize(showing group: BrowserMobilePagePanelGroup? = nil) {
        let layout = { [weak self] in
            guard let self else { return }
            setNeedsLayout()
            layoutIfNeeded()
            guard let group else { return }
            // Down to the menu's end, so no card under this one is cut off, but with this one's header in sight.
            let offset = min(group.frame.minY - Self.tileTop, bodyOverflow)
            body.contentOffset.y = max(offset, 0)
        }
        if let onContentHeightChange {
            onContentHeightChange(layout)
        } else {
            layout()
        }
    }

    private func symbol(_ name: String) -> UIImage? {
        UIImage(systemName: name, withConfiguration: UIImage.SymbolConfiguration(pointSize: 14, weight: .medium))
    }

    private func rowButton(_ symbolName: String, _ title: String, _ id: String, action: @escaping () -> Void)
        -> UIButton
    {
        let button = UIButton(type: .system)
        button.setImage(symbol(symbolName), for: .normal)
        button.accessibilityLabel = BrowserAppLanguage.localized(
            title,
            tableName: "Mobile",
            comment: "Page menu action",
        )
        button.accessibilityIdentifier = id
        button.addAction(UIAction { _ in action() }, for: .touchUpInside)
        BrowserMobilePressFeedback.attach(to: button, scale: 0.88, duration: 0.1)
        return button
    }
}

// MARK: - BrowserMobilePagePanelScrollView

/// Scrolls also from a finger that came down on a row.
private final class BrowserMobilePagePanelScrollView: UIScrollView {
    override func touchesShouldCancel(in _: UIView) -> Bool { true }
}

// MARK: - BrowserMobilePagePanelGroup

/// A card of the page menu that opens in place: a header with a chevron, and
/// the rows under it.
final class BrowserMobilePagePanelGroup: UIView {
    let header = BrowserMobilePagePanelRow()

    /// Set it, then lay out the panel.
    var isExpanded = false {
        didSet {
            if #available(iOS 18, *) { header.accessibilityExpandedStatus = isExpanded ? .expanded : .collapsed }
        }
    }

    var rows = [BrowserMobilePagePanelRow]() {
        didSet {
            for row in oldValue where !rows.contains(row) { row.removeFromSuperview() }
            separators.forEach { $0.removeFromSuperview() }
            separators = rows.map { _ in UIView() }
            for (row, separator) in zip(rows, separators) {
                separator.isUserInteractionEnabled = false
                insertSubview(row, belowSubview: header)
                insertSubview(separator, belowSubview: header)
            }
            showRows(isExpanded)
        }
    }

    /// Dimmed on a page it does not apply to.
    var isEnabled = true {
        didSet {
            alpha = isEnabled ? 1 : 0.45
            isUserInteractionEnabled = isEnabled
            header.isEnabled = isEnabled
        }
    }

    private let chevron = UIImageView()
    private var separators = [UIView]()

    override init(frame: CGRect) {
        super.init(frame: frame)
        Self.shapeCard(self)
        header.trailingInset = 46
        chevron.image = UIImage(
            systemName: "chevron.right",
            withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .semibold),
        )
        chevron.contentMode = .center
        header.addSubview(chevron)
        addSubview(header)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let width = bounds.width
        var y = BrowserMobilePagePanel.rowHeight
        header.frame = CGRect(x: 0, y: 0, width: width, height: y)
        chevron.bounds.size = CGSize(width: 18, height: 18)
        chevron.center = CGPoint(x: width - 25, y: y / 2)
        chevron.transform = isExpanded ? CGAffineTransform(rotationAngle: .pi / 2) : .identity
        let hairline = 1 / max(traitCollection.displayScale, 1)
        for (row, separator) in zip(rows, separators) {
            let height = row.height(width: width)
            row.frame = CGRect(x: 0, y: y, width: width, height: height)
            separator.frame = CGRect(x: 0, y: y, width: width, height: hairline)
            // Closed, the rows gather under the header, so opening and
            // closing spread them out of it and squeeze them back in.
            if isExpanded { y += height }
        }
    }

    static func shapeCard(_ view: UIView) {
        view.layer.cornerRadius = 16
        view.layer.cornerCurve = .continuous
        view.layer.borderWidth = 1 / 3
        // A pressed row lights up inside the card's rounded corners.
        view.clipsToBounds = true
    }

    func height(width: CGFloat) -> CGFloat {
        guard isExpanded else { return BrowserMobilePagePanel.rowHeight }
        return rows.reduce(BrowserMobilePagePanel.rowHeight) { $0 + $1.height(width: width) }
    }

    func applyColor(_ glyph: UIColor) {
        for row in [header] + rows { row.tintColor = glyph }
        for separator in separators { separator.backgroundColor = glyph.withAlphaComponent(0.15) }
        chevron.tintColor = glyph.withAlphaComponent(0.7)
    }

    func showRows(_ visible: Bool) {
        for separator in separators { separator.alpha = visible ? 1 : 0 }
        for row in rows {
            // A disabled row keeps its dimmed look once shown.
            row.alpha = visible ? (row.isEnabled ? 1 : 0.45) : 0
        }
    }
}

// MARK: - BrowserMobilePagePanelRow

/// A full-width row of the page menu: an icon and a title, leading, and a
/// switch or a badge, trailing.
final class BrowserMobilePagePanelRow: UIControl {
    /// The light a pressed row or tile takes on.
    static let pressedFill = UIColor { $0.userInterfaceStyle == .dark
        ? UIColor(white: 1, alpha: 0.06)
        : UIColor(white: 0, alpha: 0.06)
    }

    private static let toggleIdentifier = UIAction.Identifier("browser.pagePanelRow.toggle")
    private static let changeIdentifier = UIAction.Identifier("browser.pagePanelRow.change")

    override var isEnabled: Bool { didSet { toggle?.isEnabled = isEnabled } }

    var trailingInset: CGFloat = 16 { didSet { setNeedsLayout() } }

    /// A smaller text under the title, as long as it needs to be.
    var detail: String? {
        didSet {
            detailLabel.text = detail
            accessibilityHint = detail
            setNeedsLayout()
        }
    }

    private let icon = UIImageView()
    private let label = UILabel()
    private let detailLabel = UILabel()
    /// The title's width in one line at its full size.
    private var titleWidth: CGFloat = 0
    private var toggle: UISwitch?
    private var badge: UILabel?

    private let backgroundColorOverlay = UIView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColorOverlay.backgroundColor = Self.pressedFill
        backgroundColorOverlay.alpha = 0
        // A pressed row lights up at once and goes dark at once.
        BrowserMobilePressFeedback.attach(to: self, duration: nil) { [weak self] pressed in
            self?.backgroundColorOverlay.alpha = pressed ? 1 : 0
        }
        backgroundColorOverlay.isUserInteractionEnabled = false
        addSubview(backgroundColorOverlay)
        icon.contentMode = .center
        label.font = .systemFont(ofSize: 17)
        addSubview(icon)
        label.adjustsFontSizeToFitWidth = true
        label.minimumScaleFactor = 0.75
        addSubview(label)
        detailLabel.font = .systemFont(ofSize: 13)
        detailLabel.textColor = .secondaryLabel
        detailLabel.numberOfLines = 0
        addSubview(detailLabel)
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        backgroundColorOverlay.frame = bounds
        let titleHeight = detail == nil ? bounds.height : BrowserMobilePagePanel.optionHeight
        icon.frame = CGRect(x: 14, y: 0, width: 30, height: titleHeight)
        let width = max(0, bounds.width - 52 - trailingInset)
        // A title too long to shrink into the row takes two smaller lines.
        let isLong = titleWidth * label.minimumScaleFactor > width
        label.numberOfLines = isLong ? 2 : 1
        label.font = .systemFont(ofSize: isLong ? 15 : 17)
        label.frame = CGRect(x: 52, y: 0, width: width, height: titleHeight)
        detailLabel.frame = CGRect(
            x: 52, y: titleHeight - 6, width: width, height: detail == nil ? 0 : detailHeight(width: bounds.width),
        )
        for accessory in [toggle, badge] as [UIView?] {
            guard let accessory else { continue }
            accessory.center = CGPoint(
                x: bounds.width - 14 - accessory.bounds.width / 2, y: titleHeight / 2,
            )
        }
    }

    override func tintColorDidChange() {
        super.tintColorDidChange()
        label.textColor = tintColor
    }

    func height(width: CGFloat) -> CGFloat {
        let row = BrowserMobilePagePanel.optionHeight
        return detail == nil ? row : row - 6 + detailHeight(width: width) + 12
    }

    func configure(title: String, symbol: String, identifier: String) {
        let image = UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 19))
        configure(title: title, image: image, identifier: identifier)
    }

    func configure(title: String, image: UIImage?, identifier: String) {
        if label.text != title {
            label.text = title
            titleWidth = (title as NSString).size(withAttributes: [.font: UIFont.systemFont(ofSize: 17)]).width
            setNeedsLayout()
        }
        icon.image = image
        accessibilityLabel = title
        accessibilityIdentifier = identifier
    }

    /// A tap anywhere on the row turns the switch.
    func setSwitch(isOn: Bool, identifier: String, action: @escaping (Bool) -> Void) {
        let toggle = toggle ?? {
            let new = UISwitch()
            new.sizeToFit()
            // The switch speaks for the row.
            isAccessibilityElement = false
            addSubview(new)
            trailingInset = new.bounds.width + 24
            self.toggle = new
            return new
        }()
        toggle.accessibilityIdentifier = identifier
        toggle.accessibilityLabel = accessibilityLabel
        if toggle.isOn != isOn { toggle.setOn(isOn, animated: window != nil) }
        toggle.addAction(UIAction(identifier: Self.changeIdentifier) { [weak toggle] _ in
            if let toggle { action(toggle.isOn) }
        }, for: .valueChanged)
        addAction(UIAction(identifier: Self.toggleIdentifier) { [weak toggle] _ in
            guard let toggle else { return }
            toggle.setOn(!toggle.isOn, animated: true)
            toggle.sendActions(for: .valueChanged)
        }, for: .touchUpInside)
    }

    func setBadge(_ text: String) {
        badge?.removeFromSuperview()
        badge = nil
        trailingInset = 16
        accessibilityValue = text.isEmpty ? nil : text
        guard !text.isEmpty else { return }
        let new = UILabel()
        new.text = text
        new.font = .systemFont(ofSize: 13, weight: .semibold)
        new.textColor = .white
        new.backgroundColor = .systemRed
        new.textAlignment = .center
        new.layer.cornerRadius = 10
        new.clipsToBounds = true
        new.bounds.size = CGSize(width: max(20, ceil(new.intrinsicContentSize.width) + 12), height: 20)
        addSubview(new)
        badge = new
        trailingInset = new.bounds.width + 24
    }

    private func detailHeight(width: CGFloat) -> CGFloat {
        let room = CGSize(width: max(width - 52 - trailingInset, 0), height: .greatestFiniteMagnitude)
        return ceil(detailLabel.sizeThatFits(room).height)
    }
}
