// BrowserRecentlyClosedMenu.swift

import AppKit

// MARK: - BrowserRecentlyClosedMenu

/// The latest closed tabs from the Archive, newest first: Archive › Recently
/// Closed and a long press on New Tab. Choosing one opens it again where it was.
@MainActor enum BrowserRecentlyClosedMenu {
    static func items(for model: BrowserChromeModel?, limit: Int = 12) -> [NSMenuItem] {
        let entries = model?.recentlyClosedTabs(limit: limit) ?? []
        guard let model, !entries.isEmpty else {
            let empty = NSMenuItem(title: BrowserStrings.menuRecentlyClosedEmpty, action: nil, keyEquivalent: "")
            empty.isEnabled = false
            return [empty]
        }
        return entries.map { entry in
            let urlString = entry.tab.urlString
            let address = BrowserCommandSuggestion.address(for: urlString) ?? urlString
            let title = entry.title?.isEmpty == false ? entry.title! : address
            let item = BrowserNativeMenuItem(title) { [weak model] in
                _ = model?.reopenRecentlyClosedTab(id: entry.id)
            }
            item.toolTip = urlString
            // A copy: the cache's own picture keeps its size.
            let icon = (faviconURL(for: urlString)
                .flatMap { BrowserFaviconCache.shared.image(for: $0) }?
                .copy() as? NSImage) ?? NSImage(systemSymbolName: "globe", accessibilityDescription: nil)
            icon?.size = NSSize(width: 16, height: 16)
            item.image = icon
            return item
        }
    }

    /// A menu of them, with its heading, for a long press.
    static func menu(for model: BrowserChromeModel?) -> NSMenu {
        let menu = NSMenu(title: BrowserStrings.menuRecentlyClosed)
        menu.autoenablesItems = false
        menu.addItem(.browserSectionHeader(title: BrowserStrings.menuRecentlyClosed))
        for item in items(for: model) {
            menu.addItem(item)
        }
        return menu
    }

    private static func faviconURL(for urlString: String) -> URL? {
        guard let url = URL(string: urlString), let scheme = url.scheme, let host = url.host else { return nil }
        return URL(string: "\(scheme)://\(host)/favicon.ico")
    }
}
