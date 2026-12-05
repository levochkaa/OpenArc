// BrowserMaxSettingsViewController.swift

import AppKit
import Combine
import Settings

// MARK: - BrowserMaxSettingsViewController

/// Settings › Max: what the Max features do, one switch per feature, and
/// whether Apple Intelligence can run them on this Mac; below them, the Ask
/// row for the assistant chosen in Settings › Profiles.
final class BrowserMaxSettingsViewController: NSViewController, @MainActor SettingsPane {
    // MARK: Private

    private let preferences: BrowserUserPreferencesStore
    private let intelligence: BrowserIntelligence
    private let scrollView = BrowserNativeScrollingStack()
    private var observations = Set<AnyCancellable>()
    private var updateBindings = [() -> Void]()

    // MARK: Internal

    var paneIdentifier: Settings.PaneIdentifier { .init(BrowserSettingsPane.max.rawValue) }
    var paneTitle: String { BrowserSettingsPane.max.title }
    var toolbarItemIcon: NSImage {
        NSImage(
            systemSymbolName: BrowserSettingsPane.max.systemImageName,
            accessibilityDescription: BrowserSettingsPane.max.title,
        ) ?? NSImage()
    }

    init(preferences: BrowserUserPreferencesStore, intelligence: BrowserIntelligence = .shared) {
        self.preferences = preferences
        self.intelligence = intelligence
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func loadView() {
        let background = BrowserNativeSurface(frame: NSRect(
            x: 0,
            y: 0,
            width: BrowserSettingsLayout.windowWidth,
            height: BrowserSettingsLayout.windowHeight,
        ))
        background.fillColor = .windowBackgroundColor
        NSLayoutConstraint.activate([
            background.widthAnchor.constraint(equalToConstant: BrowserSettingsLayout.windowWidth),
            background.heightAnchor.constraint(equalToConstant: BrowserSettingsLayout.windowHeight),
        ])
        background.setAccessibilityIdentifier("browser.settings.max")
        scrollView.frame = background.bounds
        scrollView.autoresizingMask = [.width, .height]
        background.addSubview(scrollView)
        view = background
        configureContent()
        preferences.objectWillChange
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.syncControls() }
            .store(in: &observations)
        intelligence.$availability
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.syncControls() }
            .store(in: &observations)
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        intelligence.refreshAvailability()
        syncControls()
    }

    private func syncControls() {
        updateBindings.forEach { $0() }
    }

    private func configureContent() {
        let intro = BrowserNativeControls.label(BrowserStrings.maxIntro, size: 13, wraps: true)
        scrollView.setViews([
            BrowserMaxBannerView(),
            BrowserNativeControls.padded(intro, horizontal: 4, vertical: 2),
            availabilityNote(),
            card([enableAllRow(), futureFeaturesRow()]),
            card(BrowserMaxFeature.allCases.map(featureRow)),
            footer(),
            card([askAIRow()]),
        ])
        syncControls()
    }

    /// Shown while Apple Intelligence cannot run the features, with a way to turn it on.
    private func availabilityNote() -> NSView {
        let icon = NSImageView(image: NSImage(
            systemSymbolName: "exclamationmark.triangle.fill",
            accessibilityDescription: nil,
        ) ?? NSImage())
        icon.contentTintColor = .systemOrange
        icon.setContentHuggingPriority(.required, for: .horizontal)
        let message = BrowserNativeControls.label("", size: 12, color: .secondaryLabelColor, wraps: true)
        let button = BrowserActionButton(BrowserStrings.maxOpenAppleIntelligenceSettings) {
            BrowserIntelligence.openSystemSettings()
        }
        button.setAccessibilityIdentifier("browser.settings.max.open-system-settings")
        button.setContentHuggingPriority(.required, for: .horizontal)
        let stack = BrowserNativeControls.stack([icon, message, button], orientation: .horizontal, spacing: 10)
        stack.alignment = .centerY
        let surface = BrowserNativeSurface()
        surface.fillColor = BrowserSettingsLayout.cardFill
        surface.strokeColor = NSColor.systemOrange.withAlphaComponent(0.5)
        surface.strokeWidth = 1
        surface.cornerRadius = BrowserSettingsLayout.cardCornerRadius
        let padded = BrowserNativeControls.padded(stack, horizontal: 14, vertical: 10)
        surface.addSubview(padded)
        padded.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            padded.leadingAnchor.constraint(equalTo: surface.leadingAnchor),
            padded.trailingAnchor.constraint(equalTo: surface.trailingAnchor),
            padded.topAnchor.constraint(equalTo: surface.topAnchor),
            padded.bottomAnchor.constraint(equalTo: surface.bottomAnchor),
        ])
        surface.setAccessibilityIdentifier("browser.settings.max.availability")
        updateBindings.append { [weak self, weak surface, weak message, weak button] in
            guard let self else { return }
            let availability = intelligence.availability
            surface?.isHidden = availability.isAvailable
            message?.stringValue = availability.message ?? ""
            button?.isHidden = availability != .notEnabled
        }
        return surface
    }

    private func enableAllRow() -> NSView {
        let preferences = preferences
        let button = BrowserActionButton(BrowserStrings.maxTurnOnAll) {
            var settings = preferences.maxSettings
            settings.enabledFeatures = settings.allEnabled ? [] : Set(BrowserMaxFeature.allCases)
            preferences.maxSettings = settings
        }
        button.bezelStyle = .push
        button.controlSize = .large
        button.setAccessibilityIdentifier("browser.settings.max.turn-on-all")
        updateBindings.append { [weak button] in
            let allEnabled = preferences.maxSettings.allEnabled
            button?.title = allEnabled ? BrowserStrings.maxTurnOffAll : BrowserStrings.maxTurnOnAll
            button?.bezelColor = allEnabled ? nil : .controlAccentColor
            button?.keyEquivalent = ""
        }
        let badge = BrowserMaxFeaturePicture.badge()
        let title = BrowserNativeControls.label(BrowserStrings.maxEnable, size: 15, weight: .medium)
        let label = BrowserNativeControls.stack([badge, title], orientation: .horizontal, spacing: 10)
        label.alignment = .centerY
        return row(label: label, control: button)
    }

    private func futureFeaturesRow() -> NSView {
        let preferences = preferences
        let control = BrowserActionToggle()
        control.setAccessibilityLabel(BrowserStrings.maxEnableFutureFeatures)
        control.setAccessibilityIdentifier("browser.settings.max.future-features")
        control.onChange = { preferences.maxSettings.enablesFutureFeatures = $0 }
        updateBindings.append { [weak control] in
            control?.state = preferences.maxSettings.enablesFutureFeatures ? .on : .off
        }
        let label = BrowserNativeControls.label(BrowserStrings.maxEnableFutureFeatures, wraps: true)
        return row(label: label, control: control)
    }

    private func featureRow(_ feature: BrowserMaxFeature) -> NSView {
        let preferences = preferences
        let control = BrowserActionToggle()
        control.setAccessibilityLabel(feature.title)
        control.setAccessibilityIdentifier("browser.settings.max.\(feature.rawValue)")
        control.onChange = { isOn in
            if isOn {
                preferences.maxSettings.enabledFeatures.insert(feature)
            } else {
                preferences.maxSettings.enabledFeatures.remove(feature)
            }
        }
        updateBindings.append { [weak control] in
            control?.state = preferences.maxSettings.isEnabled(feature) ? .on : .off
        }
        let title = BrowserNativeControls.label(feature.title, size: 15, weight: .medium)
        let detail = BrowserNativeControls.label(feature.detail, size: 12, color: .secondaryLabelColor, wraps: true)
        let text = BrowserNativeControls.stack([title, detail], spacing: 3)
        let picture = BrowserMaxFeaturePicture(feature: feature)
        let label = BrowserNativeControls.stack([picture, text], orientation: .horizontal, spacing: 14)
        label.alignment = .centerY
        return row(label: label, control: control, vertical: 10)
    }

    /// The command bar's Ask row: it opens the question with the assistant
    /// picked in Settings › Profiles, so it needs no Apple Intelligence and
    /// stays out of Turn On All.
    private func askAIRow() -> NSView {
        let preferences = preferences
        let control = BrowserActionToggle()
        control.setAccessibilityLabel(BrowserStrings.maxAskAI)
        control.setAccessibilityIdentifier("browser.settings.max.ask-ai")
        control.onChange = { preferences.showsAISearchSuggestion = $0 }
        let title = BrowserNativeControls.label(BrowserStrings.maxAskAI, size: 15, weight: .medium)
        let detail = BrowserNativeControls.label("", size: 12, color: .secondaryLabelColor, wraps: true)
        let text = BrowserNativeControls.stack([title, detail], spacing: 3)
        let picture = BrowserMaxFeaturePicture(feature: nil, aiSearchProvider: preferences.aiSearchProvider)
        let label = BrowserNativeControls.stack([picture, text], orientation: .horizontal, spacing: 14)
        label.alignment = .centerY
        updateBindings.append { [weak control, weak detail, weak picture] in
            control?.state = preferences.showsAISearchSuggestion ? .on : .off
            detail?.stringValue = BrowserStrings.maxAskAIDetail(preferences.aiSearchProvider.title)
            picture?.aiSearchProvider = preferences.aiSearchProvider
        }
        return row(label: label, control: control, vertical: 10)
    }

    private func footer() -> NSView {
        let label = BrowserNativeControls.label(
            BrowserStrings.maxPrivacyFooter,
            size: 12,
            color: .secondaryLabelColor,
            wraps: true,
        )
        label.alignment = .center
        return BrowserNativeControls.padded(label, horizontal: 24, vertical: 4)
    }

    private func row(label: NSView, control: NSView, vertical: CGFloat = 8) -> NSView {
        let row = NSView()
        for child in [label, control] {
            row.addSubview(child)
            child.translatesAutoresizingMaskIntoConstraints = false
        }
        control.setContentHuggingPriority(.required, for: .horizontal)
        control.setContentCompressionResistancePriority(.required, for: .horizontal)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: row.leadingAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: control.leadingAnchor, constant: -16),
            label.topAnchor.constraint(equalTo: row.topAnchor, constant: vertical),
            label.bottomAnchor.constraint(equalTo: row.bottomAnchor, constant: -vertical),
            control.trailingAnchor.constraint(equalTo: row.trailingAnchor),
            control.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            row.heightAnchor.constraint(greaterThanOrEqualTo: control.heightAnchor, constant: 12),
        ])
        return row
    }

    /// A rounded, outlined surface around rows, divided as on the other panes.
    private func card(_ rows: [NSView]) -> NSView {
        var divided = [NSView]()
        for (index, row) in rows.enumerated() {
            if index > 0 {
                divided.append(BrowserNativeControls.divider())
            }
            divided.append(row)
        }
        let body = NSStackView()
        body.orientation = .vertical
        body.alignment = .leading
        body.spacing = 0
        BrowserNativeControls.replaceViews(divided, in: body)
        let surface = BrowserNativeSurface()
        surface.fillColor = BrowserSettingsLayout.cardFill
        surface.strokeColor = BrowserSettingsLayout.cardStroke
        surface.strokeWidth = 1
        surface.cornerRadius = BrowserSettingsLayout.cardCornerRadius
        let padded = BrowserNativeControls.padded(
            body,
            horizontal: BrowserSettingsLayout.cardHorizontalPadding,
            vertical: BrowserSettingsLayout.cardVerticalPadding,
        )
        surface.addSubview(padded)
        padded.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            padded.leadingAnchor.constraint(equalTo: surface.leadingAnchor),
            padded.trailingAnchor.constraint(equalTo: surface.trailingAnchor),
            padded.topAnchor.constraint(equalTo: surface.topAnchor),
            padded.bottomAnchor.constraint(equalTo: surface.bottomAnchor),
        ])
        return surface
    }
}

// MARK: - BrowserMaxBannerView

/// The pane's header: the brand's grained blue with a wavy lower edge and
/// the cream word "Max".
final class BrowserMaxBannerView: NSView {
    // MARK: Internal

    static let height: CGFloat = 132

    // MARK: Private

    private static let grain: NSImage = {
        let size = 128
        var pixels = [UInt8](repeating: 0, count: size * size * 4)
        var generator = SystemRandomNumberGenerator()
        for index in stride(from: 0, to: pixels.count, by: 4) {
            let alpha = UInt8.random(in: 0...18, using: &generator)
            pixels[index] = alpha
            pixels[index + 1] = alpha
            pixels[index + 2] = alpha
            pixels[index + 3] = alpha
        }
        let image = pixels.withUnsafeMutableBytes { bytes -> CGImage? in
            CGContext(
                data: bytes.baseAddress,
                width: size,
                height: size,
                bitsPerComponent: 8,
                bytesPerRow: size * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue,
            )?.makeImage()
        }
        return image.map { NSImage(cgImage: $0, size: NSSize(width: size / 2, height: size / 2)) } ?? NSImage()
    }()

    /// Fractions of the field and point sizes of the scattered sparkles.
    private static let sparkles: [(x: CGFloat, y: CGFloat, size: CGFloat)] = [
        (0.06, 0.22, 18), (0.2, 0.68, 26), (0.31, 0.2, 13), (0.69, 0.18, 20),
        (0.8, 0.62, 24), (0.93, 0.3, 15), (0.5, 0.84, 11),
    ]

    override var isFlipped: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = BrowserSettingsLayout.cardCornerRadius
        layer?.masksToBounds = true
        translatesAutoresizingMaskIntoConstraints = false
        heightAnchor.constraint(equalToConstant: Self.height).isActive = true
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel(BrowserStrings.maxBannerAccessibilityLabel)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func draw(_: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
        let waveDepth: CGFloat = 4
        let waveLength: CGFloat = 14
        let fieldBottom = bounds.height - waveDepth * 2
        let field = NSBezierPath()
        field.move(to: .zero)
        field.line(to: NSPoint(x: bounds.width, y: 0))
        field.line(to: NSPoint(x: bounds.width, y: fieldBottom))
        var x = bounds.width
        var up = true
        while x > 0 {
            let next = max(x - waveLength / 2, 0)
            field.curve(
                to: NSPoint(x: next, y: fieldBottom),
                controlPoint1: NSPoint(x: x - waveLength / 6, y: fieldBottom + (up ? -waveDepth : waveDepth)),
                controlPoint2: NSPoint(x: next + waveLength / 6, y: fieldBottom + (up ? -waveDepth : waveDepth)),
            )
            x = next
            up.toggle()
        }
        field.close()
        NSGraphicsContext.saveGraphicsState()
        field.addClip()
        BrowserOnboardingPalette.brandBlue.setFill()
        bounds.fill()
        NSColor(patternImage: Self.grain).setFill()
        bounds.fill(using: .sourceOver)
        drawSparkles()
        drawWordmark(in: NSRect(x: 0, y: 0, width: bounds.width, height: fieldBottom))
        NSGraphicsContext.restoreGraphicsState()
    }

    private func drawSparkles() {
        let color = BrowserOnboardingPalette.cream.withAlphaComponent(0.55)
        for sparkle in Self.sparkles {
            guard let symbol = NSImage(systemSymbolName: "sparkle", accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: sparkle.size, weight: .bold)
                    .applying(.init(paletteColors: [color])))
            else { continue }
            let center = NSPoint(x: bounds.width * sparkle.x, y: (bounds.height - 8) * sparkle.y)
            symbol.draw(
                in: NSRect(
                    x: center.x - symbol.size.width / 2,
                    y: center.y - symbol.size.height / 2,
                    width: symbol.size.width,
                    height: symbol.size.height,
                ),
                from: .zero,
                operation: .sourceOver,
                fraction: 1,
                respectFlipped: true,
                hints: nil,
            )
        }
    }

    private func drawWordmark(in field: NSRect) {
        let base = NSFont.systemFont(ofSize: 56, weight: .heavy)
        let font = base.fontDescriptor.withDesign(.rounded).flatMap { NSFont(descriptor: $0, size: 56) } ?? base
        let title = NSAttributedString(string: BrowserStrings.maxPaneTitle, attributes: [
            .font: font,
            .foregroundColor: BrowserOnboardingPalette.cream,
            .kern: -1,
        ])
        let size = title.size()
        title.draw(at: NSPoint(x: field.midX - size.width / 2, y: field.midY - size.height / 2))
    }
}
