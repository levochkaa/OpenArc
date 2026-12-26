// BrowserPageWebView.swift

import WebKit

// MARK: - BrowserPageWebView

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
    /// The room left between a field brought back and the keyboard.
    private static let fieldMargin: CGFloat = 20

    /// What the status bar and the browser's bar cover of the page.
    var coveredInsets = UIEdgeInsets.zero {
        didSet {
            guard coveredInsets != oldValue else { return }
            var barMoved = oldValue
            barMoved.bottom = coveredInsets.bottom
            updateScrollInsets(followsBar: barMoved == coveredInsets)
        }
    }

    /// What the page adds to the system's adjustment. Only the bottom, as a
    /// rule: the system turns the rest along with the screen, and the page
    /// keeps its place.
    private var addedInsets = UIEdgeInsets.zero

    private var needsKeyboardReload = false
    private var keyboardReload: Task<Void, Never>?

    /// The part of the page that has the keyboard, when it does.
    private var focusedView: UIView? { scrollView.subviews.first(where: \.isFirstResponder) }

    private var restingEnd: CGFloat {
        scrollView.contentSize.height + scrollView.adjustedContentInset.bottom - scrollView.bounds.height
    }

    override init(frame: CGRect, configuration: WKWebViewConfiguration) {
        super.init(frame: frame, configuration: configuration)
        guard #available(iOS 26,*) else { return }
        scrollView.contentInsetAdjustmentBehavior = .always
        NotificationCenter.default.addObserver(
            self, selector: #selector(keyboardDidShow), name: UIResponder.keyboardDidShowNotification, object: nil,
        )
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        if #available(iOS 26,*) { updateScrollInsets(followsBar: false) }
    }

    /// Whether a keyboard's frame is on its side: taller than wide, which no keyboard is.
    static func isKeyboardOnItsSide(_ frame: CGRect) -> Bool { frame.height > frame.width }

    /// Takes up the insets that full screen held back.
    func refreshScrollInsets() { updateScrollInsets(followsBar: false) }

    /// Unfolding or folding iPhone Duo with the keyboard up, the system ends
    /// with a frame turned on its side, and WebKit makes room for a keyboard as
    /// tall as the screen. Loading the keyboard again brings its real frame,
    /// once the system has sent all of those it sends while the screen turns.
    @objc private func keyboardDidShow(_ notification: Notification) {
        guard let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect,
              focusedView != nil else { return }
        if Self.isKeyboardOnItsSide(frame) { needsKeyboardReload = true }
        guard needsKeyboardReload else { return }
        keyboardReload?.cancel()
        keyboardReload = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard !Task.isCancelled, let self else { return }
            needsKeyboardReload = false
            guard let focusedView else { return }
            focusedView.reloadInputViews()
            await revealFocusedField()
        }
    }

    /// Brings back the field that went off the screen with the wrong frame.
    private func revealFocusedField() async {
        let script = """
        (() => {
            const field = document.activeElement?.getBoundingClientRect();
            return field ? [field.x + scrollX, field.y + scrollY, field.width, field.height] : [];
        })()
        """
        guard let field = try? await evaluateJavaScript(script, contentWorld: .defaultClient) as? [Double],
              field.count == 4 else { return }
        let zoom = scrollView.zoomScale
        let rect = CGRect(x: field[0] * zoom, y: field[1] * zoom, width: field[2] * zoom, height: field[3] * zoom)
            .insetBy(dx: 0, dy: -Self.fieldMargin)
        // An editor taller than the space over the keyboard stays where it is.
        guard rect.height <= scrollView.bounds.inset(by: scrollView.adjustedContentInset).height else { return }
        scrollView.scrollRectToVisible(rect, animated: true)
    }

    private func updateScrollInsets(followsBar: Bool) {
        guard !isInElementFullscreen else { return }
        let safe = safeAreaInsets
        // With the bar off the screen the page's end still rests above the home indicator.
        var added = UIEdgeInsets(top: 0, left: 0, bottom: max(0, coveredInsets.bottom - safe.bottom), right: 0)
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

// MARK: - WKWebView

extension WKWebView {
    /// Whether an element of the page fills the screen, or is on its way in or
    /// out. WebKit then moves the page into a window of its own with insets of
    /// its own, and shows and hides the clock with every touch. Setting the
    /// browser's insets meanwhile shifts the page under the finger, and a
    /// player's buttons stop answering where they are drawn.
    var isInElementFullscreen: Bool {
        if #available(iOS 16,*) { return fullscreenState != .notInFullscreen }
        return false
    }
}
