// BrowserToolbarConfiguration.swift

import CoreGraphics
import Foundation

// MARK: - BrowserToolbarItem

/// What the top toolbar can hold: its built-in controls, or any browser command.
enum BrowserToolbarItem: Hashable {
    case back
    case forward
    case reload
    case copyLink
    case address
    case flexibleSpace
    case pinnedExtensions
    case splitView
    case siteControls
    case command(BrowserCommandID)

    /// Commands that make sense as a button, in the order the palette shows them.
    static let paletteCommands: [BrowserCommandID] = [
        .newTab, .toggleSidebar, .toggleBookmark, .viewDownloads, .viewLibrary, .openHistory, .findInPage,
        .shareTab, .translatePage, .togglePictureInPicture, .captureArea, .captureFullPage, .capturePortrait,
        .zoomIn, .zoomOut, .resetZoom, .printPage, .savePage, .archiveTab, .togglePinTab, .duplicateTab,
        .newLittleWindow, .newIncognitoWindow, .newWindow, .forceReload, .javaScriptConsole, .networkInspector,
        .inspectElements, .toggleDeveloperMode, .openExtensions, .muteAllTabs, .openSettings, .toggleReader,
        .summarizePage, .toggleSiteDarkMode, .hideDistractingItems, .highlightSelection, .toggleVideoViewer,
        .watchPage, .describeBoost, .showMobileTabs,
    ]

    /// Everything the palette offers, built-in controls first.
    static let palette: [BrowserToolbarItem] =
        [.back, .forward, .reload, .address, .copyLink, .flexibleSpace, .pinnedExtensions, .splitView, .siteControls]
            + paletteCommands.map(BrowserToolbarItem.command)

    private static let commandPrefix = "command:"

    var rawValue: String {
        switch self {
        case .back: "back"
        case .forward: "forward"
        case .reload: "reload"
        case .copyLink: "copyLink"
        case .address: "address"
        case .flexibleSpace: "flexibleSpace"
        case .pinnedExtensions: "pinnedExtensions"
        case .splitView: "splitView"
        case .siteControls: "siteControls"
        case .command(let id): Self.commandPrefix + id.rawValue
        }
    }

    init?(rawValue: String) {
        switch rawValue {
        case "back": self = .back
        case "forward": self = .forward
        case "reload": self = .reload
        case "copyLink": self = .copyLink
        case "address": self = .address
        case "flexibleSpace": self = .flexibleSpace
        case "pinnedExtensions": self = .pinnedExtensions
        case "splitView": self = .splitView
        case "siteControls": self = .siteControls
        default:
            guard rawValue.hasPrefix(Self.commandPrefix),
                  let id = BrowserCommandID(rawValue: String(rawValue.dropFirst(Self.commandPrefix.count)))
            else { return nil }
            self = .command(id)
        }
    }
}

// MARK: - BrowserToolbarConfiguration

struct BrowserToolbarConfiguration: Equatable {
    static let standard = BrowserToolbarConfiguration(storedValues: coreToolbarStandard())

    private(set) var items: [BrowserToolbarItem]

    var storedValues: [String] { items.map(\.rawValue) }

    /// Palette items not on the toolbar. A flexible space stays available.
    var availableItems: [BrowserToolbarItem] {
        Self.items(coreToolbarAvailable(items: storedValues, palette: BrowserToolbarItem.palette.map(\.rawValue)))
    }

    /// Only a flexible space can appear twice (`Core/openarc-core/src/toolbar.rs`).
    init(items: [BrowserToolbarItem]) {
        self.items = Self.items(coreToolbarUnique(items: items.map(\.rawValue)))
    }

    /// Unknown items from a newer or older version are dropped, not fatal.
    init(storedValues: [String]) {
        self.items = Self.items(coreToolbarItems(
            stored: storedValues,
            commands: BrowserCommandID.allCases.map(\.rawValue),
        ))
    }

    /// Places items along a bar: fixed widths in order, and flexible spaces sharing
    /// what remains. Two flexible spaces center what stands between them, as far
    /// as the items on either side allow (`Core/openarc-core/src/toolbar.rs`).
    static func spans(
        for widths: [CGFloat?],
        spacing: CGFloat,
        padding: CGFloat,
        length: CGFloat,
        flexibleMinimum: CGFloat = 0,
    ) -> [(start: CGFloat, width: CGFloat)] {
        coreToolbarSpans(
            widths: widths.map { $0.map(Double.init) },
            spacing: spacing,
            padding: padding,
            length: length,
            flexibleMinimum: flexibleMinimum,
        ).map { (start: CGFloat($0.start), width: CGFloat($0.width)) }
    }

    private static func items(_ values: [String]) -> [BrowserToolbarItem] {
        values.compactMap(BrowserToolbarItem.init(rawValue:))
    }

    // MARK: Layout

    /// Use the same conversion to save a customization made on the mirrored toolbar.
    func mirroringPairs() -> Self {
        var result = self
        result.items = Self.items(coreToolbarMirrorPairs(items: storedValues))
        return result
    }

    /// `index` counts the current items, as the drop indicator shows them.
    mutating func move(from source: Int, to index: Int) {
        items = Self.items(coreToolbarMoving(items: storedValues, from: Int64(source), to: Int64(index)))
    }

    mutating func insert(_ item: BrowserToolbarItem, at index: Int) {
        items = Self.items(coreToolbarInserting(items: storedValues, item: item.rawValue, index: Int64(index)))
    }

    mutating func remove(at index: Int) {
        items = Self.items(coreToolbarRemoving(items: storedValues, index: Int64(index)))
    }
}
