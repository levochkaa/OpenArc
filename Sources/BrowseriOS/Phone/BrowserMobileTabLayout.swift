// BrowserMobileTabLayout.swift

import UIKit

// MARK: - BrowserMobileTabLayout

enum BrowserMobileTabLayout: String, CaseIterable {
    case cards, grid

    static let didChange = Notification.Name("BrowserMobileTabLayout.didChange")

    private static let key = "BrowserMobileSettings.tabLayout"

    /// The folded and open displays share one preference. Window size changes
    /// on rotation and in multitasking, so it cannot determine the default.
    private static let isDuo: Bool = {
        #if targetEnvironment(simulator)
        ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] == "iPhone19,4"
        #else
        var info = utsname()
        uname(&info)
        return withUnsafeBytes(of: &info.machine) { bytes in
            String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self) == "iPhone19,4"
        }
        #endif
    }()

    var title: String {
        switch self {
        case .cards: String(mobile: "Tab Cards")
        case .grid: String(mobile: "Grid")
        }
    }

    @MainActor static func current(_ defaults: UserDefaults = .standard) -> Self {
        current(defaults, idiom: UIDevice.current.userInterfaceIdiom, isDuo: isDuo)
    }

    static func current(_ defaults: UserDefaults, idiom: UIUserInterfaceIdiom, isDuo: Bool) -> Self {
        defaults.string(forKey: key).flatMap(Self.init(rawValue:)) ?? (idiom == .pad || isDuo ? .grid : .cards)
    }

    func save(in defaults: UserDefaults = .standard) {
        defaults.set(rawValue, forKey: Self.key)
        NotificationCenter.default.post(name: Self.didChange, object: defaults)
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
            y: top + 29,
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

// MARK: - BrowserMobileTabPinch

/// Page and selector gestures have different destinations. Only a pinch that
/// started in the selector can change the stored preference.
struct BrowserMobileTabPinch {
    enum Origin: Equatable {
        case page(index: Int, count: Int)
        case selector(grid: Bool)
    }

    let origin: Origin
    let start: CGPoint
    private(set) var progress: CGFloat = 0
    private(set) var shift: CGFloat = 0

    mutating func update(scale: CGFloat, center: CGPoint, width: CGFloat) {
        switch origin {
        case .selector(let grid):
            progress = max(0, grid ? (scale - 1) / 0.72 : (1 - scale) / 0.52)
        case .page(let index, let count):
            progress = min(1, max(0, (1 - scale) / 0.68))
            // Keep the lateral choice when the fingers spread again.
            let travel = (center.x - start.x) / max(width * 0.56, 1)
            shift = min(index > 0 ? 1 : 0, max(index + 1 < count ? -1 : 0, travel))
        }
    }

    func pageDestination(cancelled: Bool) -> Int? {
        guard case .page(let index, _) = origin else { return nil }
        if cancelled { return index }
        if progress >= 0.66 { return nil }
        if abs(shift) > 0.42 { return index - (shift > 0 ? 1 : -1) }
        return progress >= 0.4 ? nil : index
    }
}

// MARK: - BrowserMobilePageZoom

/// A quick pinch goes straight to the selector. Holding the page partway
/// down or moving it sideways brings the neighboring pages into reach.
struct BrowserMobilePageZoom {
    private(set) var progress: CGFloat = 0
    private(set) var shift: CGFloat = 0
    private(set) var neighbors: CGFloat = 0

    private var lastTime: CFTimeInterval?
    private var hold: (time: CFTimeInterval, depth: CGFloat)?
    private var revealTime: CFTimeInterval?

    mutating func follow(_ motion: BrowserMobileTabPinch, at time: CFTimeInterval) {
        let elapsed = max(0, time - (lastTime ?? time))
        lastTime = time
        let step = 1 - exp(-elapsed / 0.043)
        progress += (motion.progress - progress) * step
        shift += (motion.shift - shift) * step

        if revealTime == nil {
            if !(0.24...0.65).contains(motion.progress) {
                hold = nil
            } else if let hold, abs(hold.depth - motion.progress) < 0.055 {
                if time - hold.time >= 0.14 { revealTime = time }
            } else {
                hold = (time, motion.progress)
            }
            if abs(motion.shift) >= 0.12, motion.progress < 0.66 { revealTime = time }
        }
        if let revealTime {
            let t = min(1, max(0, (time - revealTime) / 0.24))
            neighbors = 1 - pow(1 - t, 3)
        }
    }
}
