// BrowserMobilePagePanel.swift

import UIKit

// MARK: - BrowserMobilePagePanel

/// The page menu that grows out of the bar: address row with navigation,
/// tiles for page actions, Display Options that open in place, and Site
/// Settings. The address row starts as the bar's New Tab capsule and widens
/// as the panel rises.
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
        var canRead = false
        var isReading = false
    }

    static let margin: CGFloat = 16
    /// The widest the rows get: on a wide screen (landscape, an open iPhone
    /// Duo) they stay a centered column.
    static let maxContentWidth: CGFloat = 601
    static let topInset: CGFloat = 16
    static let rowHeight: CGFloat = 48
    static let tileSide: CGFloat = 80
    /// Rows inside the open Display Options group.
    static let optionHeight: CGFloat = 49
    static let groupSpacing: CGFloat = 16

    private static let tileActionIdentifier = UIAction.Identifier("browser.pagePanel.tileAction")

    private static let expandedKey = "BrowserMobilePagePanel.displayOptionsExpanded"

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
    var onReader: (() -> Void)?
    var onSiteSettings: (() -> Void)?
    var onExtensions: (() -> Void)?
    /// Display Options opened or closed; the owner resizes the panel to
    /// `contentHeight` inside the animation it is given.
    var onContentHeightChange: ((_ animations: @escaping () -> Void) -> Void)?

    // MARK: Private

    private(set) var isDisplayExpanded = UserDefaults.standard.bool(forKey: BrowserMobilePagePanel.expandedKey)

    private weak var sourceBar: BrowserMobilePhoneBarView?
    private var addressExpanded = false
    private let addressContent = UIView()
    /// Everything under the address row.
    private let body = UIView()
    private var backButton = UIButton()
    private var forwardButton = UIButton()
    private let hostButton = UIButton(type: .system)
    /// The address as the row shows it: an http page's gray "Not Secure -"
    /// and the host, which loses its start under a fade when it is too long.
    private let addressText = UIView()
    private let insecureLabel = UILabel()
    private let hostClip = UIView()
    private let hostLabel = UILabel()
    private let hostFade = CAGradientLayer()
    private var copyButton = UIButton()
    private var reloadButton = UIButton()
    private var tiles = [UIButton]()

    private var tileLabels = [UILabel]()
    /// The light each tile takes on while pressed.
    private var tileHighlights = [UIView]()

    private let displayGroup = UIView()
    private let displayHeader = BrowserMobilePagePanelRow()
    private let displayChevron = UIImageView()
    private let zoomRow = BrowserMobilePagePanelRow()
    private let zoomStepper = UIView()
    private let zoomOutButton = UIButton(type: .system)
    private let zoomInButton = UIButton(type: .system)
    private let zoomDivider = UIView()
    private let desktopRow = BrowserMobilePagePanelRow()
    private let translateRow = BrowserMobilePagePanelRow()
    private let readerRow = BrowserMobilePagePanelRow()
    private let optionSeparators = [UIView(), UIView(), UIView(), UIView()]
    /// Site Settings and Extensions, one card like Display Options.
    private let siteGroup = UIView()
    private let summaryRow = BrowserMobilePagePanelRow()
    private let summarySeparator = UIView()
    private let siteSettingsRow = BrowserMobilePagePanelRow()
    private let extensionsRow = BrowserMobilePagePanelRow()
    private let siteSeparator = UIView()

    /// Height of the panel's content above the home indicator.
    var contentHeight: CGFloat {
        siteSettingsTop + Self.rowHeight * siteRowCount
    }

    /// The rows Display Options open, top to bottom.
    private var siteRowCount: CGFloat { if #available(iOS 18.4,*) { return 3 }
        return 2
    }

    private var optionRows: [BrowserMobilePagePanelRow] { if #available(iOS 18,*) { return [
        translateRow,
        readerRow,
        zoomRow,
        desktopRow,
    ] }
    return [readerRow, zoomRow, desktopRow]
    }

    private var tileTop: CGFloat { Self.topInset + Self.rowHeight + 16 }
    private var displayTop: CGFloat { tileTop + Self.tileSide + 38 }
    private var displayHeight: CGFloat {
        Self.rowHeight + (isDisplayExpanded ? Self.optionHeight * CGFloat(optionRows.count) : 0)
    }

    private var siteSettingsTop: CGFloat { displayTop + displayHeight + Self.groupSpacing }

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.pageMenuPanel"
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
        for view in [backButton, forwardButton, hostButton, copyButton, reloadButton] {
            addressContent.addSubview(view)
        }
        let hostFont = UIFont.systemFont(ofSize: 17, weight: .medium)
        // The warning is a step smaller and lighter than the host.
        insecureLabel.font = .systemFont(ofSize: 16, weight: .regular)
        insecureLabel.textColor = .secondaryLabel
        insecureLabel.text = String(mobile: "Not Secure") + " - "
        hostLabel.font = hostFont
        hostClip.clipsToBounds = true
        hostFade.startPoint = CGPoint(x: 0, y: 0.5)
        hostFade.endPoint = CGPoint(x: 1, y: 0.5)
        hostFade.colors = [UIColor.clear.cgColor, UIColor.black.cgColor]
        hostClip.addSubview(hostLabel)
        addressText.isUserInteractionEnabled = false
        addressText.addSubview(insecureLabel)
        addressText.addSubview(hostClip)
        addressContent.addSubview(addressText)
        configureDisplayOptions()
        summaryRow.configure(title: String(mobile: "Summarize"), symbol: "sparkles", identifier: "browser.summarize")
        summaryRow.addAction(UIAction { [weak self] _ in self?.onSummarize?() }, for: .touchUpInside)
        summarySeparator.isUserInteractionEnabled = false
        siteSettingsRow.configure(
            title: String(mobile: "Site Settings"), symbol: "gear",
            identifier: "browser.siteSettings",
        )
        siteSettingsRow.addAction(UIAction { [weak self] _ in self?.onSiteSettings?() }, for: .touchUpInside)
        extensionsRow.isHidden = siteRowCount < 3
        siteSeparator.isHidden = extensionsRow.isHidden
        extensionsRow.configure(
            title: String(mobile: "Extensions"), symbol: "puzzlepiece.extension",
            identifier: "browser.extensions",
        )
        extensionsRow.addAction(UIAction { [weak self] _ in self?.onExtensions?() }, for: .touchUpInside)
        siteGroup.layer.cornerRadius = 16
        siteGroup.layer.cornerCurve = .continuous
        siteGroup.layer.borderWidth = 1 / 3
        // A pressed row lights up inside the card's rounded corners.
        siteGroup.clipsToBounds = true
        siteSeparator.isUserInteractionEnabled = false
        for view in [summaryRow, summarySeparator, siteSettingsRow, extensionsRow, siteSeparator] as [UIView] {
            siteGroup.addSubview(view)
        }
        body.addSubview(siteGroup)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let width = min(bounds.width - Self.margin * 2, Self.maxContentWidth)
        let inset = ((bounds.width - width) / 2).rounded()
        body.frame = bounds
        if let bar = sourceBar {
            let full = CGRect(x: inset, y: Self.topInset, width: width, height: Self.rowHeight)
            let row = bar.plusCapsule
            row.frame = addressExpanded ? full : BrowserMobilePhoneBarView.capsuleFrame(width: bounds.width)
            row.layer.cornerRadius = row.bounds.height / 2
            // Clip the full row symmetrically so the host never reflows during the morph.
            addressContent.bounds = CGRect(origin: .zero, size: full.size)
            addressContent.center = CGPoint(x: row.bounds.midX, y: row.bounds.midY)
            bar.plusGlyph.center = addressContent.center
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
            tile.frame = CGRect(x: x, y: tileTop, width: Self.tileSide, height: Self.tileSide)
            label.frame = CGRect(x: x - 8, y: tileTop + Self.tileSide + 6, width: Self.tileSide + 16, height: 18)
        }
        displayGroup.frame = CGRect(x: inset, y: displayTop, width: width, height: displayHeight)
        displayHeader.frame = CGRect(x: 0, y: 0, width: width, height: Self.rowHeight)
        displayChevron.bounds.size = CGSize(width: 18, height: 18)
        displayChevron.center = CGPoint(x: width - 25, y: Self.rowHeight / 2)
        displayChevron.transform = isDisplayExpanded ? CGAffineTransform(rotationAngle: .pi / 2) : .identity
        // Closed, the rows gather under the header, so opening and closing
        // spread them out of it and squeeze them back in.
        let optionStep = isDisplayExpanded ? Self.optionHeight : 0
        for (index, row) in optionRows.enumerated() {
            row.frame = CGRect(
                x: 0, y: Self.rowHeight + optionStep * CGFloat(index), width: width, height: Self.optionHeight,
            )
        }
        let hairline = 1 / max(traitCollection.displayScale, 1)
        for (index, separator) in optionSeparators.enumerated() {
            separator.frame = CGRect(
                x: 0, y: Self.rowHeight + optionStep * CGFloat(index), width: width, height: hairline,
            )
        }
        zoomStepper.frame = CGRect(x: width - 10 - 88, y: (Self.optionHeight - 32) / 2, width: 88, height: 32)
        zoomOutButton.frame = CGRect(x: 0, y: 0, width: 44, height: 32)
        zoomInButton.frame = CGRect(x: 44, y: 0, width: 44, height: 32)
        zoomDivider.frame = CGRect(x: 44 - hairline / 2, y: 7, width: hairline, height: 18)
        siteGroup.frame = CGRect(x: inset, y: siteSettingsTop, width: width, height: Self.rowHeight * siteRowCount)
        summaryRow.frame = CGRect(x: 0, y: 0, width: width, height: Self.rowHeight)
        summarySeparator.frame = CGRect(x: 0, y: Self.rowHeight, width: width, height: hairline)
        siteSettingsRow.frame = CGRect(x: 0, y: Self.rowHeight, width: width, height: Self.rowHeight)
        extensionsRow.frame = CGRect(x: 0, y: 2 * Self.rowHeight, width: width, height: Self.rowHeight)
        siteSeparator.frame = CGRect(x: 0, y: 2 * Self.rowHeight, width: width, height: hairline)
    }

    /// Move only the visible capsule. The New Tab button and its recognizers stay on the bar.
    func takeCapsule(from bar: BrowserMobilePhoneBarView) {
        sourceBar = bar
        addSubview(bar.plusCapsule)
        bar.plusCapsule.isUserInteractionEnabled = true
        bar.plusCapsule.addSubview(addressContent)
        setAddressExpanded(false)
    }

    func returnCapsule() {
        addressContent.removeFromSuperview()
        sourceBar?.restoreCapsule()
        sourceBar = nil
    }

    func setAddressExpanded(_ expanded: Bool) {
        guard let bar = sourceBar else { return }
        addressExpanded = expanded
        setNeedsLayout()
        layoutIfNeeded()
        let glyph = bar.plusGlyph
        let controls = [backButton, forwardButton, copyButton, reloadButton]
        let opacity: CGFloat = expanded ? 1 : 0
        let duration = UIView.inheritedAnimationDuration
        guard duration > 0 else {
            glyph.alpha = 1 - opacity
            addressContent.alpha = opacity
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
                glyph.alpha = 1 - opacity
            }
            UIView.addKeyframe(withRelativeStartTime: expanded ? 0.30 : 0, relativeDuration: expanded ? 0.52 : 0.32) {
                self.addressContent.alpha = opacity
            }
            UIView.addKeyframe(withRelativeStartTime: expanded ? 0.93 : 0, relativeDuration: expanded ? 0.07 : 0.06) {
                controls.forEach { $0.alpha = opacity }
            }
            UIView.addKeyframe(withRelativeStartTime: 0, relativeDuration: expanded ? 0.56 : 0.30) {
                self.body.alpha = opacity
            }
        }
    }

    /// The tile a sheet it opens grows out of.
    func tile(identifier: String) -> UIView? {
        tiles.first { $0.accessibilityIdentifier == identifier }
    }

    func update(
        host: String, isInsecure: Bool = false,
        canGoBack: Bool, canGoForward: Bool, isLoading: Bool, canCopy: Bool, canReload: Bool,
        tiles newTiles: [Tile], display: DisplayOptions?, hasSiteSettings: Bool,
    ) {
        let fill = BrowserMobileBackdrop.buttonFill
        let border = BrowserMobileBackdrop.buttonBorder.resolvedColor(with: traitCollection).cgColor
        let glyph = BrowserMobileBackdrop.glyph
        // The button keeps only the placeholder; a host is drawn by the
        // labels over it, so a long one can fade out at its start.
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
        hostLabel.text = host
        hostLabel.textColor = glyph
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
        for view in [displayGroup, siteGroup] {
            view.backgroundColor = fill
            view.layer.borderColor = border
        }
        siteSeparator.backgroundColor = glyph.withAlphaComponent(0.15)
        summarySeparator.backgroundColor = siteSeparator.backgroundColor
        for row in [displayHeader, summaryRow, siteSettingsRow, extensionsRow] + optionRows {
            row.tintColor = glyph
        }
        displayChevron.tintColor = glyph.withAlphaComponent(0.7)
        for separator in optionSeparators {
            separator.backgroundColor = glyph.withAlphaComponent(0.15)
        }
        zoomStepper.backgroundColor = fill
        zoomDivider.backgroundColor = glyph.withAlphaComponent(0.2)
        zoomOutButton.tintColor = glyph
        zoomInButton.tintColor = glyph
        displayGroup.alpha = display == nil ? 0.45 : 1
        displayGroup.isUserInteractionEnabled = display != nil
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
            translateRow.configure(
                title: display.isTranslated
                    ? String(mobile: "View Original Site")
                    : String(mobile: "Translate"),
                symbol: "globe.americas.fill", identifier: "browser.translate",
            )
            translateRow.isEnabled = display.canTranslate || display.isTranslated
            translateRow.alpha = translateRow.isEnabled ? 1 : 0.45
            readerRow.configure(
                title: display.isReading
                    ? String(mobile: "Hide Reader Mode")
                    : String(mobile: "Reader Mode"),
                symbol: display.isReading ? "doc.plaintext.fill" : "doc.plaintext", identifier: "browser.readerMode",
            )
            readerRow.isEnabled = display.canRead || display.isReading
            readerRow.alpha = readerRow.isEnabled ? 1 : 0.45
        }
        summaryRow.isEnabled = display != nil
        summaryRow.alpha = summaryRow.isEnabled ? 1 : 0.45
        siteSettingsRow.isEnabled = hasSiteSettings
        siteSettingsRow.alpha = hasSiteSettings ? 1 : 0.45
    }

    /// Centers "Not Secure -" and the host in the button's place while they
    /// fit; otherwise the prefix starts at its left edge and the host keeps
    /// its end, its start fading out over 16 points.
    private func layoutAddressText() {
        addressText.frame = hostButton.frame
        let width = addressText.bounds.width
        let height = addressText.bounds.height
        let prefix = insecureLabel.isHidden ? 0 : ceil(insecureLabel.intrinsicContentSize.width)
        let hostWidth = ceil(hostLabel.intrinsicContentSize.width)
        let fits = prefix + hostWidth <= width
        let x = fits ? ((width - prefix - hostWidth) / 2).rounded() : 0
        insecureLabel.frame = CGRect(x: x, y: 0, width: prefix, height: height)
        let clipWidth = max(fits ? hostWidth : width - prefix, 0)
        hostClip.frame = CGRect(x: x + prefix, y: 0, width: clipWidth, height: height)
        hostLabel.frame = CGRect(x: clipWidth - hostWidth, y: 0, width: hostWidth, height: height)
        if fits {
            hostClip.layer.mask = nil
        } else {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            hostFade.frame = hostClip.bounds
            let fade = NSNumber(value: Double(min(16 / max(clipWidth, 1), 1)))
            hostFade.locations = [0, fade]
            CATransaction.commit()
            hostClip.layer.mask = hostFade
        }
    }

    private func configureDisplayOptions() {
        displayGroup.layer.cornerRadius = 16
        displayGroup.layer.cornerCurve = .continuous
        displayGroup.layer.borderWidth = 1 / 3
        displayGroup.clipsToBounds = true
        body.addSubview(displayGroup)
        displayHeader.trailingInset = 46
        zoomRow.trailingInset = 110
        displayHeader.configure(
            title: String(mobile: "Display Options"), symbol: "doc.richtext",
            identifier: "browser.displayOptions",
        )
        displayHeader.addAction(UIAction { [weak self] _ in self?.toggleDisplayOptions() }, for: .touchUpInside)
        displayChevron.image = UIImage(
            systemName: "chevron.right",
            withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .semibold),
        )
        displayChevron.contentMode = .center
        displayHeader.addSubview(displayChevron)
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
            zoomStepper.addSubview(button)
        }
        let divider = UIView(frame: CGRect(x: 43.5, y: 8, width: 1, height: 16))
        divider.backgroundColor = UIColor.separator
        zoomStepper.addSubview(divider)
        zoomRow.addSubview(zoomStepper)
        desktopRow.addAction(UIAction { [weak self] _ in self?.onToggleDesktop?() }, for: .touchUpInside)
        translateRow.addAction(UIAction { [weak self] _ in self?.onTranslate?() }, for: .touchUpInside)
        readerRow.addAction(UIAction { [weak self] _ in self?.onReader?() }, for: .touchUpInside)
        for view in optionRows as [UIView] + optionSeparators {
            displayGroup.addSubview(view)
        }
        displayGroup.addSubview(displayHeader)
        setOptionsVisible(isDisplayExpanded)
    }

    /// Opens or closes Display Options in place; the choice is kept for the
    /// next time the menu opens.
    private func toggleDisplayOptions() {
        isDisplayExpanded.toggle()
        UserDefaults.standard.set(isDisplayExpanded, forKey: Self.expandedKey)
        let expanded = isDisplayExpanded
        let resize = { [weak self] in
            guard let self else { return }
            setNeedsLayout()
            layoutIfNeeded()
        }
        UIView.animate(withDuration: expanded ? 0.15 : 0.1, delay: expanded ? 0.03 : 0, options: [
            .beginFromCurrentState,
        ]) {
            self.setOptionsVisible(expanded)
        }
        if let onContentHeightChange {
            onContentHeightChange(resize)
        } else {
            resize()
        }
    }

    private func setOptionsVisible(_ visible: Bool) {
        for view in optionSeparators {
            view.alpha = visible ? 1 : 0
        }
        for row in optionRows {
            // A disabled row keeps its dimmed look once shown.
            row.alpha = visible ? (row.isEnabled ? 1 : 0.45) : 0
            row.isUserInteractionEnabled = visible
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
        return button
    }
}

// MARK: - BrowserMobilePagePanelRow

/// A full-width row of the page menu: an icon and a title, leading.
final class BrowserMobilePagePanelRow: UIControl {
    /// The light a pressed row or tile takes on.
    static let pressedFill = UIColor { $0.userInterfaceStyle == .dark
        ? UIColor(white: 1, alpha: 0.06)
        : UIColor(white: 0, alpha: 0.06)
    }

    var trailingInset: CGFloat = 16 { didSet { setNeedsLayout() } }

    private let icon = UIImageView()
    private let label = UILabel()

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
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        backgroundColorOverlay.frame = bounds
        icon.frame = CGRect(x: 14, y: 0, width: 30, height: bounds.height)
        label.frame = CGRect(x: 52, y: 0, width: max(0, bounds.width - 52 - trailingInset), height: bounds.height)
    }

    override func tintColorDidChange() {
        super.tintColorDidChange()
        label.textColor = tintColor
    }

    func configure(title: String, symbol: String, identifier: String) {
        label.text = title
        icon.image = UIImage(systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 19))
        accessibilityLabel = title
        accessibilityIdentifier = identifier
    }
}
