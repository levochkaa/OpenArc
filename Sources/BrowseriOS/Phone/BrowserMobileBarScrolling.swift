// BrowserMobileBarScrolling.swift

import CoreGraphics

/// Turns a page's scrolling into the bottom bar's slide: down point for point
/// as the page moves up, and back up as it moves down once it has gone
/// `returnSlack` points that way, so a finger settling does not bring the bar
/// back.
struct BrowserMobileBarScrolling {
    static let returnSlack: CGFloat = 7

    private(set) var lastOffset: CGFloat = 0

    /// How far the page has moved in its current direction.
    private var travel: CGFloat = 0

    /// The bar was called back over a flick that still moves the page.
    private var isLetGo = false

    /// Where a bar let go at `hidden` of its way comes to rest: down from the
    /// middle on, back up whole short of it. It comes back too where the page
    /// has less than the bar's way left (`pageLeft` and `barLeft`, in points):
    /// its end would come down with the bar and take the page along.
    static func rest(hidden: CGFloat, barLeft: CGFloat, pageLeft: CGFloat) -> CGFloat {
        hidden >= 0.5 && pageLeft >= barLeft ? 1 : 0
    }

    /// Starts over at `offset`, as for a newly shown page.
    mutating func reset(offset: CGFloat) {
        lastOffset = offset
        travel = 0
        isLetGo = false
    }

    /// A tap brought the bar back: what is left of a flick moves the page
    /// alone, until the next finger.
    mutating func letGo() { isLetGo = true }

    /// Whether the scrolling moves the bar too: a finger's does, and its
    /// flick's, but not a script's.
    mutating func carriesBar(isTracking: Bool, isDecelerating: Bool) -> Bool {
        if isTracking { isLetGo = false }
        return isTracking || (isDecelerating && !isLetGo)
    }

    /// Records the page's new offset and returns how far it moved. Call it
    /// before moving the bar: the bar changes the page's obscured insets, and
    /// WebKit sets the same offset again from inside that change, which
    /// reports it a second time; that report then moves nothing.
    mutating func offsetChanged(to offset: CGFloat) -> CGFloat {
        let delta = offset - lastOffset
        lastOffset = offset
        return delta
    }

    /// The points the bar slides down (up when negative) for the page moving
    /// `delta` points down its content.
    mutating func barMovement(forPageDelta delta: CGFloat) -> CGFloat {
        guard delta != 0 else { return 0 }
        if delta.sign != travel.sign { travel = 0 }
        travel += delta
        return delta > 0 || travel < -Self.returnSlack ? delta : 0
    }
}
