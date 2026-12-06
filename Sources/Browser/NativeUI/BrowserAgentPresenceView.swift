// BrowserAgentPresenceView.swift

import AppKit

// MARK: - BrowserAgentPresenceView

/// A pill at the top of the page while an agent clicks and types in this window: the app it runs in, who it is,
/// and Stop, which turns agent access off. It fades a few seconds after the agent's last action.
final class BrowserAgentPresenceView: NSView {
    // MARK: Internal

    /// Posted by Stop; the app turns agent access off, which ends every agent's connection.
    static let stopNotification = Notification.Name("BrowserAgentPresenceView.stop")

    static let height: CGFloat = 30

    // MARK: Private

    /// How long the pill stays after the last action.
    private static let lingering: TimeInterval = 4
    private static let inset: CGFloat = 10
    private static let spacing: CGFloat = 8
    private static let stopPadding: CGFloat = 10

    override var isFlipped: Bool { true }

    private let surface = BrowserNativeSurface()
    private let icon = NSImageView()
    private let label = BrowserNativeControls.label("", size: 12, weight: .medium)
    private let stop = BrowserNativePressableView()
    private let stopTitle = BrowserNativeControls.label(BrowserStrings.agentPresenceStop, size: 12, weight: .semibold)
    private var shown: BrowserAgentCaller?
    private var hideWork: DispatchWorkItem?
    private var isHiding = false

    var preferredWidth: CGFloat {
        Self.inset + iconWidth + label.intrinsicContentSize.width + Self.spacing * 2
            + stopTitle.intrinsicContentSize.width + Self.stopPadding * 2 + Self.inset / 2
    }

    private var iconWidth: CGFloat {
        icon.image == nil ? 0 : 16 + Self.spacing
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        alphaValue = 0
        isHidden = true
        surface.cornerRadius = Self.height / 2
        addSubview(surface)
        icon.imageScaling = .scaleProportionallyUpOrDown
        label.lineBreakMode = .byTruncatingTail
        stop.cornerRadius = (Self.height - 8) / 2
        stop.wantsLayer = true
        stop.addSubview(stopTitle)
        stop.onClick = { _ in NotificationCenter.default.post(name: Self.stopNotification, object: nil) }
        stop.onHoverChanged = { [weak self] _ in self?.applyColors() }
        stopTitle.alignment = .center
        for view in [icon, label, stop] {
            surface.addSubview(view)
        }
        setAccessibilityIdentifier("browser.agent.presence")
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        stop.setAccessibilityElement(true)
        stop.setAccessibilityRole(.button)
        stop.setAccessibilityIdentifier("browser.agent.presence.stop")
        stop.setAccessibilityLabel(BrowserStrings.agentPresenceStop)
        applyColors()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        surface.frame = bounds
        let iconSize: CGFloat = 16
        var x = Self.inset
        if icon.image != nil {
            icon.frame = NSRect(x: x, y: (bounds.height - iconSize) / 2, width: iconSize, height: iconSize)
            x += iconSize + Self.spacing
        }
        let stopWidth = stopTitle.intrinsicContentSize.width + Self.stopPadding * 2
        let stopX = bounds.width - Self.inset / 2 - stopWidth
        let labelHeight = label.intrinsicContentSize.height
        label.frame = NSRect(
            x: x,
            y: (bounds.height - labelHeight) / 2,
            width: max(stopX - Self.spacing - x, 0),
            height: labelHeight,
        )
        stop.frame = NSRect(x: stopX, y: 4, width: stopWidth, height: bounds.height - 8)
        let titleHeight = stopTitle.intrinsicContentSize.height
        stopTitle.frame = NSRect(x: 0, y: (stop.bounds.height - titleHeight) / 2, width: stopWidth, height: titleHeight)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    /// Shows `caller` acting, or keeps the pill up while it goes on acting.
    func show(_ caller: BrowserAgentCaller) {
        hideWork?.cancel()
        if caller != shown {
            shown = caller
            icon.image = caller.icon
            label.stringValue = BrowserStrings.agentPresenceTitle(caller.title)
            setAccessibilityLabel(label.stringValue)
            needsLayout = true
        }
        if isHidden || isHiding {
            isHiding = false
            isHidden = false
            NSAnimationContext.runAnimationGroup { context in
                context.duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 0.2
                animator().alphaValue = 1
            }
        }
        let work = DispatchWorkItem { [weak self] in self?.hide() }
        hideWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.lingering, execute: work)
    }

    func hide() {
        hideWork?.cancel()
        hideWork = nil
        guard !isHidden else { return }
        isHiding = true
        NSAnimationContext.runAnimationGroup { context in
            context.duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 0.3
            animator().alphaValue = 0
        } completionHandler: { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.isHiding else { return }
                self.isHiding = false
                self.isHidden = true
            }
        }
    }

    private func applyColors() {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        surface.fillColor = dark ? NSColor(white: 0.16, alpha: 0.96) : NSColor(white: 1, alpha: 0.96)
        surface.strokeColor = NSColor(white: dark ? 1 : 0, alpha: 0.12)
        label.textColor = .labelColor
        let red = NSColor.systemRed
        stop.fillColor = red.withAlphaComponent(stop.isHovered ? 0.22 : 0.12)
        stopTitle.textColor = red
        layer?.shadowColor = NSColor.black.cgColor
        layer?.shadowOpacity = dark ? 0.4 : 0.16
        layer?.shadowRadius = 8
        layer?.shadowOffset = CGSize(width: 0, height: -2)
    }
}
