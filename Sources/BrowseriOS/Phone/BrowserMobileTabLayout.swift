// BrowserMobileTabLayout.swift

import UIKit

// MARK: - BrowserMobileTabLayout

enum BrowserMobileTabLayout: String, CaseIterable {
    case automatic, cards, grid

    static let didChange = Notification.Name("BrowserMobileTabLayout.didChange")

    private static let key = "BrowserMobileSettings.tabLayout"

    var title: String {
        switch self {
        case .automatic: BrowserStrings.settingsAppearanceSystem
        case .cards: String(mobile: "Tab Cards")
        case .grid: String(mobile: "Grid")
        }
    }

    static func current(_ defaults: UserDefaults = .standard) -> Self {
        defaults.string(forKey: key).flatMap(Self.init(rawValue:)) ?? .automatic
    }

    func save(in defaults: UserDefaults = .standard) {
        defaults.set(rawValue, forKey: Self.key)
        NotificationCenter.default.post(name: Self.didChange, object: defaults)
    }

    func usesGrid(idiom: UIUserInterfaceIdiom, size: CGSize) -> Bool {
        switch self {
        case .automatic: idiom == .pad || min(size.width, size.height) >= 600
        case .cards: false
        case .grid: true
        }
    }
}

// MARK: - BrowserMobileTabGrid

/// The same frames drive drawing, hit testing and the flights to and from the page.
struct BrowserMobileTabGrid {
    private static let caption: CGFloat = 50

    let contentHeight: CGFloat
    let columns: Int
    let cardSize: CGSize

    private let start: CGPoint
    private let gap: CGFloat

    init(size: CGSize, insets: UIEdgeInsets, count: Int) {
        let available = max(1, size.width - insets.left - insets.right)
        let gap: CGFloat = available >= 600 ? 24 : 12
        self.gap = gap
        let columns = min(max(count, 1), min(5, max(2, Int(available / 290))))
        self.columns = columns
        let cellWidth = max(1, (available - CGFloat(columns + 1) * gap) / CGFloat(columns))
        let width = columns == 1 ? min(cellWidth, available * 0.67) : cellWidth
        let ratio = min(1.4, max(0.72, size.height / max(size.width, 1)))
        // Fit the first two rows on a short phone, including captions and the toolbar.
        let room = size.height - insets.top - insets.bottom - gap - 80
        let rowLimit = available < 600 && columns == 2 ? room / 2 : room
        let height = min((width * ratio).rounded(), max(100, (rowLimit - Self.caption).rounded(.down)))
        self.cardSize = CGSize(width: width, height: height)
        let rows = (count + columns - 1) / columns
        let top = insets.top + gap
        let bottom = insets.bottom + 80
        let total = CGFloat(rows) * (height + Self.caption)
        self.contentHeight = max(size.height, top + total + bottom)
        let span = CGFloat(min(count, columns)) * (width + gap) - gap
        self.start = CGPoint(
            x: insets.left + (available - span) / 2,
            y: top,
        )
    }

    func frame(at index: Int) -> CGRect {
        CGRect(
            x: start.x + CGFloat(index % columns) * (cardSize.width + gap),
            y: start.y + CGFloat(index / columns) * (cardSize.height + Self.caption),
            width: cardSize.width,
            height: cardSize.height,
        )
    }
}
