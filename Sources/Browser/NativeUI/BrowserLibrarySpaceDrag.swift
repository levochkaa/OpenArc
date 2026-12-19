// BrowserLibrarySpaceDrag.swift

import CoreGraphics

/// A Space's card held in the Library's strip of cards: the place it would take if let
/// go there, and the places the other cards show at to make room for it. The Rust core
/// (`library`) finds both, for the GPUI shell too.
struct BrowserLibrarySpaceDrag {
    enum Phase {
        /// The card follows the pointer.
        case dragging
        /// Let go, the card is on its way to its place.
        case settling
    }

    let spaceID: String
    /// The Spaces as the drag found them. Another order ends the drag.
    let order: [String]
    /// The card's place when it was picked up.
    let from: Int
    /// Where in the card it is held, from the card's corner.
    let grab: CGPoint
    var phase = Phase.dragging
    /// The pointer in the strip's document.
    private(set) var pointer: CGPoint
    /// The place the card would take; none where it may not be dropped.
    private(set) var target: Int?

    /// The place each Space shows at while the card is held, in `order`: the others make
    /// room at its place, or stay where they were where it may not be dropped.
    var places: [Int] {
        coreLibrarySpacePlaces(
            count: UInt32(order.count),
            from: UInt32(from),
            to: UInt32(target ?? from),
        ).map(Int.init)
    }

    init(spaceID: String, order: [String], from: Int, grab: CGPoint, pointer: CGPoint) {
        self.spaceID = spaceID
        self.order = order
        self.from = from
        self.grab = grab
        self.pointer = pointer
        self.target = from
    }

    /// Follows the pointer; `accepted` is whether it is over the strip. Returns whether
    /// the card took a new place.
    mutating func move(to pointer: CGPoint, accepted: Bool, strip: CoreSpaceStrip) -> Bool {
        self.pointer = pointer
        let old = target
        target = accepted
            ? coreLibrarySpaceDropPlace(strip: strip, x: pointer.x, previous: old.map(UInt32.init)).map(Int.init)
            : nil
        return target != nil && target != old
    }
}
