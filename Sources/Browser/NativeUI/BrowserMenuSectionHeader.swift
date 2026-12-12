// BrowserMenuSectionHeader.swift

import AppKit

extension NSMenuItem {
    /// A section's title in a menu: the system's header from macOS 14, a disabled item before it.
    static func browserSectionHeader(title: String) -> NSMenuItem {
        if #available(macOS 14.0, *) {
            return .sectionHeader(title: title)
        }
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
        return item
    }
}
