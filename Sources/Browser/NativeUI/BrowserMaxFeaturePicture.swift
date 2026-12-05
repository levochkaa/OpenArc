// BrowserMaxFeaturePicture.swift

import AppKit

// MARK: - BrowserMaxFeaturePicture

/// A feature's picture in Settings: a small scene of the feature's own UI on
/// a colored tile in a white frame, or the brand square before Enable Max.
final class BrowserMaxFeaturePicture: NSView {
    // MARK: Private

    private static let ink = NSColor(srgbRed: 0.11, green: 0.11, blue: 0.16, alpha: 1)
    private static let gray = NSColor(srgbRed: 0.55, green: 0.56, blue: 0.62, alpha: 1)
    private static let line = NSColor(srgbRed: 0.84, green: 0.85, blue: 0.89, alpha: 1)
    private static let blue = NSColor(srgbRed: 0.25, green: 0.3, blue: 0.93, alpha: 1)

    override var isFlipped: Bool { true }

    // MARK: Internal

    /// The assistant the Ask AI scene shows in the command bar.
    var aiSearchProvider: BrowserAISearchProvider? {
        didSet {
            if aiSearchProvider != oldValue { needsDisplay = true }
        }
    }

    private let feature: BrowserMaxFeature?

    init(
        feature: BrowserMaxFeature?,
        aiSearchProvider: BrowserAISearchProvider? = nil,
        size: NSSize = NSSize(width: 96, height: 64),
    ) {
        self.feature = feature
        self.aiSearchProvider = aiSearchProvider
        super.init(frame: NSRect(origin: .zero, size: size))
        translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            widthAnchor.constraint(equalToConstant: size.width),
            heightAnchor.constraint(equalToConstant: size.height),
        ])
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
        setAccessibilityElement(false)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func draw(_: NSRect) {
        if let aiSearchProvider {
            drawTile(background: Self.askAIBackground(for: aiSearchProvider)) { drawAskAI(aiSearchProvider, in: $0) }
            return
        }
        guard let feature else {
            drawBadge()
            return
        }
        drawTile(background: Self.background(for: feature)) { draw(feature, in: $0) }
    }

    /// The small square before Enable Max.
    static func badge() -> BrowserMaxFeaturePicture {
        BrowserMaxFeaturePicture(feature: nil, size: NSSize(width: 26, height: 26))
    }

    /// A light tint of the assistant's color, so its chip stands out on it.
    private static func askAIBackground(for provider: BrowserAISearchProvider) -> NSColor {
        provider.commandBarColor.blended(withFraction: 0.55, of: .white) ?? provider.commandBarColor
    }

    private static func background(for feature: BrowserMaxFeature) -> NSColor {
        switch feature {
        case .tidyTabs: NSColor(srgbRed: 0.85, green: 0.82, blue: 0.96, alpha: 1)
        case .autoTidyTabs: NSColor(srgbRed: 0.78, green: 0.9, blue: 0.84, alpha: 1)
        case .instantLinks: NSColor(srgbRed: 0.93, green: 0.95, blue: 0.97, alpha: 1)
        case .fiveSecondPreviews: NSColor(srgbRed: 0.8, green: 0.78, blue: 0.96, alpha: 1)
        case .askOnPage: NSColor(srgbRed: 0.98, green: 0.84, blue: 0.62, alpha: 1)
        case .tidyTabTitles: NSColor(srgbRed: 0.6, green: 0.43, blue: 0.58, alpha: 1)
        case .tidyDownloads: BrowserOnboardingPalette.brandBlue
        }
    }

    private func drawTile(background: NSColor, scene: (NSRect) -> Void) {
        NSColor.white.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 9, yRadius: 9).fill()
        let tile = bounds.insetBy(dx: 3, dy: 3)
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(roundedRect: tile, xRadius: 6.5, yRadius: 6.5).addClip()
        background.setFill()
        tile.fill()
        scene(tile)
        NSGraphicsContext.restoreGraphicsState()
    }

    private func draw(_ feature: BrowserMaxFeature, in tile: NSRect) {
        switch feature {
        case .tidyTabs: drawTidyTabs(in: tile)
        case .autoTidyTabs: drawTopicGroups(in: tile)
        case .instantLinks: drawInstantLinks(in: tile)
        case .fiveSecondPreviews: drawPreview(in: tile)
        case .askOnPage: drawAskOnPage(in: tile)
        case .tidyTabTitles: drawTidyTitle(in: tile)
        case .tidyDownloads: drawTidyDownload(in: tile)
        }
    }

    private func drawBadge() {
        BrowserOnboardingPalette.brandBlue.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
        symbol("sparkles", size: 13, weight: .semibold, color: .white, centeredIn: bounds)
    }

    // MARK: Scenes

    /// Two topic headings, each with its tabs below it.
    private func drawTopicGroups(in tile: NSRect) {
        let ink = NSColor(srgbRed: 0.24, green: 0.46, blue: 0.36, alpha: 1)
        var y = tile.maxY - 12
        for widths in [[34.0, 26.0], [28.0]] {
            symbol(
                "chevron.down",
                size: 7,
                weight: .bold,
                color: ink,
                centeredIn: NSRect(x: tile.minX + 6, y: y - 4, width: 8, height: 8),
            )
            ink.setFill()
            NSBezierPath(roundedRect: NSRect(x: tile.minX + 16, y: y - 2, width: 30, height: 4), xRadius: 2, yRadius: 2)
                .fill()
            y -= 9
            for width in widths {
                ink.withAlphaComponent(0.45).setFill()
                NSBezierPath(
                    roundedRect: NSRect(x: tile.minX + 16, y: y - 2, width: width, height: 4),
                    xRadius: 2,
                    yRadius: 2,
                )
                .fill()
                y -= 7
            }
            y -= 3
        }
    }

    /// The Today divider: a wavy line, the brush and Close.
    private func drawTidyTabs(in tile: NSRect) {
        let midY = tile.midY
        let wave = NSBezierPath()
        wave.lineWidth = 1.4
        wave.lineCapStyle = .round
        wave.move(to: NSPoint(x: tile.minX + 4, y: midY))
        var x = tile.minX + 4
        while x < tile.minX + 50 {
            x += 1
            wave.line(to: NSPoint(x: x, y: midY + sin((x - tile.minX) / 7 * 2 * .pi) * 2))
        }
        NSColor(srgbRed: 0.55, green: 0.5, blue: 0.78, alpha: 1).setStroke()
        wave.stroke()
        symbol(
            "paintbrush.pointed.fill",
            size: 11,
            weight: .semibold,
            color: NSColor(srgbRed: 0.42, green: 0.38, blue: 0.62, alpha: 1),
            centeredIn: NSRect(x: tile.minX + 54, y: midY - 8, width: 16, height: 16),
        )
        symbol(
            "xmark",
            size: 9,
            weight: .bold,
            color: NSColor(srgbRed: 0.42, green: 0.38, blue: 0.62, alpha: 1),
            centeredIn: NSRect(x: tile.minX + 72, y: midY - 8, width: 14, height: 16),
        )
    }

    /// A blank tab finding the top result: its toolbar, a spinner and grey lines.
    private func drawInstantLinks(in tile: NSRect) {
        NSColor(srgbRed: 0.47, green: 0.66, blue: 0.79, alpha: 1).setFill()
        NSRect(x: tile.minX, y: tile.minY, width: tile.width, height: 10).fill()
        symbol(
            "rays",
            size: 8,
            weight: .regular,
            color: Self.gray,
            centeredIn: NSRect(x: tile.minX + 5, y: tile.minY + 16, width: 10, height: 10),
        )
        text(
            BrowserStrings.maxPictureSearching,
            size: 6.5,
            weight: .medium,
            color: Self.ink,
            at: NSPoint(x: tile.minX + 17, y: tile.minY + 16),
            width: tile.width - 20,
        )
        Self.line.setFill()
        NSBezierPath(
            roundedRect: NSRect(x: tile.minX + 6, y: tile.minY + 32, width: tile.width - 12, height: 6),
            xRadius: 2,
            yRadius: 2,
        ).fill()
        NSBezierPath(
            roundedRect: NSRect(x: tile.minX + 6, y: tile.minY + 43, width: tile.width - 12, height: 6),
            xRadius: 2,
            yRadius: 2,
        ).fill()
    }

    /// A preview card: a picture of the page over a few summary lines.
    private func drawPreview(in tile: NSRect) {
        let card = NSRect(x: tile.minX + 10, y: tile.minY + 5, width: tile.width - 20, height: tile.height + 6)
        NSColor.white.setFill()
        NSBezierPath(roundedRect: card, xRadius: 3, yRadius: 3).fill()
        let picture = NSRect(x: card.minX + 3, y: card.minY + 3, width: card.width - 6, height: 22)
        NSGradient(colors: [
            NSColor(srgbRed: 0.36, green: 0.27, blue: 0.2, alpha: 1),
            NSColor(srgbRed: 0.78, green: 0.62, blue: 0.42, alpha: 1),
            NSColor(srgbRed: 0.3, green: 0.24, blue: 0.2, alpha: 1),
        ])?.draw(in: picture, angle: 20)
        for (index, width) in [0.92, 0.8, 0.88].enumerated() {
            let y = picture.maxY + 5 + CGFloat(index) * 6
            Self.ink.withAlphaComponent(0.75).setFill()
            NSBezierPath(ovalIn: NSRect(x: card.minX + 4, y: y + 0.5, width: 2, height: 2)).fill()
            Self.line.setFill()
            NSRect(x: card.minX + 9, y: y, width: (card.width - 13) * width, height: 3).fill()
        }
    }

    /// Find with a question and the answer under it.
    private func drawAskOnPage(in tile: NSRect) {
        let bar = NSRect(x: tile.minX + 6, y: tile.minY + 8, width: tile.width - 12, height: 14)
        Self.ink.setFill()
        NSBezierPath(roundedRect: bar, xRadius: 4, yRadius: 4).fill()
        symbol(
            "magnifyingglass",
            size: 6.5,
            weight: .semibold,
            color: .white.withAlphaComponent(0.7),
            centeredIn: NSRect(x: bar.minX + 3, y: bar.minY + 2, width: 10, height: 10),
        )
        text(
            BrowserStrings.maxPictureQuestion,
            size: 6.5,
            weight: .medium,
            color: .white,
            at: NSPoint(x: bar.minX + 14, y: bar.minY + 3),
            width: bar.width - 16,
        )
        let answer = NSRect(x: bar.minX, y: bar.maxY + 3, width: bar.width, height: 24)
        Self.ink.setFill()
        NSBezierPath(roundedRect: answer, xRadius: 4, yRadius: 4).fill()
        symbol(
            "sparkles",
            size: 6,
            weight: .semibold,
            color: .white.withAlphaComponent(0.6),
            centeredIn: NSRect(x: answer.minX + 3, y: answer.minY + 3, width: 8, height: 8),
        )
        NSColor.white.withAlphaComponent(0.55).setFill()
        NSRect(x: answer.minX + 6, y: answer.minY + 12, width: answer.width - 12, height: 3).fill()
        NSRect(x: answer.minX + 6, y: answer.minY + 18, width: (answer.width - 12) * 0.6, height: 3).fill()
    }

    /// A pinned tab with its tidier title and how to rename it, sparkling.
    private func drawTidyTitle(in tile: NSRect) {
        let pill = NSRect(x: tile.minX + 5, y: tile.midY - 9, width: tile.width - 10, height: 18)
        NSColor.white.setFill()
        NSBezierPath(roundedRect: pill, xRadius: 4, yRadius: 4).fill()
        NSColor(srgbRed: 0.45, green: 0.18, blue: 0.36, alpha: 1).setFill()
        NSBezierPath(
            roundedRect: NSRect(x: pill.minX + 4, y: pill.midY - 3, width: 7, height: 6),
            xRadius: 1.5,
            yRadius: 1.5,
        ).fill()
        text(
            BrowserStrings.maxPictureTabTitle,
            size: 5.8,
            weight: .bold,
            color: Self.blue,
            at: NSPoint(x: pill.minX + 14, y: pill.minY + 2),
            width: pill.width - 16,
        )
        text(
            BrowserStrings.maxRenameHint,
            size: 5,
            weight: .medium,
            color: Self.blue.withAlphaComponent(0.75),
            at: NSPoint(x: pill.minX + 14, y: pill.minY + 10),
            width: pill.width - 16,
        )
        NSColor.white.withAlphaComponent(0.85).setFill()
        for point in [
            NSPoint(x: 0.15, y: 0.2),
            NSPoint(x: 0.42, y: 0.12),
            NSPoint(x: 0.78, y: 0.18),
            NSPoint(x: 0.88, y: 0.82),
            NSPoint(x: 0.3, y: 0.86),
            NSPoint(x: 0.6, y: 0.9),
        ] {
            let center = NSPoint(x: tile.minX + tile.width * point.x, y: tile.minY + tile.height * point.y)
            NSBezierPath(ovalIn: NSRect(x: center.x - 0.8, y: center.y - 0.8, width: 1.6, height: 1.6)).fill()
        }
    }

    /// Tidy Downloads' card: the new name and the old one struck through.
    private func drawTidyDownload(in tile: NSRect) {
        let card = NSRect(x: tile.minX + 6, y: tile.midY - 14, width: tile.width - 12, height: 28)
        NSColor.white.setFill()
        NSBezierPath(roundedRect: card, xRadius: 4, yRadius: 4).fill()
        text(
            BrowserStrings.maxDownloadRenamedTo,
            size: 4.6,
            weight: .medium,
            color: Self.blue,
            at: NSPoint(x: card.minX + 4, y: card.minY + 3),
            width: card.width - 22,
        )
        symbol(
            "arrow.uturn.backward",
            size: 4.5,
            weight: .bold,
            color: Self.gray,
            centeredIn: NSRect(x: card.maxX - 15, y: card.minY + 3, width: 6, height: 6),
        )
        symbol(
            "xmark",
            size: 4.5,
            weight: .bold,
            color: Self.gray,
            centeredIn: NSRect(x: card.maxX - 8, y: card.minY + 3, width: 6, height: 6),
        )
        text(
            BrowserStrings.maxPictureRenamedFile,
            size: 7,
            weight: .semibold,
            color: Self.ink,
            at: NSPoint(x: card.minX + 4, y: card.minY + 10),
            width: card.width - 8,
        )
        let old = NSAttributedString(string: "387404876.pdf", attributes: [
            .font: NSFont.systemFont(ofSize: 5),
            .foregroundColor: Self.gray,
            .strikethroughStyle: NSUnderlineStyle.single.rawValue,
        ])
        old.draw(at: NSPoint(x: card.minX + 4, y: card.minY + 19))
    }

    /// The command bar asking the chosen assistant.
    private func drawAskAI(_ provider: BrowserAISearchProvider, in tile: NSRect) {
        let bar = NSRect(x: tile.minX + 6, y: tile.midY - 9, width: tile.width + 10, height: 18)
        NSColor.white.setFill()
        NSBezierPath(roundedRect: bar, xRadius: 5, yRadius: 5).fill()
        symbol(
            "magnifyingglass",
            size: 7,
            weight: .semibold,
            color: Self.ink,
            centeredIn: NSRect(x: bar.minX + 4, y: bar.minY + 4, width: 10, height: 10),
        )
        let chipTitle = NSAttributedString(string: provider.title, attributes: [
            .font: NSFont.systemFont(ofSize: 5.5, weight: .bold),
            .foregroundColor: NSColor.white,
        ])
        let chip = NSRect(x: bar.minX + 16, y: bar.minY + 4, width: chipTitle.size().width + 8, height: 10)
        provider.commandBarColor.setFill()
        NSBezierPath(roundedRect: chip, xRadius: 5, yRadius: 5).fill()
        chipTitle.draw(at: NSPoint(x: chip.minX + 4, y: chip.minY + 1.5))
        text(
            BrowserStrings.maxPictureAsk,
            size: 6,
            weight: .regular,
            color: Self.gray,
            at: NSPoint(x: chip.maxX + 3, y: bar.minY + 5),
            width: bar.maxX - chip.maxX - 4,
        )
    }

    // MARK: Drawing

    private func text(
        _ string: String,
        size: CGFloat,
        weight: NSFont.Weight,
        color: NSColor,
        at point: NSPoint,
        width: CGFloat,
    ) {
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        NSAttributedString(string: string, attributes: [
            .font: NSFont.systemFont(ofSize: size, weight: weight),
            .foregroundColor: color,
            .paragraphStyle: style,
        ]).draw(in: NSRect(x: point.x, y: point.y, width: max(width, 0), height: size * 1.4))
    }

    private func symbol(_ name: String, size: CGFloat, weight: NSFont.Weight, color: NSColor, centeredIn rect: NSRect) {
        guard let image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: size, weight: weight).applying(.init(paletteColors: [color])))
        else { return }
        image.draw(
            in: NSRect(
                x: rect.midX - image.size.width / 2,
                y: rect.midY - image.size.height / 2,
                width: image.size.width,
                height: image.size.height,
            ),
            from: .zero,
            operation: .sourceOver,
            fraction: 1,
            respectFlipped: true,
            hints: nil,
        )
    }
}
