// BrowserBoostDescriptionSheet.swift

import AppKit

// MARK: - BrowserBoostDescriptionSheet

/// New Boost from Description: kinds of Boosts to start from, then examples
/// and a field for the request; Apple Intelligence writes the Boost and its
/// editor opens with the code.
@MainActor final class BrowserBoostDescriptionSheet: NSViewController {
    // MARK: Private

    private let model: BrowserChromeModel
    private let host: String
    private let stack = NSStackView()
    private let field = NSTextField()
    private let status = BrowserNativeControls.label("", size: 12, color: .secondaryLabelColor, wraps: true)
    private let spinner = NSProgressIndicator()
    private var idea: BrowserBoostIdea?
    private var task: Task<Void, Never>?

    init(model: BrowserChromeModel, host: String) {
        self.model = model
        self.host = host
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func loadView() {
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 10
        stack.edgeInsets = NSEdgeInsets(top: 22, left: 22, bottom: 18, right: 22)
        stack.translatesAutoresizingMaskIntoConstraints = false
        stack.widthAnchor.constraint(equalToConstant: 400).isActive = true
        field.placeholderString = BrowserStrings.boostDescriptionPlaceholder
        field.setAccessibilityIdentifier("browser.boost-description.field")
        spinner.style = .spinning
        spinner.controlSize = .small
        view = stack
        showIdeas()
    }

    // MARK: Internal

    static func present(model: BrowserChromeModel, host: String, in window: NSWindow) {
        let controller = BrowserBoostDescriptionSheet(model: model, host: host)
        let sheet = NSWindow(contentViewController: controller)
        sheet.styleMask = [.titled]
        sheet.title = BrowserStrings.boostDescriptionTitle
        window.beginSheet(sheet)
    }

    private func fill(_ views: [NSView]) {
        NSAnimationContext.runAnimationGroup { _ in
            for view in stack.arrangedSubviews {
                stack.removeArrangedSubview(view)
                view.removeFromSuperview()
            }
            for view in views {
                stack.addArrangedSubview(view)
                view.translatesAutoresizingMaskIntoConstraints = false
                view.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -44).isActive = true
            }
        }
        // Each step has its own height: the sheet follows it.
        stack.layoutSubtreeIfNeeded()
        if let sheet = view.window {
            sheet.setContentSize(stack.fittingSize)
        }
    }

    private func header(_ title: String, _ detail: String, symbol: String) -> [NSView] {
        let icon = NSImageView(image: NSImage(systemSymbolName: symbol, accessibilityDescription: nil) ?? NSImage())
        icon.symbolConfiguration = .init(pointSize: 26, weight: .regular)
        icon.contentTintColor = .controlAccentColor
        return [
            icon,
            BrowserNativeControls.label(title, size: 17, weight: .bold),
            BrowserNativeControls.label(detail, color: .secondaryLabelColor, wraps: true),
        ]
    }

    private func showIdeas() {
        idea = nil
        var views = header(
            BrowserStrings.boostDescriptionTitle,
            BrowserStrings.boostDescriptionIntro(host),
            symbol: "wand.and.stars",
        )
        for idea in BrowserBoostIdea.all {
            views.append(BrowserBoostIdeaRow(idea: idea) { [weak self] in self?.show(idea) })
        }
        views.append(field)
        views.append(status)
        views.append(buttons(back: false))
        fill(views)
        status.isHidden = true
        if let unavailable = BrowserIntelligence.currentAvailability().message {
            status.stringValue = unavailable
            status.isHidden = false
        }
    }

    private func show(_ idea: BrowserBoostIdea) {
        self.idea = idea
        var views = header(idea.title, idea.subtitle, symbol: idea.symbol)
        for example in idea.examples {
            let button = BrowserActionButton(example) { [weak self] in self?.field.stringValue = example }
            button.bezelStyle = .recessed
            button.alignment = .left
            views.append(button)
        }
        views.append(field)
        views.append(status)
        views.append(buttons(back: true))
        fill(views)
        status.isHidden = true
        view.window?.makeFirstResponder(field)
    }

    private func buttons(back: Bool) -> NSView {
        let cancel = BrowserActionButton(BrowserStrings.pageWatchCancel) { [weak self] in self?.close() }
        cancel.keyEquivalent = "\u{1b}"
        let create = BrowserActionButton(BrowserStrings.boostDescriptionCreate) { [weak self] in self?.create() }
        create.keyEquivalent = "\r"
        create.isEnabled = BrowserIntelligence.currentAvailability().isAvailable
        var views: [NSView] = [spinner, NSView(), cancel, create]
        if back {
            let backButton = BrowserActionButton(BrowserStrings.boostDescriptionBack) { [weak self] in
                self?.showIdeas()
            }
            views.insert(backButton, at: 0)
        }
        spinner.isHidden = true
        return BrowserNativeControls.stack(views, orientation: .horizontal, spacing: 8)
    }

    private func create() {
        let request = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !request.isEmpty, task == nil else {
            view.window?.makeFirstResponder(field)
            return
        }
        spinner.isHidden = false
        spinner.startAnimation(nil)
        status.stringValue = BrowserStrings.boostDescriptionWorking
        status.isHidden = false
        task = Task { @MainActor [weak self] in
            guard let self else { return }
            let error = await model.writeBoost(request: request, host: host)
            task = nil
            spinner.stopAnimation(nil)
            spinner.isHidden = true
            if let error {
                status.stringValue = error
            } else {
                close()
                _ = model.editCurrentSiteBoost()
            }
        }
    }

    private func close() {
        task?.cancel()
        guard let sheet = view.window else { return }
        sheet.sheetParent?.endSheet(sheet)
    }
}

// MARK: - BrowserBoostIdeaRow

/// A kind of Boost: its symbol, name and what it is for, with an arrow.
private final class BrowserBoostIdeaRow: BrowserNativePressableView {
    init(idea: BrowserBoostIdea, action: @escaping () -> Void) {
        super.init(frame: .zero)
        cornerRadius = 10
        strokeWidth = 0
        let icon =
            NSImageView(image: NSImage(systemSymbolName: idea.symbol, accessibilityDescription: nil) ?? NSImage())
        icon.symbolConfiguration = .init(pointSize: 18, weight: .medium)
        icon.contentTintColor = .controlAccentColor
        let title = BrowserNativeControls.label(idea.title, weight: .semibold)
        let subtitle = BrowserNativeControls.label(idea.subtitle, size: 11, color: .secondaryLabelColor)
        let arrow = NSImageView(image: NSImage(systemSymbolName: "chevron.right", accessibilityDescription: nil)
            ?? NSImage())
        arrow.contentTintColor = .tertiaryLabelColor
        let text = BrowserNativeControls.stack([title, subtitle], spacing: 1)
        let row = BrowserNativeControls.stack([icon, text, NSView(), arrow], orientation: .horizontal, spacing: 12)
        row.edgeInsets = NSEdgeInsets(top: 8, left: 10, bottom: 8, right: 10)
        // Every kind keeps its own height: room the sheet has to spare stays out of the rows.
        row.setHuggingPriority(.defaultHigh, for: .vertical)
        addSubview(row)
        row.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor),
            row.trailingAnchor.constraint(equalTo: trailingAnchor),
            row.topAnchor.constraint(equalTo: topAnchor),
            row.bottomAnchor.constraint(equalTo: bottomAnchor),
            icon.widthAnchor.constraint(equalToConstant: 24),
        ])
        onClick = { _ in action() }
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(idea.title)
        interactionChanged()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func hitTest(_ point: NSPoint) -> NSView? {
        frame.contains(point) ? self : nil
    }

    override func interactionChanged() {
        super.interactionChanged()
        fillColor = isHovered ? .quaternaryLabelColor : .quaternaryLabelColor.withAlphaComponent(0.35)
    }
}
