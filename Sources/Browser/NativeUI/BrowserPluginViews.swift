// BrowserPluginViews.swift

import AppKit

// MARK: - BrowserPluginViewPanel

/// A plugin command's view, drawn with OpenArc's own controls from the node tree the core checked. The plugin
/// never draws: actions come back to it as handler ids, and it answers with the tree to show next.
@MainActor final class BrowserPluginViewPanel: NSPanel {
    private static var open = [String: BrowserPluginViewPanel]()

    override var canBecomeMain: Bool { false }

    let plugin: String
    let view: String

    private let stack = NSStackView()
    private var fields = [String: NSControl]()

    private init(plugin: String, view: String, title: String) {
        self.plugin = plugin
        self.view = view
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 420, height: 460),
            styleMask: [.titled, .closable, .resizable, .utilityWindow, .nonactivatingPanel],
            backing: .buffered,
            defer: true,
        )
        self.title = title
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        // A utility panel floats over every app; this one stays with its browser window, behind other apps.
        isFloatingPanel = false
        level = .normal
        // The browser window stays the main one, with its menus; the panel takes keys only for its fields.
        becomesKeyOnlyIfNeeded = true
        setAccessibilityIdentifier("browser.plugin.view.\(plugin).\(view)")
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 6
        stack.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        let document = BrowserPluginFlippedView()
        document.addSubview(stack)
        stack.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: document.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: document.trailingAnchor),
            stack.topAnchor.constraint(equalTo: document.topAnchor),
            stack.bottomAnchor.constraint(equalTo: document.bottomAnchor),
        ])
        scroll.documentView = document
        document.translatesAutoresizingMaskIntoConstraints = false
        document.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor).isActive = true
        contentView = scroll
    }

    /// Shows the view, in its own panel per plugin and view, over `window`, which it then moves and orders with.
    static func show(plugin: String, view: String, title: String, node: CorePluginNode, near window: NSWindow?) {
        let key = "\(plugin)/\(view)"
        let panel = open[key] ?? BrowserPluginViewPanel(plugin: plugin, view: view, title: title)
        open[key] = panel
        panel.update(node)
        if !panel.isVisible, let window {
            let frame = window.frame
            panel.setFrameTopLeftPoint(NSPoint(x: frame.midX - panel.frame.width / 2, y: frame.maxY - 80))
        }
        if let window {
            panel.parent?.removeChildWindow(panel)
            window.addChildWindow(panel, ordered: .above)
        } else {
            panel.orderFront(nil)
        }
    }

    /// The plugin asked to draw the view again.
    static func refresh(plugin: String, view: String) {
        guard let panel = open["\(plugin)/\(view)"], panel.isVisible else { return }
        panel.rerender(handler: nil, args: nil)
    }

    static func close(plugin: String) {
        for (key, panel) in open where panel.plugin == plugin {
            panel.parent?.removeChildWindow(panel)
            panel.orderOut(nil)
            open[key] = nil
        }
    }

    static func itemLabel(_ text: String, size: CGFloat, color: NSColor = .labelColor) -> NSTextField {
        let label = BrowserNativeControls.label(text, size: size, color: color)
        label.maximumNumberOfLines = 1
        label.lineBreakMode = .byTruncatingTail
        return label
    }

    private func update(_ node: CorePluginNode) {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        fields.removeAll()
        add(node, to: stack, depth: 0)
    }

    private func rerender(handler: String?, args: Any?) {
        Task { @MainActor in
            do {
                let node = try await BrowserPlugins.shared.render(
                    plugin: plugin,
                    view: view,
                    handler: handler,
                    args: args,
                )
                update(node)
            } catch {
                let label = BrowserNativeControls.label("\(error)", size: 12, color: .systemRed, wraps: true)
                stack.addArrangedSubview(label)
            }
        }
    }

    private func perform(_ node: CorePluginNode, values: [String: Any]? = nil) {
        if let url = node.openUrl.flatMap(URL.init(string:)) {
            BrowserPlugins.shared.models().first?.openURLInNewTab(url)
        } else if let text = node.copyText {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        } else if let handler = node.handler {
            rerender(handler: handler, args: values)
        }
    }

    private func button(_ node: CorePluginNode, values: (() -> [String: Any])? = nil) -> NSButton {
        let button = BrowserPluginButton(title: node.title.isEmpty ? "Run" : node.title) { [weak self] in
            self?.perform(node, values: values?())
        }
        button.bezelStyle = .rounded
        button.controlSize = .small
        if let icon = node.icon {
            button.image = NSImage(systemSymbolName: icon, accessibilityDescription: nil)
            button.imagePosition = .imageLeading
        }
        return button
    }

    private func add(_ node: CorePluginNode, to container: NSStackView, depth: Int) {
        switch node.kind {
        case "List", "Section":
            if !node.title.isEmpty {
                container.addArrangedSubview(BrowserNativeControls.label(
                    node.title,
                    size: node.kind == "List" ? 13 : 11,
                    weight: .semibold,
                    color: node.kind == "List" ? .labelColor : .secondaryLabelColor,
                ))
            }
            node.children.forEach { add($0, to: container, depth: depth + 1) }
        case "Item":
            let row = NSStackView()
            row.orientation = .horizontal
            row.spacing = 8
            if let icon = node.icon, let image = NSImage(systemSymbolName: icon, accessibilityDescription: nil) {
                row.addArrangedSubview(NSImageView(image: image))
            }
            let texts = NSStackView()
            texts.orientation = .vertical
            texts.alignment = .leading
            texts.spacing = 1
            texts.addArrangedSubview(Self.itemLabel(node.title, size: 13))
            if !node.subtitle.isEmpty {
                texts.addArrangedSubview(Self.itemLabel(
                    node.subtitle,
                    size: 11,
                    color: .secondaryLabelColor,
                ))
            }
            row.addArrangedSubview(texts)
            for panel in node.children where panel.kind == "ActionPanel" {
                for action in panel.children where action.kind == "Action" {
                    row.addArrangedSubview(button(action))
                }
            }
            row.setAccessibilityElement(true)
            row.setAccessibilityRole(.row)
            row.setAccessibilityLabel(node.title)
            container.addArrangedSubview(row)
            // The row keeps the stack's trailing inset too: a long title or subtitle is cut short, its buttons stay
            // in the panel.
            row.widthAnchor
                .constraint(
                    lessThanOrEqualTo: container.widthAnchor,
                    constant: -(container.edgeInsets.left + container.edgeInsets.right),
                )
                .isActive = true
        case "Detail":
            let text = NSTextField(wrappingLabelWithString: "")
            text.attributedStringValue = (try? NSAttributedString(
                markdown: node.text,
                options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace),
            )) ?? NSAttributedString(string: node.text)
            text.preferredMaxLayoutWidth = 390
            container.addArrangedSubview(text)
            node.children.filter { $0.kind == "ActionPanel" }.forEach { add($0, to: container, depth: depth + 1) }
        case "Form":
            node.children.filter { $0.kind != "ActionPanel" }.forEach { add($0, to: container, depth: depth + 1) }
            let values = { [weak self] () -> [String: Any] in
                var values = [String: Any]()
                for (id, control) in self?.fields ?? [:] {
                    values[id] =
                        if let toggle = control as? NSButton {
                            toggle.state == .on
                        } else {
                            control.stringValue
                        }
                }
                return values
            }
            for panel in node.children where panel.kind == "ActionPanel" {
                for action in panel.children where action.kind == "Action" {
                    container.addArrangedSubview(button(action, values: values))
                }
            }
        case "TextField":
            container.addArrangedSubview(BrowserNativeControls.label(node.title, size: 11, color: .secondaryLabelColor))
            let field = NSTextField(string: node.value)
            field.placeholderString = node.placeholder
            field.widthAnchor.constraint(equalToConstant: 380).isActive = true
            fields[node.id ?? node.title] = field
            container.addArrangedSubview(field)
        case "Toggle":
            let toggle = NSButton(checkboxWithTitle: node.title, target: nil, action: nil)
            toggle.state = node.on ? .on : .off
            fields[node.id ?? node.title] = toggle
            container.addArrangedSubview(toggle)
        case "ActionPanel":
            let row = NSStackView()
            row.orientation = .horizontal
            node.children.filter { $0.kind == "Action" }.forEach { row.addArrangedSubview(button($0)) }
            container.addArrangedSubview(row)
        case "Action":
            container.addArrangedSubview(button(node))
        default:
            container.addArrangedSubview(BrowserNativeControls.label(node.text, size: 13, wraps: true))
        }
    }
}

// MARK: - BrowserPluginFlippedView

private final class BrowserPluginFlippedView: NSView {
    override var isFlipped: Bool { true }
}

// MARK: - BrowserPluginButton

/// A push button that runs a closure.
final class BrowserPluginButton: NSButton {
    private let run: () -> Void

    init(title: String, run: @escaping () -> Void) {
        self.run = run
        super.init(frame: .zero)
        self.title = title
        target = self
        action = #selector(press)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    @objc private func press() { run() }
}

// MARK: - BrowserPluginToast

/// A plugin's short message: a small overlay at the bottom of the browser window that fades after a few seconds.
/// It lives in the window's own view tree, so showing it never orders, keys or activates a window.
@MainActor enum BrowserPluginToast {
    private weak static var view: NSView?

    static func show(title: String, text: String, near window: NSWindow?) {
        view?.removeFromSuperview()
        guard let content = window?.contentView else { return }
        let label = BrowserNativeControls.label("\(title): \(text)", size: 13, color: .white)
        let background = NSVisualEffectView()
        background.material = .hudWindow
        background.blendingMode = .withinWindow
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 10
        background.setAccessibilityElement(true)
        background.setAccessibilityRole(.staticText)
        background.setAccessibilityLabel("\(title): \(text)")
        background.setAccessibilityIdentifier("browser.plugin.toast")
        background.addSubview(label)
        content.addSubview(background, positioned: .above, relativeTo: nil)
        for view in [label, background] {
            view.translatesAutoresizingMaskIntoConstraints = false
        }
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: background.leadingAnchor, constant: 14),
            label.trailingAnchor.constraint(equalTo: background.trailingAnchor, constant: -14),
            label.centerYAnchor.constraint(equalTo: background.centerYAnchor),
            background.heightAnchor.constraint(equalToConstant: 36),
            background.widthAnchor.constraint(lessThanOrEqualToConstant: 520),
            background.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            background.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -40),
        ])
        view = background
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak background] in
            background?.removeFromSuperview()
        }
    }
}

// MARK: - BrowserPluginConsentPanel

/// Asks the person to approve what a plugin may do before it first runs. A panel over the browser window rather
/// than a sheet: it neither activates OpenArc nor makes the window key, so a request from the `openarc` tool
/// leaves the front app alone until the person answers.
@MainActor final class BrowserPluginConsentPanel: NSPanel {
    override var canBecomeMain: Bool { false }

    private var answer: ((Bool) -> Void)?

    private init(title: String, lines: [String]) {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 380, height: 10),
            styleMask: [.titled, .nonactivatingPanel],
            backing: .buffered,
            defer: true,
        )
        self.title = title
        isReleasedWhenClosed = false
        becomesKeyOnlyIfNeeded = true
        hidesOnDeactivate = false
        setAccessibilityIdentifier("browser.plugin.consent")
        // The panel's title asks the question; the body lists what the plugin may do.
        let body = BrowserNativeControls.label(lines.map { "• \($0)" }.joined(separator: "\n"), size: 12, wraps: true)
        body.preferredMaxLayoutWidth = 320
        body.widthAnchor.constraint(equalToConstant: 320).isActive = true
        let leave = BrowserPluginButton(title: BrowserStrings.pluginConsentCancel) { [weak self] in
            self?.finish(false)
        }
        let allow = BrowserPluginButton(title: BrowserStrings.pluginConsentAllow) { [weak self] in self?.finish(true) }
        leave.bezelStyle = .rounded
        allow.bezelStyle = .rounded
        allow.keyEquivalent = "\r"
        leave.keyEquivalent = "\u{1b}"
        let buttons = BrowserNativeControls.stack([leave, allow], orientation: .horizontal, spacing: 8)
        let stack = BrowserNativeControls.stack([body, buttons], orientation: .vertical, spacing: 14)
        stack.alignment = .leading
        stack.edgeInsets = NSEdgeInsets(top: 16, left: 20, bottom: 16, right: 20)
        contentView = stack
        setContentSize(stack.fittingSize)
    }

    static func ask(title: String, lines: [String], over window: NSWindow?) async -> Bool {
        await withCheckedContinuation { continuation in
            let panel = BrowserPluginConsentPanel(title: title, lines: lines)
            panel.answer = { approved in
                panel.parent?.removeChildWindow(panel)
                panel.orderOut(nil)
                continuation.resume(returning: approved)
            }
            if let window {
                let frame = window.frame
                panel.setFrameOrigin(NSPoint(
                    x: frame.midX - panel.frame.width / 2,
                    y: frame.midY - panel.frame.height / 2,
                ))
                window.addChildWindow(panel, ordered: .above)
            } else {
                panel.center()
                panel.orderFront(nil)
            }
        }
    }

    private func finish(_ approved: Bool) {
        let answer = answer
        self.answer = nil
        answer?(approved)
    }
}
