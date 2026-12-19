// BrowserWindowChromeLayout.swift

import AppKit

/// Window chrome reserves space for a pinned sidebar on its window edge; a hover
/// sidebar stays above the viewport. The sidebar edge has no content inset,
/// because the sidebar brings its own padding.
struct BrowserWindowChromeLayout {
    let windowSize: CGSize
    let sidebarWidth: CGFloat
    let isSidebarVisible: Bool
    let isHoverSidebarPresented: Bool
    let isOverlayChromeVisible: Bool
    let isFullscreen: Bool
    let showsSiteToolbar: Bool
    let showsBookmarksBar: Bool
    let extensionSidePanelWidth: CGFloat?
    var sidebarPosition = BrowserSidebarPosition.left
    var pageToolbar = false
    var developerToolbarHeight: CGFloat = 0
    /// The chat panel's width while it shows, on the window edge across from the sidebar.
    var chatPanelWidth: CGFloat?
    var isChatOverlay = false
    /// How far the page, its bars and the panels beside it stand away from the sidebar's side,
    /// keeping their sizes: the window's whole width once a Library that needs it has taken it.
    var pageOffset: CGFloat = 0

    var edgeInset: CGFloat { isFullscreen ? 0 : BrowserChromeLayout.browserContentEdgeInset }

    var sidebarReservedWidth: CGFloat { isSidebarVisible ? sidebarWidth : 0 }
    var leadingInset: CGFloat { isSidebarVisible && sidebarPosition == .left ? 0 : edgeInset }
    var trailingInset: CGFloat { isSidebarVisible && sidebarPosition == .right ? 0 : edgeInset }
    var leadingReservedWidth: CGFloat { sidebarPosition == .left ? sidebarReservedWidth : 0 }
    var trailingReservedWidth: CGFloat { sidebarPosition == .right ? sidebarReservedWidth : 0 }
    var chatReservedWidth: CGFloat {
        if isChatOverlay { return 0 }
        // The page already leaves edgeInset on the chat side.
        return chatPanelWidth.map { $0 + BrowserChromeLayout.sidebarOuterPadding - edgeInset } ?? 0
    }

    /// Where the page starts while nothing moves it away.
    var restingContentMinX: CGFloat {
        leadingReservedWidth + leadingInset + (sidebarPosition == .right ? chatReservedWidth : 0)
    }

    var contentMinX: CGFloat { restingContentMinX + pageShift }

    var chromeTopInset: CGFloat {
        if (showsSiteToolbar && !pageToolbar) || showsBookmarksBar {
            max(edgeInset, BrowserChromeLayout.sidebarOuterPadding)
        } else {
            edgeInset
        }
    }

    var siteToolbarReservedHeight: CGFloat {
        if showsSiteToolbar {
            pageToolbar
                ? BrowserChromeLayout.pageToolbarHeight
                : BrowserChromeLayout.siteToolbarHeight + BrowserChromeLayout.bookmarksBarContentGap
        } else {
            0
        }
    }

    var bookmarksBarReservedHeight: CGFloat {
        if showsBookmarksBar {
            BrowserChromeLayout.bookmarksBarHeight + BrowserChromeLayout.bookmarksBarContentGap
        } else {
            0
        }
    }

    var contentMinY: CGFloat {
        chromeTopInset + siteToolbarReservedHeight + bookmarksBarReservedHeight + developerToolbarHeight
    }

    var extensionReservedWidth: CGFloat {
        extensionSidePanelWidth.map { $0 + BrowserChromeLayout.sidebarOuterPadding } ?? 0
    }

    var barWidth: CGFloat {
        let chat = sidebarPosition == .left ? chatReservedWidth : 0
        return max(
            windowSize.width - restingContentMinX - trailingInset - trailingReservedWidth - chat
                - extensionReservedWidth,
            0,
        )
    }

    var contentFrame: CGRect {
        CGRect(
            x: contentMinX,
            y: contentMinY,
            width: barWidth,
            height: max(windowSize.height - contentMinY - edgeInset, 0),
        )
    }

    var developerToolbarFrame: CGRect { CGRect(
        x: contentMinX,
        y: contentMinY - developerToolbarHeight,
        width: barWidth,
        height: developerToolbarHeight,
    ) }
    var toolbarFrame: CGRect { CGRect(
        x: contentMinX,
        y: chromeTopInset + (pageToolbar ? bookmarksBarReservedHeight : 0),
        width: pageToolbar ? contentFrame.width : barWidth,
        height: pageToolbar ? BrowserChromeLayout.pageToolbarHeight : BrowserChromeLayout.siteToolbarHeight,
    ) }
    var bookmarksFrame: CGRect { CGRect(
        x: contentMinX,
        y: chromeTopInset + (pageToolbar ? 0 : siteToolbarReservedHeight),
        width: barWidth,
        height: BrowserChromeLayout.bookmarksBarHeight,
    ) }
    var sidebarFrame: CGRect {
        let overlay = !isSidebarVisible && isOverlayChromeVisible
        let inset = BrowserChromeLayout.sidebarHoverOverlayEdgeInset
        let x: CGFloat =
            switch sidebarPosition {
            case .left: isSidebarVisible ? 0 : isHoverSidebarPresented ? inset : -sidebarWidth
            case .right: windowSize.width - sidebarWidth - (isSidebarVisible
                    ? 0
                    : isHoverSidebarPresented ? inset : -sidebarWidth)
            }
        return CGRect(
            x: x,
            y: overlay ? inset : 0,
            width: sidebarWidth,
            height: max(windowSize.height - (overlay
                    ? inset * 2
                    : 0), 0),
        )
    }

    var extensionFrame: CGRect {
        let width = extensionSidePanelWidth ?? 0
        let chat = sidebarPosition == .left ? chatReservedWidth : 0
        return CGRect(
            x: max(windowSize.width - trailingReservedWidth - trailingInset - chat - width, 0) + pageShift,
            y: edgeInset,
            width: width,
            height: max(windowSize.height - edgeInset * 2, 0),
        )
    }

    var extensionResizeFrame: CGRect {
        CGRect(
            x: extensionFrame.minX - BrowserChromeLayout.sidebarResizeHitWidth,
            y: extensionFrame.minY,
            width: BrowserChromeLayout.sidebarResizeHitWidth,
            height: extensionFrame.height,
        )
    }

    /// The chat panel, the window's full height on the edge across from the sidebar.
    var chatFrame: CGRect {
        let width = chatPanelWidth ?? 0
        let inset = isChatOverlay ? BrowserChromeLayout.sidebarHoverOverlayEdgeInset : 0
        let x = sidebarPosition == .left ? windowSize.width - inset - width : inset
        return CGRect(x: x + pageShift, y: inset, width: width, height: max(windowSize.height - inset * 2, 0))
    }

    /// Where the chat panel waits off the window while it is hidden, so it slides in from its edge.
    var hiddenChatFrame: CGRect {
        let frame = chatFrame
        let x = sidebarPosition == .left ? windowSize.width : -frame.width
        return CGRect(x: x, y: frame.minY, width: frame.width, height: frame.height)
    }

    /// The handle on the chat panel's inner edge, toward the page: the gap between them beside the page, and the
    /// panel's own edge while it floats over the page.
    var chatResizeFrame: CGRect {
        let frame = chatFrame
        let hit = BrowserChromeLayout.sidebarResizeHitWidth
        let outside = sidebarPosition == .left ? frame.minX - hit : frame.maxX
        let x = isChatOverlay ? outside + (sidebarPosition == .left ? hit : -hit) : outside
        return CGRect(x: x, y: frame.minY, width: hit, height: frame.height)
    }

    /// `pageOffset` along the x axis: away from the sidebar.
    private var pageShift: CGFloat { sidebarPosition == .left ? pageOffset : -pageOffset }

    /// A full screen page fills the screen; a full screen window does only without its
    /// sidebar, and beside the sidebar keeps the page inset and rounded as in a window.
    static func pageFillsScreen(isWindowFullscreen: Bool, isPageFullscreen: Bool, isSidebarShown: Bool) -> Bool {
        isPageFullscreen || (isWindowFullscreen && !isSidebarShown)
    }

    /// Notes overlay the ordinary toolbar and leave the developer controls visible. A page
    /// moved off the window leaves them where it stood.
    func pageNoteFrame(width: CGFloat, height: CGFloat) -> CGRect {
        let gap: CGFloat = 8
        let top = developerToolbarHeight > 0 ? contentMinY : edgeInset
        let right = max(0, contentFrame.maxX - pageShift - gap)
        let fitted = min(width, max(0, right - gap))
        return CGRect(x: right - fitted, y: top + gap, width: fitted, height: height)
    }
}
