// BrowserMobileTabLayout.swift

import UIKit

// MARK: - BrowserMobileTabLayout

enum BrowserMobileTabLayout: String, CaseIterable {
    case cards, grid

    static let didChange = Notification.Name("BrowserMobileTabLayout.didChange")

    /// The folded and open displays share one preference. Window size changes
    /// on rotation and in multitasking, so it cannot determine the default.
    static let isDuo: Bool = {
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

    static let recentKey = "BrowserMobileSettings.moveRecentToEnd"
    static let fullWidthKey = "BrowserMobileSettings.fullWidth"
    static let hidesBarKey = "BrowserMobileSettings.hidesBottomBar"
    static let desktopKey = "BrowserMobileSettings.desktopUnfolded"

    private static let key = "BrowserMobileSettings.tabLayout"

    /// iPhone Duo's pages take the whole screen, under the status bar too, until the person turns it off.
    static var isFullWidth: Bool { isDuo && fullWidth() }

    var title: String {
        switch self {
        case .cards: String(mobile: "Tab Cards")
        case .grid: String(mobile: "Grid")
        }
    }

    static func fullWidth(_ defaults: UserDefaults = .standard) -> Bool {
        defaults.object(forKey: fullWidthKey) as? Bool ?? true
    }

    /// Scrolling down takes the bar off the screen, with no strip left over the home indicator. With VoiceOver or
    /// Switch Control the strip stays: it is the button that brings the bar back.
    @MainActor static func hidesBar(_ defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: hidesBarKey) && !UIAccessibility.isVoiceOverRunning
            && !UIAccessibility.isSwitchControlRunning
    }

    @MainActor static func movesRecent(_ defaults: UserDefaults = .standard) -> Bool {
        defaults.object(forKey: recentKey) as? Bool ?? (current(defaults) == .cards)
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

    init(size: CGSize, insets: UIEdgeInsets, count: Int, isDuo: Bool = BrowserMobileTabLayout.isDuo) {
        let available = max(1, size.width - insets.left - insets.right)
        let gap: CGFloat = available >= 600 ? 24 : 12
        self.gap = gap
        let capacity = isDuo ? (min(size.width, size.height) >= 600 ? 3 : 2) : min(5, max(2, Int(available / 290)))
        let columns = min(max(count, 1), capacity)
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

    /// The line, down the screen, a page dragged up shrinks toward: its top hardly moves as its bottom comes along.
    private static let dragLine: CGFloat = 0.275

    let origin: Origin
    let start: CGPoint
    private(set) var progress: CGFloat = 0
    private(set) var shift: CGFloat = 0
    private(set) var verticalOffset: CGFloat = 0
    private(set) var lateralTravel: CGFloat = 0
    /// One finger drags the page up out of the floating bar's address.
    var isDrag = false

    static func pageStride(scale: CGFloat, width: CGFloat) -> CGFloat {
        width * scale + min(28, width * 0.02)
    }

    /// Let go, a dragged page goes on to the tabs, unless it was hardly moved or heads back down.
    static func dragOpensTabs(travel: CGFloat, velocity: CGFloat) -> Bool {
        velocity < -400 && travel > 8 || travel > 60 && velocity < 250
    }

    mutating func update(scale: CGFloat, center: CGPoint, width: CGFloat, height: CGFloat = 0) {
        switch origin {
        case .selector(let grid):
            progress = max(0, grid ? (scale - 1) / 0.72 : (1 - scale) / 0.52)
        case .page(let index, let count):
            progress = min(1, max(0, (1 - scale) / 0.68))
            // Keep the original point of the page under the moving midpoint.
            // Only actual finger travel, not the offset of the pinch origin,
            // should count as a request to change tabs.
            let scale = 1 - progress * 0.68
            let stride = max(1, Self.pageStride(scale: scale, width: width))
            // At the ends of the row, ignore requests for a missing page
            // without recentering an off-axis pinch.
            let travel = (center.x - start.x) / stride
            let atEdge = travel > 0 ? index == 0 : index == count - 1
            lateralTravel = atEdge ? 0 : travel
            verticalOffset = center.y - start.y + (start.y - height / 2) * (1 - scale)
            let offset = travel + (start.x - width / 2) * (1 - scale) / stride
            shift = offset
        }
    }

    /// The point of the page the finger took stays under it, and the page shrinks as it goes up. Past half its size it
    /// shrinks less and less, and goes on with the finger.
    mutating func drag(to point: CGPoint, width: CGFloat, height: CGFloat) {
        let way = max(start.y - height * Self.dragLine, 1)
        let share = max(start.y - point.y, 0) / way
        let shrink = share <= 0.5 ? share : 0.5 + 0.12 * (1 - exp((0.5 - share) / 0.12))
        let scale = 1 - shrink
        progress = shrink / 0.68
        shift = (point.x - start.x + (start.x - width / 2) * shrink) / max(
            1,
            Self.pageStride(scale: scale, width: width),
        )
        verticalOffset = min(point.y, start.y) - scale * start.y + (scale - 1) * height / 2
    }

    func pageDestination(cancelled: Bool) -> Int? {
        guard case .page(let index, _) = origin else { return nil }
        if cancelled { return index }
        if progress >= 0.66 { return nil }
        if abs(lateralTravel) > 0.12, abs(shift) > 0.42, lateralTravel * shift > 0 {
            return index - (shift > 0 ? 1 : -1)
        }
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
    private(set) var verticalOffset: CGFloat = 0

    private var lastTime: CFTimeInterval?
    private var hold: (time: CFTimeInterval, depth: CGFloat)?
    private var revealTime: CFTimeInterval?
    private var departure: (time: CFTimeInterval, from: CGFloat)?

    mutating func follow(_ motion: BrowserMobileTabPinch, at time: CFTimeInterval) {
        let elapsed = max(0, time - (lastTime ?? time))
        lastTime = time
        let step = 1 - exp(-elapsed / 0.022)
        progress += (motion.progress - progress) * step
        shift += (motion.shift - shift) * step
        verticalOffset += (motion.verticalOffset - verticalOffset) * step

        guard !motion.isDrag else { return }
        // Cross the threshold once. A paused gesture must never leave the
        // adjacent pages stranded halfway between the row and the edge.
        if motion.progress >= 0.66 {
            hold = nil
            if revealTime != nil {
                departure = (time, neighbors)
                revealTime = nil
            }
        } else if revealTime == nil {
            if !(0.24...0.65).contains(motion.progress) {
                hold = nil
            } else if let hold, abs(hold.depth - motion.progress) < 0.055 {
                if time - hold.time >= 0.5 { revealTime = time }
            } else {
                hold = (time, motion.progress)
            }
            // A diagonal pinch can move the midpoint considerably even when
            // the fingers are simply bringing the page down to the grid.
            if abs(motion.lateralTravel) >= max(0.04, 0.35 * motion.progress), (0.12..<0.66).contains(motion.progress) {
                revealTime = time
            }
        }
        if let departure {
            let t = (time - departure.time) * 32
            neighbors = departure.from * (1 + t) * exp(-t)
            if neighbors < 0.001 {
                neighbors = 0
                self.departure = nil
            }
        } else if let revealTime {
            // Both size and position reach half their travel in about 120 ms.
            let t = max(0, time - revealTime) * 14
            neighbors = 1 - (1 + t) * exp(-t)
        }
    }
}
