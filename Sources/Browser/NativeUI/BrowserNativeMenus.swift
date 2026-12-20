// BrowserNativeMenus.swift

import AppKit

// MARK: - BrowserNativeMenuItem

@MainActor final class BrowserNativeMenuItem: NSMenuItem {
    // MARK: Private

    private let handler: () -> Void

    init(_ title: String, shortcut: BrowserKeyboardShortcut? = nil, action: @escaping () -> Void) {
        self.handler = action
        super.init(title: title, action: #selector(invoke), keyEquivalent: shortcut?.keyEquivalent ?? "")
        keyEquivalentModifierMask = shortcut?.modifiers ?? []
        target = self
    }

    @available(*, unavailable) required init(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    @objc private func invoke() { handler() }
}

// MARK: - BrowserNativeMenus
