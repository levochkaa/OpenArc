// BrowserLinkPreviewCard.swift

import AppKit

// MARK: - BrowserLinkPreviewCard

/// A 5-Second Preview beside the pointer: the site, the page's title, its
/// main point and key facts. Bars pulse while the summary is written.
final class BrowserLinkPreviewCard: NSView {
    // MARK: Lifecycle

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        appearance = NSAppearance(named: .aqua)
        surface.cornerRadius = 12
        surface.fillColor = .white
        surface.strokeColor = NSColor.black.withAlphaComponent(0.08)
        surface.strokeWidth = 1
        shadow = {
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.25)
            shadow.shadowBlurRadius = 18
            shadow.shadowOffset = NSSize(width: 0, height: -6)
            return shadow
        }()
        addSubview(surface)
        host.font = .systemFont(ofSize: 11, weight: .medium)
        host.textColor = NSColor.black.withAlphaComponent(0.5)
        host.lineBreakMode = .byTruncatingTail
        badge.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .semibold))
        badge.contentTintColor = NSColor.black.withAlphaComponent(0.35)
        for label in [title, headline, failure] {
            label.maximumNumberOfLines = label === title ? 2 : 4
            label.lineBreakMode = .byWordWrapping
            label.cell?.truncatesLastVisibleLine = true
        }
        title.font = .systemFont(ofSize: 14, weight: .semibold)
        title.textColor = .black
        headline.font = .systemFont(ofSize: 13)
        headline.textColor = NSColor.black.withAlphaComponent(0.85)
        failure.font = .systemFont(ofSize: 12)
        failure.textColor = NSColor.black.withAlphaComponent(0.5)
        failure.stringValue = BrowserStrings.maxPreviewFailed
        for view in [favicon, host, badge, title, headline, failure] as [NSView] {
            surface.addSubview(view)
        }
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.max.link-preview")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    static let width: CGFloat = 348

    var onHoverChanged: (Bool) -> Void = { _ in }
    var onClick: () -> Void = {}

    override var isFlipped: Bool { true }

    /// The height the content needs at `width`.
    private(set) var preferredHeight: CGFloat = 120

    func show(_ preview: BrowserLinkPreview) {
        favicon.update(
            url: BrowserFaviconCache.pageIconURL(forPageURLString: preview.url.absoluteString),
            pageURLString: preview.url.absoluteString,
        )
        host.stringValue = preview.url.host.map(BrowserURLDisplayFormatter.hostDisplayString(forHost:)) ?? ""
        title.stringValue = preview.title ?? ""
        title.isHidden = preview.title == nil
        switch preview.phase {
        case .loading:
            headline.isHidden = true
            failure.isHidden = true
            setPoints([])
            setLoading(true)
            setAccessibilityLabel(BrowserStrings.maxPreviewLoading)
        case let .ready(summary):
            setLoading(false)
            failure.isHidden = true
            headline.isHidden = false
            headline.stringValue = summary.headline
            setPoints(summary.points)
            setAccessibilityLabel(([preview.title ?? "", summary.headline] + summary.points).joined(separator: ". "))
        case .failed:
            setLoading(false)
            headline.isHidden = true
            setPoints([])
            failure.isHidden = false
            setAccessibilityLabel(BrowserStrings.maxPreviewFailed)
        }
        preferredHeight = measure()
        needsLayout = true
    }

    override func layout() {
        super.layout()
        surface.frame = bounds
        _ = place()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(
            rect: bounds,
            options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect],
            owner: self,
        ))
    }

    override func mouseEntered(with _: NSEvent) { onHoverChanged(true) }
    override func mouseExited(with _: NSEvent) { onHoverChanged(false) }
    override func mouseDown(with _: NSEvent) {}
    override func mouseUp(with _: NSEvent) { onClick() }

    // MARK: Private

    private static let inset: CGFloat = 14

    private let surface = BrowserNativeSurface()
    private let favicon = BrowserFaviconNSView()
    private let host = NSTextField(labelWithString: "")
    private let badge = NSImageView()
    private let title = NSTextField(wrappingLabelWithString: "")
    private let headline = NSTextField(wrappingLabelWithString: "")
    private let failure = NSTextField(wrappingLabelWithString: "")
    private var pointLabels = [NSTextField]()
    private var loadingBars = [BrowserNativeSurface]()
    private var pulse: Timer?
    private var pulsePhase = 0.0

    private func setPoints(_ points: [String]) {
        pointLabels.forEach { $0.removeFromSuperview() }
        pointLabels = points.map { point in
            let label = NSTextField(wrappingLabelWithString: "")
            label.attributedStringValue = Self.bullet(point)
            label.maximumNumberOfLines = 3
            label.cell?.truncatesLastVisibleLine = true
            surface.addSubview(label)
            return label
        }
    }

    private static func bullet(_ text: String) -> NSAttributedString {
        let paragraph = NSMutableParagraphStyle()
        paragraph.headIndent = 12
        paragraph.tabStops = [NSTextTab(textAlignment: .left, location: 12)]
        paragraph.lineBreakMode = .byWordWrapping
        return NSAttributedString(string: "•\t\(text)", attributes: [
            .font: NSFont.systemFont(ofSize: 12),
            .foregroundColor: NSColor.black.withAlphaComponent(0.72),
            .paragraphStyle: paragraph,
        ])
    }

    private func setLoading(_ loading: Bool) {
        if loading, loadingBars.isEmpty {
            loadingBars = (0 ..< 3).map { _ in
                let bar = BrowserNativeSurface()
                bar.cornerRadius = 4
                bar.strokeWidth = 0
                bar.fillColor = NSColor.black.withAlphaComponent(0.07)
                surface.addSubview(bar)
                return bar
            }
            pulse = Timer.scheduledTimer(withTimeInterval: 1 / 30, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.advancePulse() }
            }
        } else if !loading {
            pulse?.invalidate()
            pulse = nil
            loadingBars.forEach { $0.removeFromSuperview() }
            loadingBars = []
        }
    }

    private func advancePulse() {
        pulsePhase += 1 / 30
        for (index, bar) in loadingBars.enumerated() {
            let wave = (sin((pulsePhase - Double(index) * 0.18) * .pi * 1.4) + 1) / 2
            bar.fillColor = NSColor.black.withAlphaComponent(0.05 + 0.06 * wave)
        }
    }

    private func measure() -> CGFloat {
        place(measuring: true)
    }

    /// Lays out top to bottom and answers the height used.
    @discardableResult private func place(measuring: Bool = false) -> CGFloat {
        let inset = Self.inset
        let width = Self.width - inset * 2
        var y = inset
        if !measuring {
            favicon.frame = NSRect(x: inset, y: y, width: 14, height: 14)
            badge.frame = NSRect(x: Self.width - inset - 14, y: y, width: 14, height: 14)
            host.frame = NSRect(x: inset + 20, y: y - 1, width: width - 40, height: 16)
        }
        y += 22
        func put(_ label: NSTextField, spacing: CGFloat) {
            guard !label.isHidden else { return }
            let height = ceil(label.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: width, height: 1000)).height ?? 16)
            if !measuring {
                label.frame = NSRect(x: inset, y: y, width: width, height: height)
            }
            y += height + spacing
        }
        put(title, spacing: 6)
        put(headline, spacing: 8)
        for label in pointLabels {
            put(label, spacing: 4)
        }
        put(failure, spacing: 4)
        if !loadingBars.isEmpty {
            for (index, bar) in loadingBars.enumerated() {
                let barWidth = width * [1, 0.92, 0.6][index]
                if !measuring {
                    bar.frame = NSRect(x: inset, y: y, width: barWidth, height: 10)
                }
                y += 18
            }
        }
        return ceil(y - 4 + inset)
    }
}
