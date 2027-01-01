// BrowserMobilePanelSurface.swift

import UIKit

/// What search and the page menu lie on between the bar and their place.
final class BrowserMobilePanelSurface: UIView {
    /// Set as the panel closes: a finger on the bar under it is the bar's.
    weak var bar: UIView?

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        if let bar, bar.point(inside: convert(point, to: bar), with: event) { return false }
        return super.point(inside: point, with: event)
    }
}
