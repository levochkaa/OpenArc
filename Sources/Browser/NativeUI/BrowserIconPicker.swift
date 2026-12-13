// BrowserIconPicker.swift

import AppKit

// MARK: - BrowserIconPickerViewController

/// Chooses an icon for a Space, folder or tab: an Emoji tab with search and
/// categories, and an Icon tab of symbols.
final class BrowserIconPickerViewController: NSViewController, NSSearchFieldDelegate {
    // MARK: Private

    private static let size = NSSize(width: 272, height: 272)
    /// The skin tone the Emoji tab shows its people and hands in, kept for the next picker.
    private static let skinToneKey = "browser.settings.emojiSkinTone"

    // MARK: Internal

    var onPick: (String) -> Void = { _ in }

    private let tabs = BrowserIconPickerTabs(titles: [BrowserStrings.iconPickerEmoji, BrowserStrings.iconPickerIcon])
    private let search = NSSearchField()
    private let scroll = NSScrollView()
    private let grid = BrowserIconPickerGrid()
    private let categoryBar = BrowserIconPickerRootView()
    private let toneButton = BrowserIconPickerToneButton()
    private let toneStrip = BrowserIconPickerToneStrip(choices: coreIconSkinToneChoices())
    private var sectionOffsets = [CGFloat]()

    private var skinTone: Int {
        get { min(max(UserDefaults.standard.integer(forKey: Self.skinToneKey), 0), toneStrip.choices.count - 1) }
        set { UserDefaults.standard.set(newValue, forKey: Self.skinToneKey) }
    }

    override func loadView() {
        let root = BrowserIconPickerRootView(frame: NSRect(origin: .zero, size: Self.size))
        view = root
        preferredContentSize = Self.size
        tabs.frame = NSRect(x: 83, y: 14, width: 106, height: 24)
        tabs.onChange = { [weak self] _ in self?.showSelectedTab() }
        root.addSubview(tabs)
        search.frame = NSRect(x: 8, y: 46, width: Self.size.width - 16 - 30, height: 26)
        search.placeholderString = BrowserStrings.iconPickerSearch
        search.delegate = self
        search.focusRingType = .default
        search.setAccessibilityIdentifier("browser.icon-picker.search")
        root.addSubview(search)
        // Skin Tone: the hand in the chosen tone beside the search field; it shows the six tones over the field.
        toneButton.frame = NSRect(x: Self.size.width - 34, y: 46, width: 26, height: 26)
        toneButton.setAccessibilityIdentifier("browser.icon-picker.skin-tone")
        toneButton.onAction = { [weak self] in self?.setToneStripShown(true) }
        root.addSubview(toneButton)
        toneStrip.frame = NSRect(x: 8, y: 46, width: Self.size.width - 16, height: 26)
        toneStrip.isHidden = true
        toneStrip.onPick = { [weak self] tone in
            self?.skinTone = tone
            self?.setToneStripShown(false)
            self?.reloadEmoji()
        }
        root.addSubview(toneStrip)
        scroll.frame = NSRect(x: 0, y: 76, width: Self.size.width, height: Self.size.height - 76 - 36)
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.documentView = grid
        grid.onPick = { [weak self] in self?.onPick($0) }
        root.addSubview(scroll)
        categoryBar.frame = NSRect(x: 8, y: Self.size.height - 36, width: Self.size.width - 16, height: 36)
        root.addSubview(categoryBar)
        for (index, category) in BrowserSpaceIconCatalog.emojiCategories.enumerated() {
            let button = BrowserIconPickerCategoryButton(symbol: category.symbol)
            button.frame = NSRect(x: CGFloat(index) * (categoryBar.frame.width / 8), y: 4, width: 31, height: 28)
            button.onAction = { [weak self] in self?.scrollToCategory(index) }
            categoryBar.addSubview(button)
        }
        showSelectedTab()
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        if tabs.selectedIndex == 0 { view.window?.makeFirstResponder(search) }
    }

    func controlTextDidChange(_: Notification) { reloadEmoji() }

    private func showSelectedTab() {
        let isEmoji = tabs.selectedIndex == 0
        search.isHidden = !isEmoji
        toneButton.isHidden = !isEmoji
        toneStrip.isHidden = true
        categoryBar.isHidden = !isEmoji
        scroll.frame = isEmoji
            ? NSRect(x: 0, y: 76, width: Self.size.width, height: Self.size.height - 76 - 36)
            : NSRect(x: 0, y: 44, width: Self.size.width, height: Self.size.height - 44)
        if isEmoji {
            reloadEmoji()
        } else {
            grid.setItems(BrowserSpaceIconCatalog.systemImageNames, width: scroll.contentSize.width)
            sectionOffsets = []
        }
        scroll.documentView?.scroll(.zero)
    }

    private func reloadEmoji() {
        let query = search.stringValue.trimmingCharacters(in: .whitespaces).lowercased()
        let categories = BrowserSpaceIconCatalog.emojiCategories
        let tone = UInt8(skinTone)
        toneButton.emoji = toneStrip.choices[Int(tone)]
        toneStrip.selected = Int(tone)
        var names = [String]()
        var offsets = [CGFloat]()
        for category in categories {
            offsets.append(BrowserIconPickerGrid.rowOrigin(forItem: names.count))
            names += category.emoji
                .filter { query.isEmpty || BrowserSpaceIconCatalog.searchName(ofEmoji: $0).contains(query) }
                .map { BrowserIconImage.name(emoji: coreIconEmojiWithSkinTone(emoji: $0, tone: tone)) }
        }
        sectionOffsets = offsets
        grid.setItems(names, width: scroll.contentSize.width)
    }

    private func setToneStripShown(_ shown: Bool) {
        toneStrip.isHidden = !shown
        search.isHidden = shown
        toneButton.isHidden = shown
        if !shown { view.window?.makeFirstResponder(search) }
    }

    private func scrollToCategory(_ index: Int) {
        guard sectionOffsets.indices.contains(index) else { return }
        scroll.documentView?.scroll(NSPoint(x: 0, y: sectionOffsets[index]))
    }
}

// MARK: - BrowserIconPickerRootView

private final class BrowserIconPickerRootView: NSView {
    override var isFlipped: Bool { true }
}

// MARK: - BrowserIconPickerTabs

/// The Emoji and Icon switch.
private final class BrowserIconPickerTabs: NSView {
    override var isFlipped: Bool { true }

    // MARK: Internal

    var onChange: (Int) -> Void = { _ in }
    private(set) var selectedIndex = 0

    // MARK: Private

    private let titles: [String]

    init(titles: [String]) {
        self.titles = titles
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.tabGroup)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func draw(_: NSRect) {
        NSColor.white.withAlphaComponent(0.11).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
        let width = bounds.width / CGFloat(max(titles.count, 1))
        for (index, title) in titles.enumerated() {
            let cell = NSRect(x: CGFloat(index) * width, y: 0, width: width, height: bounds.height)
            if index == selectedIndex {
                NSColor.controlAccentColor.setFill()
                NSBezierPath(roundedRect: cell, xRadius: 6, yRadius: 6).fill()
            }
            let attributes: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 13),
                .foregroundColor: NSColor.white.withAlphaComponent(index == selectedIndex ? 1 : 0.85),
            ]
            let size = (title as NSString).size(withAttributes: attributes)
            (title as NSString).draw(
                at: NSPoint(x: cell.midX - size.width / 2, y: cell.midY - size.height / 2),
                withAttributes: attributes,
            )
        }
    }

    override func mouseDown(with event: NSEvent) {
        let x = convert(event.locationInWindow, from: nil).x
        let index = min(max(Int(x / (bounds.width / CGFloat(max(titles.count, 1)))), 0), titles.count - 1)
        guard index != selectedIndex else { return }
        selectedIndex = index
        needsDisplay = true
        onChange(index)
    }
}

// MARK: - BrowserIconPickerGrid

/// Eight icons a row; the one under the pointer lights up.
final class BrowserIconPickerGrid: NSView {
    // MARK: Private

    private static let columns = 8
    private static let rowHeight: CGFloat = 31
    private static let columnWidth: CGFloat = 31
    private static let leading: CGFloat = 12.5

    override var isFlipped: Bool { true }

    // MARK: Internal

    var onPick: (String) -> Void = { _ in }

    private var items = [String]()
    private var images = [Int: NSImage]()
    private var tracking: NSTrackingArea?
    private var hovered: Int?

    override func draw(_ dirtyRect: NSRect) {
        for index in visibleItemRange(in: dirtyRect) {
            let cell = cellRect(index)
            if index == hovered {
                NSColor.white.withAlphaComponent(0.11).setFill()
                NSBezierPath(roundedRect: cell, xRadius: 4, yRadius: 4).fill()
            }
            guard let image = image(index) else { continue }
            let size = image.size
            let rect = NSRect(
                x: cell.midX - size.width / 2,
                y: cell.midY - size.height / 2,
                width: size.width,
                height: size.height,
            )
            if image.isTemplate {
                NSGraphicsContext.saveGraphicsState()
                NSColor.white.set()
                let tinted = NSImage(size: size, flipped: false) { bounds in
                    image.draw(in: bounds)
                    NSColor.white.set()
                    bounds.fill(using: .sourceAtop)
                    return true
                }
                tinted.draw(
                    in: rect,
                    from: .zero,
                    operation: .sourceOver,
                    fraction: 1,
                    respectFlipped: true,
                    hints: nil,
                )
                NSGraphicsContext.restoreGraphicsState()
            } else {
                image.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            }
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(area)
        tracking = area
    }

    override func mouseMoved(with event: NSEvent) { setHovered(itemIndex(at: event)) }
    override func mouseExited(with _: NSEvent) { setHovered(nil) }

    override func mouseUp(with event: NSEvent) {
        if let index = itemIndex(at: event) { onPick(items[index]) }
    }

    static func rowOrigin(forItem index: Int) -> CGFloat {
        CGFloat(index / columns) * rowHeight
    }

    func setItems(_ names: [String], width: CGFloat) {
        items = names
        images.removeAll()
        hovered = nil
        let rows = (names.count + Self.columns - 1) / Self.columns
        frame = NSRect(x: 0, y: 0, width: width, height: CGFloat(rows) * Self.rowHeight + 8)
        needsDisplay = true
    }

    private func cellRect(_ index: Int) -> NSRect {
        NSRect(
            x: Self.leading + CGFloat(index % Self.columns) * Self.columnWidth,
            y: 4 + CGFloat(index / Self.columns) * Self.rowHeight,
            width: 30,
            height: 30,
        )
    }

    private func visibleItemRange(in rect: NSRect) -> Range<Int> {
        let first = max(Int((rect.minY - 4) / Self.rowHeight), 0) * Self.columns
        let last = min((Int((rect.maxY - 4) / Self.rowHeight) + 1) * Self.columns, items.count)
        return first < last ? first..<last : 0..<0
    }

    private func image(_ index: Int) -> NSImage? {
        if let image = images[index] { return image }
        let name = items[index]
        let isEmoji = BrowserIconImage.emoji(from: name) != nil
        let image = BrowserIconImage.image(named: name, pointSize: isEmoji ? 22 : 14)
        images[index] = image
        return image
    }

    private func itemIndex(at event: NSEvent) -> Int? {
        let point = convert(event.locationInWindow, from: nil)
        let column = Int((point.x - Self.leading) / Self.columnWidth)
        let row = Int((point.y - 4) / Self.rowHeight)
        let index = row * Self.columns + column
        guard point.x >= Self.leading, point.y >= 4, column < Self.columns, items.indices.contains(index) else {
            return nil
        }
        return index
    }

    private func setHovered(_ index: Int?) {
        guard index != hovered else { return }
        hovered = index
        needsDisplay = true
    }
}

// MARK: - BrowserIconPickerCategoryButton

private final class BrowserIconPickerCategoryButton: NSView {
    var onAction: () -> Void = {}

    init(symbol: String) {
        // At its size from the start: the symbol's view grows with the button, and one sized under a button of no
        // size grew past it, its symbol off the button's middle.
        super.init(frame: NSRect(x: 0, y: 0, width: 31, height: 28))
        let image = NSImageView()
        image.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 13, weight: .regular))
        image.contentTintColor = NSColor.white.withAlphaComponent(0.7)
        image.autoresizingMask = [.width, .height]
        image.frame = bounds
        addSubview(image)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func hitTest(_ point: NSPoint) -> NSView? { frame.contains(point) ? self : nil }
    override func mouseUp(with _: NSEvent) { onAction() }
}

// MARK: - BrowserIconPickerToneButton

/// The hand in the chosen skin tone beside the search field.
private final class BrowserIconPickerToneButton: NSView {
    override var isFlipped: Bool { true }

    var onAction: () -> Void = {}
    var emoji = "" {
        didSet { needsDisplay = true }
    }

    private var tracking: NSTrackingArea?
    private var isHovered = false {
        didSet { needsDisplay = true }
    }

    override func draw(_: NSRect) {
        if isHovered {
            NSColor.white.withAlphaComponent(0.11).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
        }
        BrowserIconPickerToneStrip.drawEmoji(emoji, in: bounds, pointSize: 16)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(area)
        tracking = area
    }

    override func mouseEntered(with _: NSEvent) { isHovered = true }
    override func mouseExited(with _: NSEvent) { isHovered = false }
    override func mouseUp(with _: NSEvent) { onAction() }
}

// MARK: - BrowserIconPickerToneStrip

/// The six skin tones over the search field: none, then light to dark; the chosen one lit.
private final class BrowserIconPickerToneStrip: NSView {
    override var isFlipped: Bool { true }

    let choices: [String]
    var onPick: (Int) -> Void = { _ in }
    var selected = 0 {
        didSet { needsDisplay = true }
    }

    init(choices: [String]) {
        self.choices = choices
        super.init(frame: .zero)
        setAccessibilityIdentifier("browser.icon-picker.skin-tones")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func draw(_: NSRect) {
        NSColor(white: 0.106, alpha: 1).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: bounds.height / 2, yRadius: bounds.height / 2).fill()
        for (index, emoji) in choices.enumerated() {
            let cell = cell(index)
            if index == selected {
                NSColor.white.withAlphaComponent(0.11).setFill()
                NSBezierPath(roundedRect: cell.insetBy(dx: 3, dy: 2), xRadius: 6, yRadius: 6).fill()
            }
            Self.drawEmoji(emoji, in: cell, pointSize: 16)
        }
    }

    override func mouseUp(with event: NSEvent) {
        let x = convert(event.locationInWindow, from: nil).x
        let index = Int(x / (bounds.width / CGFloat(max(choices.count, 1))))
        guard choices.indices.contains(index) else { return }
        onPick(index)
    }

    static func drawEmoji(_ emoji: String, in rect: NSRect, pointSize: CGFloat) {
        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: pointSize)]
        let size = (emoji as NSString).size(withAttributes: attributes)
        (emoji as NSString).draw(
            at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2),
            withAttributes: attributes,
        )
    }

    private func cell(_ index: Int) -> NSRect {
        let width = bounds.width / CGFloat(max(choices.count, 1))
        return NSRect(x: CGFloat(index) * width, y: 0, width: width, height: bounds.height)
    }
}

// MARK: - BrowserIconPickerPresenter

/// Shows the picker in a transient popover beside an anchor.
@MainActor final class BrowserIconPickerPresenter {
    static let shared = BrowserIconPickerPresenter()

    private var popover: BrowserNativePopover?

    /// Opens where the pointer is, which is where the menu that asked for it was.
    func showAtPointer(onPick: @escaping (String) -> Void) {
        // A context menu of a window in the background leaves the app inactive, without a key or main window: the
        // window under the pointer, else the frontmost one that can be main, takes the picker.
        let pointer = NSEvent.mouseLocation
        let shown = NSApp.orderedWindows.filter { $0.isVisible && $0.canBecomeMain }
        guard let window = NSApp.keyWindow ?? NSApp.mainWindow ?? shown.first(where: { $0.frame.contains(pointer) })
            ?? shown.first,
            let view = window.contentView
        else { return }
        var point = view.convert(window.convertPoint(fromScreen: pointer), from: nil)
        point.x = min(max(point.x, view.bounds.minX), view.bounds.maxX - 1)
        point.y = min(max(point.y, view.bounds.minY), view.bounds.maxY - 1)
        let rect = NSRect(x: point.x, y: point.y, width: 1, height: 1)
        show(relativeTo: rect, of: view, edge: view.isFlipped ? .maxY : .minY, onPick: onPick)
    }

    func show(relativeTo rect: NSRect, of view: NSView, edge: NSRectEdge, onPick: @escaping (String) -> Void) {
        popover?.performClose(nil)
        let picker = BrowserIconPickerViewController()
        let next = BrowserNativePopover()
        picker.onPick = { [weak next] name in
            onPick(name)
            next?.performClose(nil)
        }
        next.behavior = .transient
        next.contentViewController = picker
        next.appearance = NSAppearance(named: .darkAqua)
        popover = next
        next.show(relativeTo: rect, of: view, preferredEdge: edge)
    }
}
