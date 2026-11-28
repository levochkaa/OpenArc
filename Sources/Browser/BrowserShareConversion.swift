// BrowserShareConversion.swift

import AppKit
import Foundation

// MARK: - BrowserShareNode

/// A pinned tab or folder about to be shared, with its children in sidebar order.
indirect enum BrowserShareNode: Equatable {
    case tab(title: String?, urlString: String, faviconPNG: Data?)
    case folder(title: String?, icon: String?, children: [BrowserShareNode])
}

// MARK: - BrowserShareConversion

/// Turns a sidebar tree into what a link shares, and a shared Space or folder
/// back into a tree OpenArc adds.
enum BrowserShareConversion {
    // MARK: Internal

    /// Folders inside folders the server keeps; deeper ones give their tabs to the deepest kept folder.
    static let maximumFolderDepth = Int(limits.maximumFolderDepth)
    static let maximumItems = Int(limits.maximumItems)
    /// A favicon or icon PNG larger than this is left out.
    static let maximumImageBytes = Int(limits.maximumImageBytes)
    static let faviconSide: CGFloat = 32
    static let iconSide: CGFloat = 64
    static let maximumQuoteLength = 2000
    /// Copy URL as Quote waits this long for the server before copying the page link.
    static let quotePublishTimeout = 5.0

    // MARK: Private

    private static let limits = coreShareLimits()

    /// The tree depth first, each item naming its folder by index. Tabs that are
    /// not web pages stay out.
    static func items(from nodes: [BrowserShareNode]) -> [BrowserShareItem] {
        let favicons = nodes.flatMap(\.favicons)
        return coreShareItems(nodes: nodes.map(\.core)).map { BrowserShareItem($0, favicons: favicons) }
    }

    /// The tree a shared list describes, for adding it.
    static func importedNodes(from items: [BrowserShareItem]) -> [BrowserImportedSidebar.Node] {
        coreShareImportedNodes(items: items.map(\.core)).map(BrowserImportedSidebar.Node.init)
    }

    /// A shared Space as another browser's Space, for the sidebar import.
    static func importedSpace(from content: BrowserSharedContent) -> BrowserImportedSidebar.Space {
        let space = coreShareImportedSpace(
            title: content.title,
            icon: content.icon,
            colors: content.colors,
            items: content.items.map(\.core),
        )
        return BrowserImportedSidebar.Space(
            title: space.title,
            icon: space.icon,
            pinned: space.pinned.map(BrowserImportedSidebar.Node.init),
            theme: space.theme.flatMap(BrowserSpaceTheme.init),
        )
    }

    /// A shared folder as one folder holding its tree.
    static func importedFolder(from content: BrowserSharedContent) -> BrowserImportedSidebar.Node {
        BrowserImportedSidebar.Node(
            coreShareImportedFolder(title: content.title, icon: content.icon, items: content.items.map(\.core)),
        )
    }

    /// `#RRGGBB` for a theme color.
    static func hex(_ color: BrowserSpaceTheme.Color) -> String {
        coreShareHex(red: color.red, green: color.green, blue: color.blue)
    }

    /// What a Space's icon name shares: its emoji, or its symbol name.
    static func sharedIcon(_ systemImageName: String) -> String? {
        coreShareSharedIcon(systemImageName: systemImageName)
    }

    /// An image drawn into a square PNG, nil when it would be too large to share.
    static func png(_ image: NSImage, side: CGFloat) -> Data? {
        guard let resized = BrowserImageThumbnailer.resizedImage(image, fitting: CGSize(width: side, height: side)),
              let cgImage = resized.cgImage(forProposedRect: nil, context: nil, hints: nil),
              let data = NSBitmapImageRep(cgImage: cgImage).representation(using: .png, properties: [:]),
              data.count <= maximumImageBytes
        else { return nil }
        return data
    }

    /// The page draws the icon on the Space's first color, or on its tile
    /// without one: blue on the tile, cream on a dark color, ink on a light one.
    static func iconInk(onColors colors: [String]) -> NSColor {
        guard let first = colors.first, let luminance = luminance(hex: first) else {
            return NSColor(srgbRed: 0x31 / 255, green: 0x39 / 255, blue: 0xFB / 255, alpha: 1)
        }
        return luminance < 0.4
            ? NSColor(srgbRed: 1, green: 0xFA / 255, blue: 0xDD / 255, alpha: 1)
            : NSColor(srgbRed: 0x1B / 255, green: 0x1D / 255, blue: 0x3A / 255, alpha: 1)
    }

    /// Relative luminance of `#RRGGBB`.
    static func luminance(hex: String) -> Double? {
        coreShareLuminance(hex: hex)
    }

    static func isWebAddress(_ urlString: String) -> Bool {
        coreShareIsWebAddress(url: urlString)
    }
}

extension BrowserShareNode {
    /// The images stay here; the core only weighs them.
    var core: CoreShareNode {
        switch self {
        case .tab(let title, let urlString, let faviconPNG):
            .tab(title: title, urlString: urlString, faviconBytes: faviconPNG.map { UInt32(clamping: $0.count) })
        case .folder(let title, let icon, let children):
            .folder(title: title, icon: icon, children: children.map(\.core))
        }
    }

    /// The favicons of this node's tabs, depth first.
    var favicons: [Data?] {
        switch self {
        case .tab(_, _, let faviconPNG): [faviconPNG]
        case .folder(_, _, let children): children.flatMap(\.favicons)
        }
    }
}
