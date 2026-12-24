// BrowserPageWebView.swift

import WebKit

/// A page's web view, which rests with its top below the status bar and its
/// end above the browser's bar.
///
/// The system's own adjustment does neither by itself: WebKit drops it for a
/// page with `viewport-fit=cover` (Google's), which then settled under the
/// status bar after a scroll, and it knows nothing of the bar. It stays on all
/// the same, because only with it does the system make room for the keyboard;
/// the page adds what it leaves out.
///
/// Before iOS 26 a page has no obscured insets of its own, and the engine sets
/// the scroll view's instead.
final class BrowserPageWebView: WKWebView {
    // MARK: Internal

    /// What the status bar and the browser's bar cover of the page.
    var coveredInsets = UIEdgeInsets.zero {
        didSet {
            guard coveredInsets != oldValue else { return }
            var barMoved = oldValue
            barMoved.bottom = coveredInsets.bottom
            updateScrollInsets(followsBar: barMoved == coveredInsets)
        }
    }

    // MARK: Private

    /// What the page adds to the system's adjustment. Only the bottom, as a
    /// rule: the system turns the rest along with the screen, and the page
    /// keeps its place.
    private var addedInsets = UIEdgeInsets.zero

    private var restingEnd: CGFloat {
        scrollView.contentSize.height + scrollView.adjustedContentInset.bottom - scrollView.bounds.height
    }

    override init(frame: CGRect, configuration: WKWebViewConfiguration) {
        super.init(frame: frame, configuration: configuration)
        if #available(iOS 26,*) { scrollView.contentInsetAdjustmentBehavior = .always }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        if #available(iOS 26,*) { updateScrollInsets(followsBar: false) }
    }

    private func updateScrollInsets(followsBar: Bool) {
        let safe = safeAreaInsets
        var added = UIEdgeInsets(top: 0, left: 0, bottom: coveredInsets.bottom - safe.bottom, right: 0)
        if BrowserMobileTabLayout.isFullWidth {
            added.top = -safe.top
            added.left = -safe.left
            added.right = -safe.right
        }
        guard added != addedInsets else { return }
        let atTop = scrollView.contentOffset.y <= -scrollView.adjustedContentInset.top
        let atEnd = followsBar && !atTop && !scrollView.isTracking && !scrollView.isDecelerating
            && scrollView.contentOffset.y >= restingEnd - 1
        // Only the difference: the keyboard adds its own height to the same inset.
        var insets = scrollView.contentInset
        insets.top += added.top - addedInsets.top
        insets.left += added.left - addedInsets.left
        insets.bottom += added.bottom - addedInsets.bottom
        insets.right += added.right - addedInsets.right
        let topChanged = added.top != addedInsets.top
        addedInsets = added
        scrollView.contentInset = insets
        scrollView.scrollIndicatorInsets = insets
        if atTop {
            if topChanged { scrollView.contentOffset.y = -scrollView.adjustedContentInset.top }
        } else if atEnd {
            // The bar comes back over the page's end, and the page makes way for it.
            let end = CGPoint(x: scrollView.contentOffset.x, y: restingEnd)
            scrollView.setContentOffset(end, animated: true)
        }
    }
}
