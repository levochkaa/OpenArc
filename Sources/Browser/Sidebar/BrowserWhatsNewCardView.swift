// BrowserWhatsNewCardView.swift

import AppKit

/// The card above the dock after an update: the app's icon, "Updated to 0.5.12" and "See what's new", laid out as a
/// row of the downloads tray. A click opens the release notes; the cross takes the card away.
final class BrowserWhatsNewCardView: BrowserNativePressableView {
    static let height: CGFloat = 56
    static let iconSize: CGFloat = 40
    /// Smaller than a row's, so the title keeps its room in a sidebar of the default width.
    static let closeSize: CGFloat = 20

    override var isFlipped: Bool { true }

    var onOpen: () -> Void = {}
    var onClose: () -> Void = {}

    let closeButton = BrowserNativeChromeButton(
        symbol: "xmark",
        title: BrowserStrings.whatsNewCardClose,
        style: .sidebarClose,
        action: {},
    )

    private let surface = BrowserNativeSurface()
    private let icon = NSImageView()
    private let title = NSTextField(labelWithString: "")
    private let detail = NSTextField(labelWithString: "")

    override init(frame: NSRect) {
        super.init(frame: frame)
        pressedScale = 1
        surface.cornerRadius = 10
        surface.strokeWidth = 0
        icon.imageScaling = .scaleProportionallyUpOrDown
        refreshIcon()
        title.font = .systemFont(ofSize: 14)
        title.textColor = BrowserChromeColors.primaryText
        title.lineBreakMode = .byTruncatingTail
        detail.font = .systemFont(ofSize: 12)
        detail.textColor = BrowserChromeColors.secondaryText
        detail.lineBreakMode = .byTruncatingTail
        for view in [surface, icon, title, detail, closeButton] as [NSView] {
            addSubview(view)
        }
        closeButton.onAction = { [weak self] in self?.onClose() }
        onClick = { [weak self] _ in self?.onOpen() }
        onDoubleClick = { _ in }
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityIdentifier("browser.sidebar.whats-new")
        closeButton.setAccessibilityIdentifier("browser.sidebar.whats-new.close")
        refreshColors()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        surface.frame = bounds.insetBy(dx: 4, dy: 2)
        let side = Self.iconSize
        icon.frame = NSRect(x: 8, y: (bounds.height - side) / 2, width: side, height: side)
        let size = Self.closeSize
        closeButton.frame = NSRect(x: bounds.width - 8 - size, y: (bounds.height - size) / 2, width: size, height: size)
        let textX: CGFloat = 60
        let width = max(closeButton.frame.minX - 4 - textX, 0)
        title.frame = NSRect(x: textX, y: bounds.height / 2 - 18, width: width, height: 18)
        detail.frame = NSRect(x: textX, y: bounds.height / 2 + 1, width: width, height: 16)
    }

    override func interactionChanged() {
        super.interactionChanged()
        closeButton.isRowHovered = isHovered
        refreshColors()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshColors()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        refreshIcon()
    }

    func update(version: String) {
        title.stringValue = BrowserStrings.whatsNewCardTitle(version: version)
        detail.stringValue = BrowserStrings.whatsNewCardAction
        closeButton.configureSymbol("xmark", title: BrowserStrings.whatsNewCardClose)
        refreshIcon()
        setAccessibilityLabel(BrowserStrings.whatsNewCardLabel(version: version))
    }

    /// The app's icon drawn once at the icon's size in the screen's pixels, so it lands on them one to one.
    private func refreshIcon() {
        guard let source = NSApp.applicationIconImage else { return }
        let scale = window?.backingScaleFactor ?? 2
        let image = BrowserImageThumbnailer.rasterizedImage(source, maximumPixelSize: Self.iconSize * scale) ?? source
        image.size = NSSize(width: Self.iconSize, height: Self.iconSize)
        icon.image = image
    }

    /// A quiet card at rest that deepens under the pointer, as a hovered tray row.
    private func refreshColors() {
        surface.fillColor = isHovered ? BrowserChromeColors.buttonHoverBackground : BrowserChromeColors.rowHover
    }
}
