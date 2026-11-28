// BrowserSidebarTodayGroupHeader.swift

import AppKit

// MARK: - BrowserSidebarTodayGroupHeader

/// A Tidy Tabs group's heading in Today: its name in the secondary text
/// color, with Ungroup and Archive in its menu.
final class BrowserSidebarTodayGroupHeader: NSView {
    // MARK: Lifecycle

    override init(frame: NSRect) {
        super.init(frame: frame)
        label.font = .systemFont(ofSize: 13, weight: .semibold)
        label.textColor = BrowserChromeColors.secondaryText
        label.lineBreakMode = .byTruncatingTail
        addSubview(label)
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityIdentifier("browser.sidebar.today-group")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    nonisolated static let height: CGFloat = 34

    var menuProvider: (() -> NSMenu)?

    override var isFlipped: Bool { true }

    static func menu(onUngroup: @escaping () -> Void, onArchive: @escaping () -> Void) -> NSMenu {
        let menu = BrowserNativeMenus.menu()
        BrowserNativeMenus.add(BrowserStrings.sidebarUngroupTabs, to: menu, action: onUngroup)
        BrowserNativeMenus.add(BrowserStrings.sidebarArchiveGroupTabs, to: menu, action: onArchive)
        return menu
    }

    func update(title: String) {
        guard label.stringValue != title else { return }
        label.stringValue = title
        setAccessibilityLabel(title)
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let inset = BrowserChromeLayout.sidebarRowHorizontalPadding + 2
        label.frame = NSRect(x: inset, y: bounds.height - 24, width: max(bounds.width - inset * 2, 0), height: 17)
    }

    override func menu(for _: NSEvent) -> NSMenu? {
        menuProvider?()
    }

    // MARK: Private

    private let label = NSTextField(labelWithString: "")
}
