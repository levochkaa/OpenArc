// BrowserSidebarChromeView.swift

import AppKit

final class BrowserSidebarChromeView: NSView, BrowserSpaceThemedChrome {
    override var isFlipped: Bool { true }

    // MARK: Internal

    private(set) var spaceThemePalette: BrowserSpaceTheme.Palette?

    let sidebar: BrowserNativeSidebarNSView
    let header: BrowserNativeSidebarHeaderNSView
    let footer: BrowserNativeSidebarFooterNSView
    var showsWindowControls = false
    var isOverlayPresentation = false {
        didSet {
            if oldValue != isOverlayPresentation {
                needsLayout = true
            }
        }
    }

    /// The overlay border fades out instead of staying until the overlay ends.
    var fadesOverlayBorder = false
    var onToggleSidebar: () -> Void = {}
    var onDragInteractionChange: () -> Void = {}
    var onURLFrameChange: (CGRect?) -> Void = { _ in }

    var sidebarPosition = BrowserSidebarPosition.left {
        didSet {
            guard oldValue != sidebarPosition else { return }
            resize.direction = sidebarPosition == .left ? 1 : -1
            needsLayout = true
        }
    }

    // MARK: Private

    private let model: BrowserChromeModel
    private let background = BrowserChromeBackgroundNSView()
    private let resize = BrowserNativeResizeHandle()
    private var isResizing = false
    /// Whether the page that sets up a new Space showed at the last refresh.
    private var wasCreatingSpace = false
    private var resizeStartWidth: CGFloat = 0
    private nonisolated(unsafe) var themeObserver: NSObjectProtocol?

    init(model: BrowserChromeModel, updateController: BrowserUpdateController) {
        self.model = model
        let state = BrowserNativeSidebarState(
            model: model,
            snapshot: model.presentedSidebarSnapshot,
            sidebarWidth: model.sidebarWidth,
        )
        self.header = BrowserNativeSidebarHeaderNSView(model: model)
        self.footer = BrowserNativeSidebarFooterNSView(state: state, updateController: updateController)
        self.sidebar = BrowserNativeSidebarNSView(state: state, header: header, footer: footer)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        addSubview(background)
        addSubview(sidebar)
        addSubview(resize)
        sidebar.headerHeightProvider = { [weak header] in header?.preferredHeight ?? 0 }
        sidebar.onHoverChanged = { [weak header] hovered in header?.urlControls.isSidebarHovered = hovered }
        sidebar.footerHeightProvider = { [weak footer] width in footer?.height(for: width) ?? 0 }
        footer.onSizeChanged = { [weak sidebar] in sidebar?.refresh(animated: true) }
        sidebar.spaceDock = footer.spaceDock
        sidebar.onDragInteractionChange = { [weak self] _ in self?.onDragInteractionChange() }
        resize.setAccessibilityIdentifier("browser.sidebar.resize")
        resize.defaultWidth = BrowserChromeModel.defaultSidebarWidth
        resize.getWidth = { [weak model] in model?.sidebarWidth ?? BrowserChromeModel.defaultSidebarWidth }
        resize.setWidth = { [weak model] in model?.setSidebarWidth($0) }
        resize.collapseWidth = BrowserChromeLayout.sidebarCollapseDragWidth
        resize.onCollapse = { [weak model] in
            guard let model, model.isSidebarVisible else { return }
            model.toggleSidebar()
            let shortcut = model.shortcutStore.shortcut(for: .toggleSidebar)
            let message = shortcut.keyEquivalent.isEmpty
                ? BrowserAppLanguage.localized(
                    "browser.toast.sidebar_hidden",
                    comment: "The resize gesture hid the sidebar.",
                )
                : String(
                    format: BrowserAppLanguage.localized(
                        "browser.toast.sidebar_tip",
                        comment: "Show the configured sidebar shortcut.",
                    ),
                    shortcut.displayText,
                )
            model.onActionToast?(BrowserActionToast(
                text: message,
                actionTitle: BrowserStrings.menuShowSidebar,
                action: { [weak model] in
                    if model?.isSidebarVisible == false { model?.toggleSidebar() }
                },
            ))
        }
        resize.onResizePhaseChange = { [weak self] active in
            guard let self else { return }
            if active {
                self.resizeStartWidth = model.sidebarWidth
            } else if resizeStartWidth != model.sidebarWidth {
                model.persistSidebarWidthPreferenceIfAllowed()
            }
            self.isResizing = active
            model.isSidebarResizing = active
            refresh()
        }
        refresh()
        // A theme changes colours, sizes, fonts and parts of the sidebar while it shows.
        self.themeObserver = NotificationCenter.default.addObserver(
            forName: BrowserChromeTheme.didChange,
            object: nil,
            queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.followTheme() }
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    deinit {
        if let themeObserver { NotificationCenter.default.removeObserver(themeObserver) }
    }

    override func layout() {
        super.layout()
        background.frame = bounds
        sidebar.frame = bounds
        // A floating sidebar's handle reaches past its edge into the safe zone, where the
        // pointer can overshoot without hiding the sidebar; the line stays on the inner strip.
        let hitWidth = BrowserChromeLayout.sidebarResizeHitWidth
        let reach = isOverlayPresentation ? BrowserChromeLayout.sidebarHoverOverlaySafeZone : 0
        resize.frame = NSRect(
            x: sidebarPosition == .left ? max(bounds.width - hitWidth, 0) : -reach,
            y: 0,
            width: hitWidth + reach,
            height: bounds.height,
        )
        resize.lineCenterX = sidebarPosition == .left ? hitWidth / 2 : reach + hitWidth / 2
        resize.tracksBeyondSuperview = reach > 0
    }

    /// The handle's part past the edge lies outside these bounds, so it is found here.
    override func hitTest(_ point: NSPoint) -> NSView? {
        if isOverlayPresentation, !isHidden, !resize.isHidden, let superview,
           resize.frame.contains(convert(point, from: superview))
        {
            return resize
        }
        return super.hitTest(point)
    }

    override func viewDidChangeEffectiveAppearance() { super.viewDidChangeEffectiveAppearance()
        refresh()
    }

    /// A live resize moved the edge: the rows keep their contents and only lay out
    /// again at the new width.
    func followLiveWidth() {
        sidebar.footerHeight = footer.height(for: max(
            model.sidebarWidth - BrowserChromeLayout.sidebarOuterPadding * 2,
            0,
        ))
        sidebar.state.sidebarWidth = model.sidebarWidth
        sidebar.needsLayout = true
        needsLayout = true
    }

    func refresh() {
        let snapshot = model.presentedSidebarSnapshot
        let previous = sidebar.state.snapshot
        header.onToggleSidebar = onToggleSidebar
        header.urlControls.onURLFrameChange = onURLFrameChange
        let showsToolbar = model.showsSiteToolbar
        header.configure(
            showsWindowControls: showsWindowControls,
            showsURL:!showsToolbar && model.spaceCreationDraft == nil,
            showsNavigation:!showsToolbar,
            isResizing: isResizing,
            toggleTitle: model.isSidebarVisible
                ? BrowserStrings.sidebarHide
                : BrowserStrings.sidebarShow,
        )
        sidebar.headerHeight = header.preferredHeight
        footer.update(snapshot: snapshot, isResizing: isResizing)
        sidebar.footerHeight = footer.height(for: max(
            model.sidebarWidth - BrowserChromeLayout.sidebarOuterPadding * 2,
            0,
        ))
        sidebar.state.update(snapshot: snapshot, sidebarWidth: model.sidebarWidth, isResizing: isResizing)
        sidebar.isCommandBarPresented = model.commandBarModel.isPresented
        // The new Space's page slides in after the last Space and back out.
        let isCreatingSpace = model.spaceCreationDraft != nil
        let creationChanged = isCreatingSpace != wasCreatingSpace
        wasCreatingSpace = isCreatingSpace
        sidebar.refresh(animated: creationChanged || previous.selectedSpaceID != snapshot.selectedSpaceID
            || previous.allTabs.map(\.id) != snapshot.allTabs.map(\.id) || previous.pinnedTabFolders != snapshot
            .pinnedTabFolders
            // A Space's pinned rows folding away or back.
            || previous.spaces.map(\.isPinnedSectionCollapsed) != snapshot.spaces.map(\.isPinnedSectionCollapsed))
        background.isHidden = !isOverlayPresentation
        background.mode = model.userPreferencesStore.blurredChromeBackgroundEnabled ? .blurred : .black
        // The floating sidebar carries the Space's theme like the window behind it.
        background.setTheme(model.selectedSpaceTheme, animated: false)
        applySpaceTheme()
        layer?.cornerRadius = isOverlayPresentation ? BrowserChromeLayout.sidebarOverlayCornerRadius : 0
        layer?.borderWidth = isOverlayPresentation ? BrowserChromeLayout.sidebarOverlayBorderWidth : 0
        let borderColor = fadesOverlayBorder ? NSColor.clear.cgColor : BrowserChromeColors.sidebarOverlayBorder.cgColor
        if fadesOverlayBorder, let layer, layer.borderColor != borderColor {
            let fade = CABasicAnimation(keyPath: "borderColor")
            fade.fromValue = layer.presentation()?.borderColor ?? layer.borderColor
            fade.toValue = borderColor
            fade.duration = BrowserChromeLayout.sidebarOverlayBorderFadeDuration
            fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
            layer.add(fade, forKey: "borderColor")
        }
        layer?.borderColor = borderColor
        resize.hapticsEnabled = model.userPreferencesStore.hapticFeedbackEnabled
        needsLayout = true
    }

    /// Lays the sidebar out again with the new theme and redraws everything it holds.
    private func followTheme() {
        refresh()
        sidebar.refresh(animated: false)
        func redraw(_ view: NSView) {
            view.needsLayout = true
            view.needsDisplay = true
            // Views that set layer colours from the roles pick them up again with their appearance.
            view.viewDidChangeEffectiveAppearance()
            view.subviews.forEach(redraw)
        }
        redraw(self)
    }

    /// Text and fills follow the theme: dark on bright colors, light on dark ones.
    private func applySpaceTheme() {
        spaceThemePalette = model.selectedSpaceTheme?.chromePalette
        let chrome = BrowserChromeColors.chromeAppearance(incognito: model.isIncognito, palette: spaceThemePalette)
        if appearance?.name != chrome?.name {
            appearance = chrome
        }
    }
}
