// BrowserPluginViews.swift

import AppKit

// MARK: - BrowserPluginViewPanel

/// A plugin command's view, drawn with OpenArc's own controls from the node tree the core checked. The plugin
/// never draws: actions come back to it as handler ids, and it answers with the tree to show next.
@MainActor final class BrowserPluginViewPanel: NSPanel {
    private static var open = [String: BrowserPluginViewPanel]()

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

    /// Shows the view, in its own panel per plugin and view, beside `window`.
    static func show(plugin: String, view: String, title: String, node: CorePluginNode, near window: NSWindow?) {
        let key = "\(plugin)/\(view)"
        let panel = open[key] ?? BrowserPluginViewPanel(plugin: plugin, view: view, title: title)
        open[key] = panel
        panel.update(node)
        if !panel.isVisible, let window {
            let frame = window.frame
            panel.setFrameTopLeftPoint(NSPoint(x: frame.midX - panel.frame.width / 2, y: frame.maxY - 80))
        }
        panel.orderFront(nil)
    }

    /// The plugin asked to draw the view again.
    static func refresh(plugin: String, view: String) {
        guard let panel = open["\(plugin)/\(view)"], panel.isVisible else { return }
        panel.rerender(handler: nil, args: nil)
    }

    static func close(plugin: String) {
        for (key, panel) in open where panel.plugin == plugin {
            panel.orderOut(nil)
            open[key] = nil
        }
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
            texts.addArrangedSubview(BrowserNativeControls.label(node.title, size: 13))
            if !node.subtitle.isEmpty {
                texts.addArrangedSubview(BrowserNativeControls.label(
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

/// A plugin's short message: a small panel at the bottom of the window that fades after a few seconds.
@MainActor enum BrowserPluginToast {
    private static var panel: NSPanel?

    static func show(title: String, text: String, near window: NSWindow?) {
        self.panel?.orderOut(nil)
        let label = BrowserNativeControls.label("\(title): \(text)", size: 13, color: .white)
        label.setAccessibilityIdentifier("browser.plugin.toast")
        let background = NSVisualEffectView()
        background.material = .hudWindow
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 10
        background.addSubview(label)
        label.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: background.leadingAnchor, constant: 14),
            label.trailingAnchor.constraint(equalTo: background.trailingAnchor, constant: -14),
            label.centerYAnchor.constraint(equalTo: background.centerYAnchor),
        ])
        let width = min(label.intrinsicContentSize.width + 28, 520)
        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: width, height: 36),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true,
        )
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.contentView = background
        if let frame = window?.frame {
            panel.setFrameOrigin(NSPoint(x: frame.midX - width / 2, y: frame.minY + 40))
        }
        panel.orderFront(nil)
        self.panel = panel
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) {
            if self.panel === panel {
                panel.orderOut(nil)
                self.panel = nil
            }
        }
    }
}
