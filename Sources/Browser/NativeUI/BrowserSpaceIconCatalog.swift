// BrowserSpaceIconCatalog.swift

import AppKit
import os

// MARK: - BrowserSpaceIconCatalog

/// The icons a Space, folder or tab can use: symbols, or any emoji.
enum BrowserSpaceIconCatalog {
    struct EmojiCategory {
        let symbol: String
        let emoji: [String]
    }

    /// Eight columns of seven rows in the picker's Icon tab (`icon_catalog` in the Rust core).
    static let systemImageNames = coreIconSystemImageNames()

    /// Emoji by category, built from Unicode so new ones need no list.
    static let emojiCategories: [EmojiCategory] = coreIconEmojiCategories().map {
        EmojiCategory(symbol: $0.symbol, emoji: $0.emoji)
    }

    /// The words a picker search matches against: an emoji's Unicode names.
    static func searchName(ofEmoji emoji: String) -> String {
        coreIconEmojiSearchName(emoji: emoji)
    }
}

// MARK: - BrowserIconImage

/// Draws an icon name: a symbol, or an emoji stored with a prefix so older
/// versions keep treating the value as a plain string.
enum BrowserIconImage {
    private struct CacheKey: Hashable {
        let name: String
        let pointSize: CGFloat
        let weight: CGFloat
        let description: String?
    }

    /// Images are only read once made, so one instance can be shared across threads.
    private struct CachedImage: @unchecked Sendable {
        let image: NSImage?
    }

    private static let emojiPrefix = "emoji:"

    private static let cache = OSAllocatedUnfairLock(initialState: [CacheKey: CachedImage]())

    static func name(emoji: String) -> String { emojiPrefix + emoji }

    static func emoji(from name: String) -> String? {
        name.hasPrefix(emojiPrefix) ? String(name.dropFirst(emojiPrefix.count)) : nil
    }

    static func isValid(_ name: String) -> Bool {
        emoji(from: name) != nil || NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil
    }

    /// The icon at a size and weight. Sidebar rows ask again on every refresh, so each
    /// image is made once and the same instance is handed out after that.
    static func image(
        named name: String,
        pointSize: CGFloat,
        weight: NSFont.Weight = .regular,
        description: String? = nil,
    ) -> NSImage? {
        let key = CacheKey(name: name, pointSize: pointSize, weight: weight.rawValue, description: description)
        if let cached = cache.withLock({ $0[key] }) {
            return cached.image
        }
        let image: NSImage? =
            if let emoji = emoji(from: name) {
                emojiImage(emoji, pointSize: pointSize)
            } else {
                NSImage(systemSymbolName: name, accessibilityDescription: description)?
                    .withSymbolConfiguration(.init(pointSize: pointSize, weight: weight))
            }
        cache.withLock { $0[key] = CachedImage(image: image) }
        return image
    }

    private static func emojiImage(_ emoji: String, pointSize: CGFloat) -> NSImage {
        let text = emoji as NSString
        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: pointSize)]
        let measured = text.size(withAttributes: attributes)
        let image = NSImage(
            size: NSSize(width: ceil(measured.width), height: ceil(measured.height)),
            flipped: false,
        ) { rect in
            text.draw(in: rect, withAttributes: attributes)
            return true
        }
        image.isTemplate = false
        return image
    }
}
