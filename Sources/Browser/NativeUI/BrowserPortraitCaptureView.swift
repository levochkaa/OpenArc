// BrowserPortraitCaptureView.swift

import AppKit
import UniformTypeIdentifiers

// MARK: - BrowserPortraitBackdrop

/// What lies behind the page in a Portrait Mode picture.
enum BrowserPortraitBackdrop: Equatable {
    /// A gradient of the hue the slider picks.
    case hue(CGFloat)
    case gray
    case black
    /// The desktop picture of the window's screen.
    case wallpaper
    /// The color along the page's top edge.
    case siteColor
}

// MARK: - BrowserPortraitCaptureView

/// Capture in Portrait Mode: the page's picture on a backdrop. A slider picks the
/// backdrop's hue or a plain gray or black; the row under it puts the desktop
/// picture or the site's color behind the page and a small OpenArc mark in its
/// corner. The button at the top copies the result, the one beside it saves it.
final class BrowserPortraitCaptureView: NSView {
    // MARK: Internal

    static let size = NSSize(width: 260, height: 250)
    /// Whether pictures carry the mark, for both interfaces.
    static let watermarkDefaultsKey = "browser.portrait.watermark"

    override var isFlipped: Bool { true }

    var onFinish: () -> Void = {}

    private let page: NSImage
    private let button: BrowserActionButton
    private let saveButton: BrowserActionButton
    private let preview = NSImageView()
    private let slider = BrowserPortraitHueSlider()
    private let wallpaperButton = NSButton()
    private let siteColorButton = NSButton()
    private let watermarkButton = NSButton()
    private var backdrop = BrowserPortraitBackdrop.hue(0.85)
    private var watermark = UserDefaults.standard.bool(forKey: BrowserPortraitCaptureView.watermarkDefaultsKey)
    private let defaultFileName: String

    init(pagePNG: Data, fileName: String = BrowserStrings.captureFileName) {
        self.page = NSImage(data: pagePNG) ?? NSImage()
        self.defaultFileName = fileName
        self.button = BrowserActionButton(BrowserStrings.captureInPortraitMode) {}
        self.saveButton = BrowserActionButton("") {}
        super.init(frame: NSRect(origin: .zero, size: Self.size))
        wantsLayer = true
        appearance = NSAppearance(named: .darkAqua)
        layer?.cornerRadius = 20
        layer?.cornerCurve = .continuous
        layer?.backgroundColor = NSColor(white: 0.1, alpha: 1).cgColor
        layer?.borderWidth = 1
        layer?.borderColor = NSColor.white.withAlphaComponent(0.15).cgColor
        button.onAction = { [weak self] in self?.copyResult() }
        button.setAccessibilityIdentifier("browser.capture.portrait.copy")
        addSubview(button)
        saveButton.image = NSImage(
            systemSymbolName: "square.and.arrow.down",
            accessibilityDescription: BrowserStrings.captureCardSave,
        )
        saveButton.imagePosition = .imageOnly
        saveButton.toolTip = BrowserStrings.captureCardSave
        saveButton.setAccessibilityIdentifier("browser.capture.portrait.save")
        saveButton.onAction = { [weak self] in self?.saveResult() }
        addSubview(saveButton)
        preview.imageScaling = .scaleProportionallyUpOrDown
        preview.wantsLayer = true
        preview.layer?.cornerRadius = 8
        preview.layer?.masksToBounds = true
        addSubview(preview)
        slider.onChange = { [weak self] in
            guard let self else { return }
            self.backdrop = slider.backdrop
            refreshPreview()
        }
        addSubview(slider)
        for (control, title, help, identifier, action) in [
            (
                wallpaperButton,
                BrowserStrings.portraitWallpaper,
                BrowserStrings.portraitWallpaperHelp,
                "wallpaper",
                #selector(useWallpaper),
            ),
            (
                siteColorButton,
                BrowserStrings.portraitSiteColor,
                BrowserStrings.portraitSiteColorHelp,
                "site-color",
                #selector(useSiteColor),
            ),
            (
                watermarkButton,
                BrowserStrings.portraitWatermark,
                BrowserStrings.portraitWatermarkHelp,
                "watermark",
                #selector(toggleWatermark),
            ),
        ] {
            control.title = title
            control.toolTip = help
            control.bezelStyle = .rounded
            control.controlSize = .small
            control.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
            control.setButtonType(.pushOnPushOff)
            control.target = self
            control.action = action
            control.setAccessibilityIdentifier("browser.capture.portrait.\(identifier)")
            addSubview(control)
        }
        refreshPreview()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let width = bounds.width - 20
        button.frame = NSRect(x: 10, y: 10, width: width - 38, height: 32)
        saveButton.frame = NSRect(x: 10 + width - 32, y: 10, width: 32, height: 32)
        preview.frame = NSRect(x: 10, y: 50, width: width, height: 128)
        slider.frame = NSRect(x: 10, y: 182, width: width, height: 30)
        let chip = (width - 12) / 3
        for (index, control) in [wallpaperButton, siteColorButton, watermarkButton].enumerated() {
            control.frame = NSRect(x: 10 + CGFloat(index) * (chip + 6), y: 216, width: chip, height: 24)
        }
    }

    override func mouseDown(with _: NSEvent) {}

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        // The window's screen has the desktop picture to use.
        if backdrop == .wallpaper { refreshPreview() }
    }

    /// The page centered on the backdrop with a thin frame and rounded corners,
    /// and the mark in the bottom trailing corner when asked for.
    static func composed(
        page: NSImage,
        backdrop: BrowserPortraitBackdrop,
        watermark: Bool,
        canvas: NSSize,
        screen: NSScreen? = NSScreen.main,
    ) -> NSImage? {
        guard page.size.width > 0, page.size.height > 0 else { return nil }
        let image = NSImage(size: canvas)
        image.lockFocusFlipped(true)
        let bounds = NSRect(origin: .zero, size: canvas)
        if backdrop == .wallpaper, let wallpaper = desktopPicture(for: screen) {
            // Fills the canvas, cut to its shape from the middle.
            let scale = max(canvas.width / wallpaper.size.width, canvas.height / wallpaper.size.height)
            let size = NSSize(width: wallpaper.size.width * scale, height: wallpaper.size.height * scale)
            wallpaper.draw(
                in: NSRect(
                    x: (canvas.width - size.width) / 2,
                    y: (canvas.height - size.height) / 2,
                    width: size.width,
                    height: size.height,
                ),
                from: .zero,
                operation: .copy,
                fraction: 1,
                respectFlipped: true,
                hints: [.interpolation: NSImageInterpolation.high.rawValue],
            )
        } else {
            NSGradient(colors: gradient(for: backdrop, page: page))?.draw(in: bounds, angle: 35)
        }
        let scale = min(canvas.width * 0.58 / page.size.width, canvas.height * 0.76 / page.size.height)
        let size = NSSize(width: page.size.width * scale, height: page.size.height * scale)
        let frame = NSRect(
            x: (canvas.width - size.width) / 2,
            y: (canvas.height - size.height) / 2,
            width: size.width,
            height: size.height,
        )
        let inset = canvas.width * 0.0085
        let radius = canvas.width * 0.02
        NSColor.white.withAlphaComponent(0.4).setFill()
        NSBezierPath(
            roundedRect: frame.insetBy(dx: -inset, dy: -inset),
            xRadius: radius + inset,
            yRadius: radius + inset,
        ).fill()
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(roundedRect: frame, xRadius: radius, yRadius: radius).addClip()
        page.draw(in: frame, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        NSGraphicsContext.restoreGraphicsState()
        if watermark {
            drawWatermark(in: canvas)
        }
        image.unlockFocus()
        return image
    }

    /// The color along the page's top edge, where most sites keep their own: the
    /// top 3 % of the picture averaged.
    static func edgeColor(of page: NSImage) -> NSColor {
        guard let bitmap = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: 1,
            pixelsHigh: 1,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0,
        ), page.size.height > 0 else { return NSColor(white: 0.25, alpha: 1) }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSGraphicsContext.current?.imageInterpolation = .high
        let strip = max(page.size.height * 0.03, 1)
        page.draw(
            in: NSRect(x: 0, y: 0, width: 1, height: 1),
            from: NSRect(x: 0, y: page.size.height - strip, width: page.size.width, height: strip),
            operation: .copy,
            fraction: 1,
        )
        NSGraphicsContext.restoreGraphicsState()
        return bitmap.colorAt(x: 0, y: 0)?.withAlphaComponent(1) ?? NSColor(white: 0.25, alpha: 1)
    }

    private static func gradient(for backdrop: BrowserPortraitBackdrop, page: NSImage) -> [NSColor] {
        let plain: NSColor? =
            switch backdrop {
            case .gray, .wallpaper: NSColor(white: 0.25, alpha: 1)
            case .black: .black
            case .siteColor: edgeColor(of: page)
            case .hue: nil
            }
        if let plain {
            return [plain, plain.blended(withFraction: 0.2, of: .white) ?? plain]
        }
        guard case .hue(let hue) = backdrop else { return [] }
        return [
            NSColor(hue: hue, saturation: 0.3, brightness: 0.95, alpha: 1),
            NSColor(hue: hue, saturation: 0.5, brightness: 0.68, alpha: 1),
        ]
    }

    private static func desktopPicture(for screen: NSScreen?) -> NSImage? {
        guard let screen = screen ?? NSScreen.main,
              let url = NSWorkspace.shared.desktopImageURL(for: screen),
              let image = BrowserImageThumbnailer.image(contentsOf: url, maximumPixelSize: 4096),
              image.size.width > 0, image.size.height > 0
        else { return nil }
        return image
    }

    /// "OpenArc" in the bottom trailing corner, white over a soft shadow.
    private static func drawWatermark(in canvas: NSSize) {
        let size = max(canvas.width * 0.016, 10)
        let base = NSFont.systemFont(ofSize: size, weight: .semibold)
        let font = base.fontDescriptor.withDesign(.rounded).flatMap { NSFont(descriptor: $0, size: size) } ?? base
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.35)
        shadow.shadowBlurRadius = size * 0.4
        let text = NSAttributedString(string: "OpenArc", attributes: [
            .font: font,
            .foregroundColor: NSColor.white.withAlphaComponent(0.8),
            .shadow: shadow,
        ])
        let margin = canvas.width * 0.02
        let textSize = text.size()
        text.draw(at: NSPoint(
            x: canvas.width - margin - textSize.width,
            y: canvas.height - margin - textSize.height,
        ))
    }

    private func refreshPreview() {
        wallpaperButton.state = backdrop == .wallpaper ? .on : .off
        siteColorButton.state = backdrop == .siteColor ? .on : .off
        watermarkButton.state = watermark ? .on : .off
        preview.image = Self.composed(
            page: page,
            backdrop: backdrop,
            watermark: watermark,
            canvas: NSSize(width: 960, height: 512),
            screen: window?.screen,
        )
    }

    @objc private func useWallpaper() {
        backdrop = backdrop == .wallpaper ? slider.backdrop : .wallpaper
        refreshPreview()
    }

    @objc private func useSiteColor() {
        backdrop = backdrop == .siteColor ? slider.backdrop : .siteColor
        refreshPreview()
    }

    @objc private func toggleWatermark() {
        watermark.toggle()
        UserDefaults.standard.set(watermark, forKey: Self.watermarkDefaultsKey)
        refreshPreview()
    }

    /// The picture at the copy's size, as PNG.
    private func resultPNG() -> Data? {
        let width = max(page.size.width * 1.33, 960)
        let canvas = NSSize(width: width, height: width * 128 / 240)
        guard let image = Self.composed(
            page: page,
            backdrop: backdrop,
            watermark: watermark,
            canvas: canvas,
            screen: window?.screen,
        ),
              let tiff = image.tiffRepresentation
        else { return nil }
        return NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
    }

    private func copyResult() {
        guard let png = resultPNG() else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setData(png, forType: .png)
        NotificationCenter.default.post(name: BrowserCaptureToastView.didCopyNotification, object: png)
        onFinish()
    }

    /// Save…: a PNG where the save panel says.
    private func saveResult() {
        guard let window, let png = resultPNG() else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.nameFieldStringValue = defaultFileName
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            do {
                try png.write(to: url, options: .atomic)
                self?.onFinish()
            } catch {
                NSApp.presentError(error)
            }
        }
    }
}

// MARK: - BrowserPortraitHueSlider

/// A rainbow track between a gray and a black swatch. The knob's position is the
/// backdrop's hue; the swatches give a plain backdrop.
private final class BrowserPortraitHueSlider: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    var onChange: () -> Void = {}

    private var value: CGFloat = 0.85
    private var plain: BrowserPortraitBackdrop?

    var backdrop: BrowserPortraitBackdrop { plain ?? .hue(value) }

    private var track: NSRect { NSRect(x: 32, y: 7, width: max(bounds.width - 64, 0), height: 12) }

    override func draw(_: NSRect) {
        NSColor(white: 0.25, alpha: 1).setFill()
        NSBezierPath(ovalIn: NSRect(x: 4, y: 5, width: 16, height: 16)).fill()
        NSColor.black.setFill()
        NSBezierPath(ovalIn: NSRect(x: bounds.width - 20, y: 5, width: 16, height: 16)).fill()
        let stops = stride(from: 0.0, through: 1.0, by: 0.1).map {
            NSColor(hue: $0, saturation: 0.6, brightness: 1, alpha: 1)
        }
        NSGradient(colors: stops)?.draw(
            in: NSBezierPath(roundedRect: track, xRadius: 6, yRadius: 6),
            angle: 0,
        )
        NSColor.white.setFill()
        let x = track.minX + track.width * value - 12
        NSBezierPath(ovalIn: NSRect(x: x, y: 1, width: 24, height: 24)).fill()
    }

    override func mouseDown(with event: NSEvent) { update(event) }
    override func mouseDragged(with event: NSEvent) { update(event) }

    private func update(_ event: NSEvent) {
        let x = convert(event.locationInWindow, from: nil).x
        if x < 24 {
            plain = .gray
        } else if x > bounds.width - 24 {
            plain = .black
        } else {
            plain = nil
            value = min(max((x - track.minX) / max(track.width, 1), 0), 1)
        }
        needsDisplay = true
        onChange()
    }
}
