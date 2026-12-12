// BrowserInstantAnswerCardView.swift

import AppKit

// MARK: - BrowserInstantAnswerCardView

/// The command bar's answer above its list: a tile with the answer's symbol
/// or picture, the answer in large type, what it answers below, and where it
/// comes from at the end. A click copies a sum or opens the answer's page.
final class BrowserInstantAnswerCardView: BrowserNativePressableView {
    // MARK: Internal

    static let height: CGFloat = 66
    static let topGap: CGFloat = 8

    var onOpen: () -> Void = {}

    private(set) var answer: BrowserInstantAnswer?

    /// Chosen with the arrow keys: it shows the hover's fill, and Return activates it.
    var isSelected = false {
        didSet {
            guard isSelected != oldValue else { return }
            setAccessibilitySelected(isSelected)
            interactionChanged()
        }
    }

    // MARK: Private

    private let tile = BrowserNativeSurface()
    private let symbol = NSImageView()
    private let picture = NSImageView()
    private let title = NSTextField(labelWithString: "")
    private let subtitle = NSTextField(labelWithString: "")
    private let source = NSTextField(labelWithString: "")
    private let action = NSImageView()
    private var pictureTask: Task<Void, Never>?
    private var copiedResetTask: Task<Void, Never>?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        cornerRadius = 10
        strokeWidth = 0
        pressedScale = 0.985
        tile.cornerRadius = 9
        tile.strokeWidth = 0
        tile.wantsLayer = true
        tile.layer?.masksToBounds = true
        addSubview(tile)
        symbol.imageScaling = .scaleProportionallyUpOrDown
        tile.addSubview(symbol)
        picture.imageScaling = .scaleAxesIndependently
        picture.wantsLayer = true
        tile.addSubview(picture)
        title.font = .systemFont(ofSize: 20, weight: .semibold)
        title.textColor = BrowserChromeColors.primaryText
        title.lineBreakMode = .byTruncatingTail
        subtitle.font = .systemFont(ofSize: 12, weight: .medium)
        subtitle.textColor = BrowserChromeColors.secondaryText
        subtitle.lineBreakMode = .byTruncatingTail
        source.font = .systemFont(ofSize: 11, weight: .medium)
        source.textColor = BrowserChromeColors.secondaryText
        source.alignment = .right
        source.lineBreakMode = .byTruncatingTail
        action.imageScaling = .scaleProportionallyUpOrDown
        action.contentTintColor = BrowserChromeColors.secondaryText
        for view in [title, subtitle, source, action] {
            view.setAccessibilityElement(false)
            addSubview(view)
        }
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityIdentifier("browser.command.instant-answer")
        onClick = { [weak self] _ in self?.activate() }
        interactionChanged()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func interactionChanged() {
        super.interactionChanged()
        let resting = BrowserCommandSuggestionNSView.badgeFill
        fillColor = isHovered || isSelected ? BrowserChromeColors.commandBarSuggestionSelected : resting
    }

    override func layout() {
        super.layout()
        let tileSize: CGFloat = 44
        tile.frame = NSRect(x: 11, y: (bounds.height - tileSize) / 2, width: tileSize, height: tileSize)
        symbol.frame = tile.bounds.insetClamped(dx: 11, dy: 11)
        picture.frame = tile.bounds
        let trailing: CGFloat = 14
        action.frame = NSRect(x: bounds.width - trailing - 14, y: (bounds.height - 14) / 2, width: 14, height: 14)
        let sourceWidth = source.stringValue.isEmpty
            ? 0
            : min(ceil(source.attributedStringValue.size().width) + 4, 140)
        source.frame = NSRect(
            x: action.frame.minX - 8 - sourceWidth,
            y: (bounds.height - 15) / 2,
            width: sourceWidth,
            height: 15,
        )
        let x = tile.frame.maxX + 12
        let width = max(source.frame.minX - 12 - x, 0)
        title.frame = NSRect(x: x, y: bounds.height / 2 - 24, width: width, height: 25)
        subtitle.frame = NSRect(x: x, y: bounds.height / 2 + 3, width: width, height: 16)
    }

    /// The tile's color: a hue per kind of answer, as the command bar's site chips have.
    private static func tileColor(for kind: BrowserInstantAnswer.Kind) -> NSColor {
        switch kind {
        case .calculation: NSColor(srgbRed: 1.00, green: 0.58, blue: 0.00, alpha: 1)
        case .conversion: NSColor(srgbRed: 0.35, green: 0.34, blue: 0.84, alpha: 1)
        case .currency: NSColor(srgbRed: 0.20, green: 0.68, blue: 0.35, alpha: 1)
        case .weather: NSColor(srgbRed: 0.20, green: 0.56, blue: 0.96, alpha: 1)
        case .flight: NSColor(srgbRed: 0.10, green: 0.45, blue: 0.80, alpha: 1)
        case .encyclopedia: NSColor(srgbRed: 0.40, green: 0.40, blue: 0.42, alpha: 1)
        }
    }

    /// The middle square of a picture, filling the tile.
    private static func squareCrop(_ image: NSImage) -> NSImage {
        guard let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return image }
        let side = min(cgImage.width, cgImage.height)
        // Portraits keep the top, where faces are.
        let rect = CGRect(
            x: (cgImage.width - side) / 2,
            y: cgImage.height > cgImage.width ? 0 : (cgImage.height - side) / 2,
            width: side,
            height: side,
        )
        guard let cropped = cgImage.cropping(to: rect) else { return image }
        return NSImage(cgImage: cropped, size: NSSize(width: side, height: side))
    }

    func update(_ answer: BrowserInstantAnswer) {
        let changed = self.answer != answer
        self.answer = answer
        guard changed else { return }
        copiedResetTask?.cancel()
        title.stringValue = answer.title
        subtitle.stringValue = answer.subtitle
        source.stringValue = answer.source ?? ""
        let copies = answer.copyText != nil
        action.image = NSImage(
            systemSymbolName: copies ? "doc.on.doc" : "arrow.up.right",
            accessibilityDescription: nil,
        )?.withSymbolConfiguration(.init(pointSize: 12, weight: .semibold))
        tooltipTitle = copies ? BrowserStrings.instantAnswerCopyHint : BrowserStrings.instantAnswerOpenHint
        setAccessibilityLabel("\(answer.title), \(answer.subtitle)")
        tile.fillColor = Self.tileColor(for: answer.kind)
        symbol.image = NSImage(systemSymbolName: answer.symbolName, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 20, weight: .semibold))
        symbol.contentTintColor = .white
        symbol.isHidden = false
        picture.image = nil
        picture.isHidden = true
        pictureTask?.cancel()
        if let url = answer.imageURL {
            pictureTask = Task { [weak self] in
                guard let data = await BrowserInstantAnswerService.shared.pictureData(from: url), !Task.isCancelled,
                      let image = BrowserImageThumbnailer.image(data: data, maximumPixelSize: 132),
                      let self, self.answer?.imageURL == url else { return }
                picture.image = Self.squareCrop(image)
                picture.isHidden = false
                symbol.isHidden = true
            }
        }
        needsLayout = true
    }

    /// What a click does: copies a sum or a conversion, or opens the answer's page.
    func activate() {
        guard let answer else { return }
        if let copyText = answer.copyText {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(copyText, forType: .string)
            source.stringValue = BrowserStrings.instantAnswerCopied
            action.image = NSImage(systemSymbolName: "checkmark", accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: 12, weight: .bold))
            needsLayout = true
            copiedResetTask?.cancel()
            copiedResetTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(1.5))
                guard !Task.isCancelled, let self, let answer = self.answer else { return }
                self.answer = nil
                update(answer)
            }
        } else {
            onOpen()
        }
    }
}
