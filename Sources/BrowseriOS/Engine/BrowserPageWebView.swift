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
/// Full Width on iPhone Duo goes without it: WebKit lays a page out clear of
/// the insets the system adjusts for, and a strip as wide as the camera's
/// corner stayed empty beside the page. There the page makes room for the
/// keyboard itself.
///
/// Before iOS 26 a page has no obscured insets of its own, and the engine sets
/// the scroll view's instead.
final class BrowserPageWebView: WKWebView {
    /// The room left between a field brought back and the keyboard.
    private static let fieldMargin: CGFloat = 20

    /// What WebKit covers the insets above and below the page with, in the color of what the page pins there.
    private static let fillClass: AnyClass? = NSClassFromString("WKColorExtensionView")

    /// What the status bar and the browser's bar cover of the page.
    var coveredInsets = UIEdgeInsets.zero {
        didSet {
            guard coveredInsets != oldValue else { return }
            var barMoved = oldValue
            barMoved.bottom = coveredInsets.bottom
            updateScrollInsets(followsBar: barMoved == coveredInsets)
        }
    }

    /// Whether the page holds something at its bottom edge, whose color then belongs under the bar.
    var hasPinnedBottom = false {
        didSet { if hasPinnedBottom != oldValue { updateFills() } }
    }

    /// Whether the page takes the whole screen, beside the camera too.
    var isFullWidth = { BrowserMobileTabLayout.isFullWidth }

    private var scrollObservation: NSKeyValueObservation?
    private var isFillCheckScheduled = false

    /// What the page adds to the system's adjustment. Only the bottom: the
    /// system turns the rest along with the screen, and the page keeps its
    /// place.
    private var addedBottom: CGFloat = 0
    /// How much of the page the keyboard covers.
    private var keyboardHeight: CGFloat = 0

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
        self.scrollObservation = scrollView.observe(\.contentOffset) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.pageScrolled() }
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(keyboardDidShow), name: UIResponder.keyboardDidShowNotification, object: nil,
        )
        NotificationCenter.default.addObserver(
            self, selector: #selector(keyboardWillChange), name: UIResponder.keyboardWillChangeFrameNotification,
            object: nil,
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

    /// WebKit takes a header that sticks to the top for one pinned to the bottom as it passes that edge, and leaves
    /// either fill in place after the header has gone: a solid strip instead of the page. So the one at the bottom
    /// shows only over what the page holds there, and the one at the top never does, for the browser draws that strip
    /// itself. WebKit shows, hides and colors them on its own; an empty mask keeps one out of sight through all of it.
    private func updateFills() {
        guard let fillClass = Self.fillClass else { return }
        let middle = scrollView.contentOffset.y + scrollView.bounds.height / 2
        for fill in scrollView.subviews where fill.isKind(of: fillClass) && !fill.frame.isEmpty {
            let shows = hasPinnedBottom && fill.frame.midY > middle
            guard (fill.layer.mask == nil) != shows else { continue }
            fill.layer.mask = shows ? nil : CALayer()
        }
    }

    private func pageScrolled() {
        updateFills()
        // A fill comes a little after the scroll that calls for it.
        guard !isFillCheckScheduled else { return }
        isFillCheckScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
            self?.isFillCheckScheduled = false
            self?.updateFills()
        }
    }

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

    @objc private func keyboardWillChange(_ notification: Notification) {
        guard let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect,
              !Self.isKeyboardOnItsSide(frame) else { return }
        keyboardHeight = window.map { covered(by: $0.convert(frame, from: $0.screen.coordinateSpace)) } ?? 0
        if isFullWidth() { updateScrollInsets(followsBar: false) }
    }

    /// The height of the page under a keyboard at `frame` in the window. One that floats covers no edge.
    private func covered(by frame: CGRect) -> CGFloat {
        let own = convert(frame, from: nil)
        return own.maxY >= bounds.maxY ? max(0, bounds.maxY - own.minY) : 0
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
        let isFullWidth = isFullWidth()
        let behavior: UIScrollView.ContentInsetAdjustmentBehavior = isFullWidth ? .never : .always
        // With the bar off the screen the page's end still rests above the home indicator.
        let bottom = max(coveredInsets.bottom, safeAreaInsets.bottom)
        let added = isFullWidth ? max(bottom, keyboardHeight) : bottom - safeAreaInsets.bottom
        guard added != addedBottom || behavior != scrollView.contentInsetAdjustmentBehavior else { return }
        let top = scrollView.adjustedContentInset.top
        let atTop = scrollView.contentOffset.y <= -top
        let atEnd = followsBar && !atTop && !scrollView.isTracking && !scrollView.isDecelerating
            && scrollView.contentOffset.y >= restingEnd - 1
        // Only the difference: the keyboard adds its own height to the same inset.
        var insets = scrollView.contentInset
        insets.bottom += added - addedBottom
        addedBottom = added
        scrollView.contentInsetAdjustmentBehavior = behavior
        scrollView.contentInset = insets
        scrollView.scrollIndicatorInsets = insets
        if atTop {
            let newTop = scrollView.adjustedContentInset.top
            if newTop != top { scrollView.contentOffset.y = -newTop }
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
