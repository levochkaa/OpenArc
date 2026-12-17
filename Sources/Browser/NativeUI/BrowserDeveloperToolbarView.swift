// BrowserDeveloperToolbarView.swift

import AppKit

/// The bar above a page in Developer Mode: the full address in a fixed-width
/// font, with the developer tools and page actions at its end.
final class BrowserDeveloperToolbarView: NSView {
    // MARK: Internal

    static let height = BrowserSplitPaneLayout.developerBarHeight

    override var isFlipped: Bool { true }

    /// Opens the site control center, from the site button before the address.
    var onShowSiteInfo: () -> Void = {}

    private let model: BrowserChromeModel
    /// The page's connection before its address, which opens the site control center: a lock on a secure page, a
    /// red crossed lock on a page with a certificate error, an info mark otherwise.
    private let siteButton = NSButton()
    private var siteSymbol = ""
    private let address = NSTextField(labelWithString: "")

    private let actions: [[BrowserNativeChromeButton]]
    private var separators = [NSView]()

    private let paneID: String?

    /// Space after the full URL and before the first toolbar button.
    var spaceAfterAddress: NSRect {
        let used = ceil(address.intrinsicContentSize.width)
        return NSRect(
            x: address.frame.minX + used, y: 0,
            width: max(address.frame.width - used, 0), height: Self.height,
        )
    }

    // MARK: Private

    private var visibleGroupCount: Int {
        var available = bounds.width - 8 - 96
        for (index, group) in actions.enumerated() {
            available -= CGFloat(group.count) * BrowserChromeLayout.chromeButtonSize + (index == 0 ? 0 : 17)
            if available < 0 { return index }
        }
        return actions.count
    }

    private var tint: NSColor {
        model.selectedSpaceTheme?.palette?.accentFill ?? NSColor(white: 0.3, alpha: 1)
    }

    init(model: BrowserChromeModel, paneID: String? = nil) {
        self.paneID = paneID
        self.model = model
        func button(_ symbol: String, _ title: String, _ action: @escaping () -> Void) -> BrowserNativeChromeButton {
            BrowserNativeChromeButton(
                symbol: symbol,
                title: title,
                style: .chrome,
                pressEffect: .compress,
                action: { [weak model] in
                    if let paneID {
                        model?.focusSplitPaneForBarAction(tabID: paneID)
                        guard model?.selectedTabID == paneID else { return }
                    }
                    action()
                },
            )
        }
        let split = BrowserNativeChromeButton(
            symbol: "rectangle.split.2x1",
            title: BrowserStrings.splitViewButtonTitle,
            style: .chrome,
            pressEffect: .compress,
            action: {},
        )
        split.onAction = { [weak model, weak split] in
            guard let model, let split else { return }
            if let paneID {
                model.focusSplitPaneForBarAction(tabID: paneID)
                guard model.selectedTabID == paneID else { return }
            }
            BrowserSiteControlsNSView.splitMenu(for: model)
                .popUp(positioning: nil, at: NSPoint(x: 0, y: split.bounds.maxY + 4), in: split)
        }
        self.actions = [
            [button("link", BrowserStrings.tabCopyURLAction) { [weak model] in _ = model?.copySelectedTabLink() }],
            [
                button("photo.artframe", BrowserStrings.captureInPortraitMode) { [weak model] in
                    model?.beginPortraitCapture()
                },
                button("camera", BrowserCommands.captureArea.helpTitle) { [weak model] in model?.beginAreaCapture() },
            ],
            [
                button("apple.terminal", BrowserStrings.menuJavaScriptConsole) { [weak model] in
                    model?.showJavaScriptConsole()
                },
                button("globe", BrowserStrings.menuNetworkInspector) { [weak model] in model?.showNetworkInspector() },
                button("scope", BrowserStrings.menuInspectElements) { [weak model] in model?.inspectElements() },
            ],
            [
                button("puzzlepiece.extension", BrowserStrings.menuOpenExtensions) { [weak model] in
                    model?.openExtensionsControlCenter()
                },
                split,
            ],
        ]
        super.init(frame: .zero)
        let portrait = actions[1][0]
        let capture = portrait.onAction
        portrait.onAction = { [weak model, weak portrait] in
            model?.portraitCaptureAnchor = portrait
            capture()
        }
        wantsLayer = true
        appearance = NSAppearance(named: .darkAqua)
        siteButton.isBordered = false
        siteButton.imagePosition = .imageOnly
        siteButton.imageScaling = .scaleProportionallyDown
        siteButton.target = self
        siteButton.action = #selector(showSiteInfo)
        siteButton.setAccessibilityIdentifier(
            paneID.map { "browser.developer-toolbar.\($0).site" } ?? "browser.developer-toolbar.site",
        )
        addSubview(siteButton)
        address.font = .monospacedSystemFont(ofSize: 13, weight: .medium)
        address.textColor = .white
        address.lineBreakMode = .byTruncatingTail
        address.isSelectable = true
        addSubview(address)
        for group in actions {
            group.forEach(addSubview)
        }
        for _ in actions.dropLast() {
            let separator = NSView()
            separator.wantsLayer = true
            separator.layer?.backgroundColor = NSColor.white.withAlphaComponent(0.2).cgColor
            separators.append(separator)
            addSubview(separator)
        }
        setAccessibilityElement(true)
        setAccessibilityRole(.toolbar)
        setAccessibilityIdentifier(paneID.map { "browser.developer-toolbar.\($0)" } ?? "browser.developer-toolbar")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func draw(_: NSRect) {
        guard paneID == nil else { return }
        let path = NSBezierPath(
            roundedRect: bounds,
            xRadius: BrowserChromeLayout.leadingContentCornerRadius,
            yRadius: BrowserChromeLayout.leadingContentCornerRadius,
        )
        drawBackground(in: path)
    }

    override func layout() {
        super.layout()
        let size = BrowserChromeLayout.chromeButtonSize
        let barHeight = Self.height
        // The top-leading pane can also host the three window controls.
        let compact = bounds.width < 104
        let siteX: CGFloat = compact ? 0 : 11
        siteButton.isHidden = bounds.width < 24
        siteButton.frame = NSRect(x: siteX, y: (barHeight - 24) / 2, width: 24, height: 24)
        var x = bounds.width - 8
        // Leave room for the address on narrow panes. Keep Copy URL until the last group goes.
        let visibleGroups = visibleGroupCount
        for (index, group) in actions.enumerated().reversed() {
            let hidden = index >= visibleGroups
            for button in group where button.isHidden != hidden {
                button.isHidden = hidden
            }
            if index > 0 { separators[index - 1].isHidden = hidden }
            if hidden { continue }
            for button in group.reversed() {
                x -= size
                button.frame = NSRect(x: x, y: (barHeight - size) / 2, width: size, height: size)
            }
            if index > 0 {
                x -= 8
                separators[index - 1].frame = NSRect(x: x, y: (barHeight - 16) / 2, width: 1, height: 16)
                x -= 9
            }
        }
        let start = siteButton.isHidden ? 0 : siteButton.frame.maxX + (compact ? 1 : 3)
        let end = compact ? bounds.width : x - 8
        address.frame = NSRect(x: start, y: (barHeight - 17) / 2, width: max(end - start, 0), height: 17)
    }

    override func mouseDown(with event: NSEvent) {
        if let paneID {
            model.focusSplitPaneForBarAction(tabID: paneID)
        } else {
            super.mouseDown(with: event)
        }
    }

    func drawBackground(in path: NSBezierPath) {
        let bounds = path.bounds
        tint.setFill()
        path.fill()
        path.addClip()
        // Diagonal stripes mark the page as being in Developer Mode.
        NSColor.white.withAlphaComponent(0.03).setFill()
        let stripe: CGFloat = 26
        var x = bounds.minX - bounds.height
        while x < bounds.maxX {
            let band = NSBezierPath()
            band.move(to: NSPoint(x: x, y: bounds.maxY))
            band.line(to: NSPoint(x: x + bounds.height, y: bounds.minY))
            band.line(to: NSPoint(x: x + bounds.height + stripe, y: bounds.minY))
            band.line(to: NSPoint(x: x + stripe, y: bounds.maxY))
            band.close()
            band.fill()
            x += stripe * 2
        }
    }

    func refresh() {
        let tab = paneID.map { id in model.tabs.first { $0.id == id } } ?? model.currentTab
        let urlString = tab?.urlString ?? ""
        if address.stringValue != urlString {
            address.stringValue = urlString
        }
        let security = tab?.security ?? .none
        let symbol =
            switch security {
            case .secure: "lock.fill"
            case .dangerous: "lock.slash.fill"
            case .none, .notSecure: "info"
            }
        if symbol != siteSymbol {
            siteSymbol = symbol
            siteButton.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: 13, weight: symbol == "info" ? .bold : .medium))
        }
        siteButton.contentTintColor = security == .dangerous ? .systemRed : .white
        siteButton.setAccessibilityLabel(
            security == .secure
                ? BrowserStrings.siteControlSecure
                : security == .none ? BrowserStrings.siteControlCenterAction : BrowserStrings.siteControlNotSecure,
        )
        siteButton.isEnabled = tab != nil
        needsDisplay = true
    }

    @objc private func showSiteInfo() {
        if let paneID {
            model.focusSplitPaneForBarAction(tabID: paneID)
            guard model.selectedTabID == paneID else { return }
            model.openExtensionsControlCenter()
        } else {
            onShowSiteInfo()
        }
    }
}
