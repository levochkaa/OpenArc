// BrowserMobilePageMenuSheet.swift

import UIKit

/// A screen the page menu opens over itself, in a sheet that looks like the one of Settings. The back swipe on its
/// first page closes it, which leads back to the menu; on a page pushed later it goes back as usual.
final class BrowserMobilePageMenuSheet: BrowserMobileNavigationController {
    // MARK: Private

    private let backSwipe = UIScreenEdgePanGestureRecognizer()

    override init(rootViewController: UIViewController) {
        super.init(rootViewController: rootViewController)
        overrideUserInterfaceStyle = .dark
        sheetPresentationController?.preferredCornerRadius = 36
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError()
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        let isRightToLeft = view.effectiveUserInterfaceLayoutDirection == .rightToLeft
        backSwipe.edges = isRightToLeft ? .right : .left
        backSwipe.addTarget(self, action: #selector(swipedBack(_:)))
        // The usual gesture is off on the first page, so this one gets its turn only there.
        if let pop = interactivePopGestureRecognizer { backSwipe.require(toFail: pop) }
        view.addGestureRecognizer(backSwipe)
    }

    /// Whether a back swipe that far from its edge, let go at that speed or still held (nil), closes the sheet.
    static func closes(distance: CGFloat, releaseSpeed: CGFloat?) -> Bool {
        distance >= 60 || distance > 0 && (releaseSpeed ?? 0) >= 300
    }

    @objc private func swipedBack(_ gesture: UIScreenEdgePanGestureRecognizer) {
        guard gesture.state == .changed || gesture.state == .ended, viewControllers.count == 1,
              presentedViewController == nil, !isBeingDismissed else { return }
        let direction: CGFloat = gesture.edges == .right ? -1 : 1
        let speed = gesture.state == .ended ? gesture.velocity(in: view).x * direction : nil
        guard Self.closes(distance: gesture.translation(in: view).x * direction, releaseSpeed: speed) else { return }
        // The rest of the swipe belongs to nobody.
        gesture.isEnabled = false
        dismiss(animated: true)
    }
}
