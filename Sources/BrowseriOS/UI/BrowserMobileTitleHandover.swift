// BrowserMobileTitleHandover.swift

import CoreGraphics

/// Where the names of the Spaces stand while the pages settle, in pages from the middle. Only the name that leaves and
/// the one that comes take part, however many pages go by between them.
struct BrowserMobileTitleHandover {
    let leaving: String
    let coming: String
    /// How far the leaving name is from the middle when the pages are at `start`.
    let lead: CGFloat
    let start: CGFloat
    let target: CGFloat

    /// How far a Space's name is with the pages at `position`; nil for a name that does not show.
    func distance(of id: String, at position: CGFloat) -> CGFloat? {
        let way = target - start
        let share = way == 0 ? 1 : (position - start) / way
        // Towards where its page comes from.
        let side: CGFloat = way < 0 ? -1 : 1
        if leaving == coming { return id == coming ? lead * (1 - share) : nil }
        if id == coming { return side * (1 - share) }
        return id == leaving ? lead + (-side - lead) * share : nil
    }
}
