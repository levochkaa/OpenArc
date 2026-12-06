// BrowserWebAppLayout.swift

import AppKit

// MARK: - BrowserWebAppWindowLayout

struct BrowserWebAppWindowLayout: Equatable {
    let isFullscreen: Bool
    let showsToolbar: Bool

    var usesWindowContentInsets: Bool {
        !isFullscreen
    }

    var toolbarHorizontalInset: CGFloat {
        isFullscreen ? 0 : BrowserWebAppLayout.windowEdgeInset
    }

    var toolbarTopInset: CGFloat {
        showsToolbar ? BrowserWebAppLayout.windowEdgeInset : 0
    }

    var contentHorizontalInset: CGFloat {
        usesWindowContentInsets ? BrowserWebAppLayout.windowEdgeInset : 0
    }

    var contentBottomInset: CGFloat {
        usesWindowContentInsets ? BrowserWebAppLayout.windowEdgeInset : 0
    }

    var contentMinY: CGFloat {
        guard showsToolbar else {
            return usesWindowContentInsets ? BrowserWebAppLayout.windowEdgeInset : 0
        }

        return BrowserWebAppLayout.toolbarSurfaceHeight
    }

    var windowControlsWidth: CGFloat {
        isFullscreen ? 0 : BrowserWindowControlsLayout.totalWidth
    }

    var edgeDragInset: CGFloat {
        usesWindowContentInsets ? BrowserWebAppLayout.windowEdgeInset : 0
    }
}

// MARK: - BrowserWebAppLayout

enum BrowserWebAppLayout {
    static let windowStyleMask: NSWindow.StyleMask = [
        .borderless,
        .closable,
        .miniaturizable,
        .resizable,
    ]
    static let windowEdgeInset: CGFloat = 8
    static let toolbarHeight: CGFloat = 28
    static let toolbarContentGap = windowEdgeInset
    static let toolbarSurfaceHeight = windowEdgeInset + toolbarHeight + toolbarContentGap
    static let titleMaximumWidth: CGFloat = 420
    static let minimumTitlePadding: CGFloat = 24

    /// The title's width: all of its text where the room allows. A truncating label draws its text inside its cell's
    /// insets, so its intrinsic width, which leaves those out, would cut a short title such as "Peek" to "Pe…".
    @MainActor static func titleWidth(of label: NSTextField, room: CGFloat) -> CGFloat {
        let text = label.cell.map(\.cellSize.width) ?? label.intrinsicContentSize.width
        return min(ceil(text), titleMaximumWidth, room)
    }
}
