// BrowserRootView.swift

import AppKit
import Combine
import QuartzCore

// MARK: - BrowserRootView

final class BrowserRootView: NSView {
    /// What `refresh()` compares to choose how the next layout moves.
    private enum LayoutFlag: CaseIterable {
        case pageFullscreen, sidebarVisible, hoverSidebar, bookmarksBar, siteToolbar, developerToolbar
        case extensionPanel, sidebarOnRight, chatPanel, hoverChat
    }

    private static let captureHintSeenKey = "browser.capture.hintSeen"

    private static let minimumPageBesideLibrary: CGFloat = 320

    // MARK: Internal

    override var isFlipped: Bool { true }

    // MARK: Private

    private let model: BrowserChromeModel
    private let updateController: BrowserUpdateController
    private let background = BrowserChromeBackgroundNSView()
    private let content: BrowserContentNSView
    private let sidebar: BrowserSidebarChromeView
    private var sidebarLibraryEnd = 0
    private let libraryScrollObserver = BrowserSpacePagerScrollNSView()
    /// While a swipe pulls the Library: 0 is the sidebar in place, 1 the Library.
    private var librarySwipeProgress: CGFloat?
    private var librarySwipeTranslation: CGFloat = 0
    private var librarySwipeStart: CFTimeInterval = 0
    /// Where a swipe that opens or closes the Library was let go, until the sidebar has taken it up.
    private var librarySwipeRelease: CGFloat?
    private let toolbar: BrowserSiteControlsNSView
    private lazy var developerToolbar = BrowserDeveloperToolbarView(model: model)
    private let captureToast = BrowserCaptureToastView()
    private let agentPresence = BrowserAgentPresenceView()
    private lazy var maxOverlays = BrowserMaxOverlays(model: model, host: self)
    private let passwordPrompt = BrowserPasswordPromptView()
    private let downloadFlight = BrowserDownloadFlightView()
    private var lastDownloadLaunchID: String?
    private var portraitCapture: BrowserPortraitCaptureView?
    private var portraitCaptureMonitor: Any?
    private var captureDragMonitor: Any?
    /// Notes Command let go for Open Extensions held, in any of the app's windows (an extension's popup has the keys).
    private var extensionCycleMonitor: Any?
    /// The pointer near the link pill moves it to the page's trailing corner.
    private var linkStatusPointerMonitor: Any?
    private var linkStatusOnTrailingSide = false
    private var captureDragStart: NSEvent?
    private var isCaptureDragging = false
    private let bookmarks: BrowserBookmarksBarNSView
    private let margins = BrowserNativeWindowMargins()
    private let chatEdge = BrowserNativeSidebarRevealEdge()
    private let chatDismiss = BrowserSidebarHoverOverlayDismissNSView()
    private var chatRevealTask: Task<Void, Never>?
    private var animatePanelFrames = false
    private let revealEdge = BrowserNativeSidebarRevealEdge()
    private let find = BrowserFindBarNSView()
    private let pageLoadingIndicator = BrowserPageLoadingIndicatorView()
    private let linkStatus = BrowserLinkStatusView()
    private let command: BrowserCommandBarNSView
    private lazy var littleWindowLauncher = BrowserLittleWindowLauncher(model: model.littleWindowCommandBarModel)
    private let currentPageCommand: BrowserCommandBarNSView
    private let sidebarDismiss = BrowserSidebarHoverOverlayDismissNSView()
    private let sidebarInteraction = BrowserPassthroughInteractionNSView()
    private let tabEvents = BrowserTabSwitcherEventNSView()
    private let tabSwitcher = BrowserTabSwitcherNSView()
    private let fullscreenReader = BrowserWindowFullscreenReaderNSView()
    private let pageTopDrag = BrowserPageTopWindowDrag()
    private let navigationButtons = BrowserMouseNavigationButtons()
    private let sessionRecovery = BrowserSessionPersistenceStatusView()
    /// Positions popovers whose own button is off screen.
    private let popoverAnchor = NSView()
    private lazy var library = BrowserLibraryNSView(model: model)
    private var wasLibraryPresented = false
    /// The open Library's width at the last refresh: Spaces are wider than other sections.
    private var lastLibraryWidth: CGFloat?
    private var spaceThemePopover: BrowserNativePopover?
    private let boostEditor = BrowserBoostEditorPresenter()
    private let extensionResize = BrowserNativeResizeHandle()
    private var extensionPanel: BrowserExtensionSidePanelNSView?
    /// The chat panel, on the window edge across from the sidebar; see `BrowserChromeModel+Chat`.
    private var chatPanel: BrowserChatPanelView?
    private let chatResize = BrowserNativeResizeHandle()
    private let chatVisibility = BrowserNativeVisibilityAnimation()
    private let toolbarVisibility = BrowserNativeVisibilityAnimation()
    private let bookmarksVisibility = BrowserNativeVisibilityAnimation()
    private let extensionVisibility = BrowserNativeVisibilityAnimation()
    /// Model changes refresh the window once per run loop pass.
    private lazy var coalescedRefresh = BrowserCoalescedRefresh { [weak self] in self?.refresh() }
    /// The command bars draw their own text and suggestions; the window only follows
    /// them opening and closing.
    private lazy var commandBarPresenceRefresh = BrowserCoalescedRefresh(
        key: { [weak self] in
            guard let self else { return nil }
            return [commandBarModel.isPresented, currentPageCommandBarModel.isPresented]
        },
        { [weak self] in self?.refresh() },
    )
    private var revealTask: Task<Void, Never>?
    private var previousLayoutState: [LayoutFlag: Bool]?
    private let presentationMotion = BrowserNativeFrameTransitions()
    private var animateNextLayout = false
    private var nextLayoutCurve = BrowserNativeAnimation.Curve.sidebar
    private var nextLayoutDelay: CFTimeInterval = 0
    private let frameAnimation = BrowserNativeAnimation()
    private var isAnimatingFrames = false
    private var lastFrameTargets = [ObjectIdentifier: CGRect]()
    private var showsSidebarWindowControls: Bool
    private var isWindowFullscreen = false
    private var isWindowFullscreenTransitioning = false
    /// The page's fullscreen put the window into full screen, so leaving it takes the
    /// window back out.
    private var pageFullscreenEnteredWindowFullscreen = false
    private var shownPageFullscreenTabID: String?
    private var isSidebarHoverOverlayPresented = false
    private var isSidebarHoverOverlayChromeVisible = false
    /// A floating sidebar being pinned keeps its background until the page has made room.
    private var isSidebarOverlayPinning = false
    private var isChatOverlayPinning = false
    private var waitForChatEdgeExit = false
    private var preservesSidebarHoverOverlayDuringFullscreenTransition = false
    private var isSidebarHoverOverlayPointerSyncSuspended = false
    private var isSidebarRevealEdgeHovered = false
    private var currentURLRowWindowFrame: CGRect?

    private var hoverChat: Bool { model.chatPanelPresentation == .preview }

    private var libraryFollowsSwipe: Bool { librarySwipeProgress != nil }

    private var preferences: BrowserUserPreferencesStore { model.userPreferencesStore }
    private var shortcutStore: BrowserShortcutStore { model.shortcutStore }
    private var commandBarModel: BrowserCommandBarModel { model.commandBarModel }
    private var currentPageCommandBarModel: BrowserCommandBarModel { model.currentPageCommandBarModel }
    private var windowGeometry: BrowserWindowChromeLayout {
        .init(
            windowSize: bounds.size,
            sidebarWidth: reservedSidebarWidth(swipeProgress: librarySwipeProgress),
            isSidebarVisible: isSidebarShownInLayout,
            isHoverSidebarPresented: isSidebarHoverOverlayPresented,
            isOverlayChromeVisible: isSidebarHoverOverlayChromeVisible,
            isFullscreen: pageFillsScreen,
            showsSiteToolbar: showsSiteToolbar,
            showsBookmarksBar: showsBookmarksBar,
            extensionSidePanelWidth: isExtensionSidePanelPresented ? model.extensionSidePanelWidth : nil,
            sidebarPosition: preferences.sidebarPosition,
            pageToolbar: toolbar.pageStyle,
            developerToolbarHeight: showsDeveloperToolbar ? BrowserDeveloperToolbarView.height : 0,
            chatPanelWidth: isChatPanelPresented ? model.chatPanelWidth : nil,
            isChatOverlay: hoverChat,
            pageOffset: pageOffsetForLibrary(swipeProgress: librarySwipeProgress),
        )
    }

    private var sidebarLayoutWidth: CGFloat { windowGeometry.sidebarReservedWidth }

    /// Drag strip at the top of the page, while nothing sits above it:
    /// no toolbar, bookmarks bar or split pane bars, and not in full screen.
    private var pageTopDragRegion: NSRect? {
        guard preferences.windowDraggingFromPageTopEnabled, !isWindowFullscreen, !showsSiteToolbar,
              !showsBookmarksBar, let selected = model.selectedTabID,
              model.splitPaneTabIDs(forTabID: selected).count <= 1
        else { return nil }
        let strip = NSRect(x: 0, y: 0, width: content.bounds.width, height: BrowserPageTopWindowDrag.regionHeight)
        return content.convert(strip, to: nil)
    }

    /// A page in fullscreen fills the window alone: no sidebar, bars or insets.
    private var isPageFullscreen: Bool { model.pageFullscreenTabID != nil }
    private var showsBookmarksBar: Bool {
        model.isContextReady && preferences.bookmarksBarVisible && !isPageFullscreen
    }

    private var showsSiteToolbar: Bool { model.showsSiteToolbar }
    private var showsDeveloperToolbar: Bool { model.showsDeveloperToolbar }

    private var isExtensionSidePanelPresented: Bool {
        model.extensionSidePanel != nil && model.extensionSidePanelHostView != nil && !isPageFullscreen
    }

    private var isChatPanelPresented: Bool {
        model.isChatPanelPresented && model.supportsChats && !isPageFullscreen
    }

    private var canRevealChat: Bool {
        preferences.chatButtonShown && model.supportsChats && !isPageFullscreen && model
            .chatPanelPresentation != .pinned
    }

    private var chromeBackgroundMode: BrowserChromeBackgroundMode {
        if preferences.blurredChromeBackgroundEnabled {
            .blurred
        } else {
            .black
        }
    }

    private var isEditingSpaceTheme: Bool { spaceThemePopover?.isShown == true }
    /// The pinned sidebar beside the page. A page in fullscreen covers it, and the
    /// sidebar can still be hovered out over it.
    private var isSidebarDocked: Bool { model.isSidebarVisible && !isPageFullscreen }
    private var isSidebarPresented: Bool { isSidebarDocked || isSidebarHoverOverlayPresented }
    private var isSidebarHoverOverlayActive: Bool { !isSidebarDocked && isSidebarHoverOverlayPresented }
    private var isSidebarOverlayPresentation: Bool {
        isSidebarOverlayPinning || !isSidebarDocked && isSidebarHoverOverlayChromeVisible
    }

    private var showsWindowControlsInSidebarChrome: Bool {
        showsSidebarWindowControls || isSidebarHoverOverlayChromeVisible
    }

    private var allowsSidebarHoverOverlayPointerSyncDismissal: Bool {
        !isWindowFullscreenTransitioning && !isSidebarHoverOverlayPointerSyncSuspended && !model.isSidebarResizing
    }

    private var contentEdgeDragBlockedLeadingWidth: CGFloat { windowGeometry.leadingReservedWidth }
    private var currentPageCommandBarFaviconCandidate: BrowserCommandBarFaviconCandidate? {
        model.currentTab.map(BrowserCommandBarFaviconCandidate.init(tab:))
    }

    private var usesWindowContentInsets: Bool { !pageFillsScreen }
    private var isSidebarShownInLayout: Bool {
        !isPageFullscreen && (model.isSidebarVisible || model.librarySection != nil || libraryFollowsSwipe)
    }

    private var pageFillsScreen: Bool {
        BrowserWindowChromeLayout.pageFillsScreen(
            isWindowFullscreen: isWindowFullscreen,
            isPageFullscreen: isPageFullscreen,
            isSidebarShown: isSidebarShownInLayout,
        )
    }

    private var browserContentLeadingInset: CGFloat { windowGeometry.leadingInset }
    private var browserContentTopInset: CGFloat { windowGeometry.edgeInset }
    private var browserContentTrailingInset: CGFloat { windowGeometry.trailingInset }
    private var browserContentBottomInset: CGFloat { windowGeometry.edgeInset }
    /// Where the command bars center from: the page's own place, also while the Library has taken the window.
    private var browserContentMinX: CGFloat { windowGeometry.restingContentMinX }

    /// Spaces are as wide as their cards, up to the window; the other sections keep one width.
    /// Closed, it is the width of the section it opens on, so a swipe in and the slide out
    /// keep the size it has open.
    private var presentedLibraryWidth: CGFloat {
        guard (model.librarySection ?? model.lastLibrarySection) == .spaces else { return BrowserLibraryLayout.width }
        return min(BrowserLibraryLayout.spacesWidth(spaceCount: model.spaces.count), bounds.width)
    }

    /// Spaces that would leave the page too little room take the whole window: the page
    /// leaves it by the side across from the sidebar, at the size it has.
    private var libraryTakesWindow: Bool {
        (model.librarySection ?? model.lastLibrarySection) == .spaces
            && bounds.width - presentedLibraryWidth < Self.minimumPageBesideLibrary
    }

    /// The room the sidebar holds with no Library: the page's edge before the Library arrives.
    private var sidebarWidthBeforeLibrary: CGFloat { model.isSidebarVisible ? model.sidebarWidth : 0 }

    /// The page sits beside the Library, or keeps its size and moves off the window (`pageOffsetForLibrary`).
    private var libraryReservedWidth: CGFloat {
        libraryTakesWindow ? sidebarWidthBeforeLibrary : presentedLibraryWidth
    }

    init(model: BrowserChromeModel, updateController: BrowserUpdateController) {
        self.model = model
        self.updateController = updateController
        self.showsSidebarWindowControls = model.isSidebarVisible
        self.content = BrowserContentNSView(hostView: model.hostView)
        self.sidebar = BrowserSidebarChromeView(model: model, updateController: updateController)
        self.toolbar = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        self.bookmarks = BrowserBookmarksBarNSView(model: model)
        self.command = BrowserCommandBarNSView(model: model.commandBarModel)
        self.currentPageCommand = BrowserCommandBarNSView(model: model.currentPageCommandBarModel)
        super.init(frame: .zero)
        for bar in [command, currentPageCommand] {
            bar.onClosed = { [weak model] in model?.focusSelectedPage() }
        }
        wantsLayer = true
        layer?.masksToBounds = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.window.chrome")
        for view in [
            background,
            toolbar.pageBackground,
            content,
            margins,
            toolbar,
            bookmarks,
            // The Library slides in over the sidebar, which fades in its place under it.
            sidebar,
            library,
            extensionResize,
            chatResize,
            revealEdge, chatEdge, chatDismiss,
            find,
            pageLoadingIndicator,
            sidebarDismiss,
            sidebarInteraction,
            command,
            currentPageCommand,
            tabEvents,
            tabSwitcher,
            fullscreenReader,
            sessionRecovery,
            popoverAnchor,
        ] {
            addSubview(view)
        }
        library.isHidden = true
        addSubview(linkStatus)
        addSubview(developerToolbar, positioned: .below, relativeTo: content)
        developerToolbar.onShowSiteInfo = { [weak self] in self?.openExtensions() }
        addSubview(captureToast)
        addSubview(agentPresence)
        addSubview(passwordPrompt)
        addSubview(downloadFlight)
        downloadFlight.isHidden = true
        downloadFlight.onOpen = { [weak self] in self?.model.openLibrary(section: .downloads) }
        passwordPrompt.isHidden = true
        passwordPrompt.onSave = { [weak self] in self?.model.answerPasswordPrompt(save: true) }
        passwordPrompt.onNotNow = { [weak self] in self?.model.answerPasswordPrompt(save: false) }
        passwordPrompt.onNever = { [weak self] in self?.model.neverSavePasswordsFromPromptSite() }
        passwordPrompt.onFill = { [weak self] in self?.model.fillPassword($0) }
        passwordPrompt.onFillAddress = { [weak self] in self?.model.fillAddress($0) }
        passwordPrompt.onFillCard = { [weak self] in self?.model.fillCard($0) }
        NotificationCenter.default.addObserver(
            forName: BrowserCaptureToastView.didCopyNotification,
            object: nil,
            queue: .main,
        ) { [weak self] notification in
            guard let png = notification.object as? Data else { return }
            let fromCard = notification.userInfo?["fromCard"] as? Bool == true
            MainActor.assumeIsolated {
                guard let self, self.window?.isMainWindow == true else { return }
                self.playCaptureSound()
                self.model.didCopyAreaCapture(png: png)
                if fromCard {
                    self.model.noteAction(BrowserAppLanguage.localized(
                        "browser.toast.copied_image",
                        comment: "Copied the capture from its card.",
                    ))
                    return
                }
                self.captureToast.onNewEasel = self.model.canCreateEasel
                    ? { [weak self] png in _ = self?.model.sendCaptureToNewEasel(png: png) }
                    : nil
                self.showCaptureToast { $0.showCopied(png: png) }
            }
        }
        model.onAgentActivity = { [weak self] caller in
            self?.showAgentPresence(caller)
        }
        model.onCopiedLinks = { [weak self] title, links in
            self?.showCaptureToast { $0.showCopiedLinks(title, item: links) }
        }
        model.onCopiedCleanURL = { [weak self] url in
            self?.showCaptureToast { $0.showCopiedURL(url, cleaned: true) }
        }
        model.onCopiedCurrentURL = { [weak self] url in
            self?.showCaptureToast { $0.showCopiedURL(url) }
        }
        model.onActionToast = { [weak self] toast in
            self?.showCaptureToast { $0.showAction(
                toast.text,
                actionTitle: toast.actionTitle,
                shortcut: toast.shortcut,
                action: toast.action,
            ) }
        }
        model.onZoomChanged = { [weak self] percent in
            self?.showCaptureToast { $0.showZoom(percent: percent) }
        }
        model.onPageToolNote = { [weak self] text in
            self?.showCaptureToast { $0.showNote(text) }
        }
        model.onPresentPageWatch = { [weak self] urlString, title in
            guard let window = self?.window else { return }
            BrowserPageWatchSheet.present(urlString: urlString, title: title, in: window)
        }
        model.onPresentBoostDescription = { [weak self] host in
            guard let self, let window else { return }
            BrowserBoostDescriptionSheet.present(model: model, host: host, in: window)
        }
        installCaptureDragMonitor()
        _ = maxOverlays
        addSubview(libraryScrollObserver)
        bindLibrarySwipes()
        find.bind(to: model)
        content.bindTabCreation(to: model)
        let beginCapture = model.onBeginAreaCapture
        model.onBeginAreaCapture = { [weak self] in
            let began = beginCapture?() ?? false
            if began, let self, !isCaptureDragging, !UserDefaults.standard.bool(forKey: Self.captureHintSeenKey) {
                UserDefaults.standard.set(true, forKey: Self.captureHintSeenKey)
                showCaptureToast { $0.showHint(keysText: "⇧⌘") }
            }
            return began
        }
        pageTopDrag.pageView = { [weak content] in content?.viewport }
        pageTopDrag.region = { [weak self] in self?.pageTopDragRegion }
        sessionRecovery.onRetry = { [weak model] in model?.retrySessionPersistence() }
        sessionRecovery.onSaveCopy = { [weak self] in
            guard let self, let window else { return }
            BrowserSessionRecoveryExporter.present(model: model, window: window)
        }
        sidebar.onToggleSidebar = { [weak model] in model?.toggleSidebar() }
        model.onToggleDownloads = { [weak self] in self?.toggleDownloads() }
        model.onRevealSidebar = { [weak self] in self?.revealSidebarFromKeyboard() }
        model.onSpaceWillSelect = { [weak self] in self?.beginSpaceTransition(to: $0) }
        model.onLiveSidebarWidthChange = { [weak self] in
            self?.sidebar.followLiveWidth()
            self?.needsLayout = true
        }
        model.onTabRowsChanged = { [weak self] in
            self?.refresh()
            self?.layoutSubtreeIfNeeded()
            CATransaction.flush()
        }
        model.onOpenExtensions = { [weak self] in self?.openExtensions() }
        model.onOpenPinnedExtension = { [weak self] id in
            guard let self else { return }
            (showsSiteToolbar ? toolbar : sidebar.header.urlControls).openExtensionFromMenu(id: id)
        }
        model.escapeTarget = { [weak self] pageWindow in
            guard let self, let window else { return nil }
            return BrowserChromeModel.resolveEscapeTarget(
                in: window,
                content: pageWindow == nil ? content : content.viewport,
                pageWindow: pageWindow,
            )
        }
        model.onSystemNotificationsTurnedOff = { [weak self] in self?.showSystemNotificationsOff(origin: $0) }
        model.onOpenExtensionRequest = { [weak self] id in
            guard let self else { return }
            (showsSiteToolbar ? toolbar : sidebar.header.urlControls).openExtensionFromMenu(id: id)
        }
        model.onPortraitCapture = { [weak self] in self?.presentPortraitCapture(png: $0) }
        model.onEditSpaceTheme = { [weak self] in self?.presentSpaceThemeEditor(spaceID: $0) }
        model.onEditBoost = { [weak self] in self?.presentBoostEditor($0) }
        model.onShareURL = { [weak self] url in
            guard let self else { return }
            popoverAnchor.frame = CGRect(x: bounds.midX, y: 40, width: 1, height: 1)
            NSSharingServicePicker(items: [url]).show(
                relativeTo: popoverAnchor.bounds,
                of: popoverAnchor,
                preferredEdge: .minY,
            )
        }
        model.onEditSpaceCreationTheme = { [weak self] _ in self?.presentSpaceCreationThemeEditor() }
        model.onPresentLittleWindowLauncher = { [weak self] in
            guard let self else { return false }
            return littleWindowLauncher.present(on: window?.screen)
        }
        sidebar.sidebar.state.drag.pageSplitDropResolver = { [weak content] point, tabID in
            content?.splitPaneBars.pageSplitDrop(atWindowPoint: point, draggedTabID: tabID)
        }
        sidebar.sidebar.onSpacePagerProgress = { [weak self] spaceID, progress in
            guard let self else { return }
            background.setSwipeTransition(
                toward: spaceID.flatMap { self.model.spaceThemesByID[$0] },
                progress: progress,
            )
        }
        sidebar.onDragInteractionChange = { [weak self] in
            DispatchQueue.main.async { [weak self] in self?.refresh() }
        }
        sidebar.onURLFrameChange = { [weak self] frame in self?.updateURLFrame(frame) }
        toolbar.onURLFrameChange = { [weak self] frame in self?.updateURLFrame(frame) }
        chatEdge.onHoverChange = { [weak self] in self?.handleChatEdge($0) }
        chatDismiss.onPressInside = { [weak self] point in
            // The header toggle handles its own click on mouse-up.
            guard let self, hoverChat, chatPanel?.containsToggle(atWindowPoint: point) != true else { return }
            // Its edge resizes the preview, which stays one.
            guard !chatResize.convert(chatResize.bounds, to: nil).contains(point) else { return }
            model.dismissCommandBar()
            model.chatPanelPresentation = .pinned
            refresh()
        }
        revealEdge.onHoverChange = { [weak self] in self?.handleSidebarRevealEdgeHoverChange($0) }
        fullscreenReader.onFullscreenStateChange = { [weak self] in self?.handleWindowFullscreenStateChange($0) }
        margins.menuProvider = { [weak self, weak model] in
            guard let self,!preferences.bookmarksBarVisible else { return nil }
            let menu = BrowserNativeMenus.menu()
            BrowserNativeMenus.add(
                BrowserStrings.settingsShowBookmarksBar,
                to: menu,
                shortcut: shortcutStore.shortcut(for: .toggleBookmarksBar),
            ) { [weak model] in model?
                .userPreferencesStore
                .bookmarksBarVisible
                .toggle()
            }
            return menu
        }
        navigationButtons.isOverSidebar = { [weak self] point in
            guard let self, !sidebar.isHidden, !model.isSidebarResizing, library.isHidden else { return false }
            return sidebar.frame.contains(convert(point, from: nil))
        }
        navigationButtons.isOverPage = { [weak self] point in
            guard let self else { return false }
            return content.frame.contains(convert(point, from: nil))
        }
        navigationButtons.onSpace = { [weak model] offset in
            if offset > 0 {
                model?.selectNextSpace()
            } else if offset < 0 {
                model?.selectPreviousSpace()
            }
        }
        navigationButtons.onHistory = { [weak model] forward in
            if forward {
                model?.goForward()
            } else {
                model?.goBack()
            }
        }
        sidebarInteraction.eventMask = [.leftMouseUp, .rightMouseUp, .otherMouseUp]
        sidebarInteraction.onInteraction = { [weak self] _, _ in
            guard let self, commandBarModel.isPresented else { return }
            let requestID = commandBarModel.focusRequestID
            DispatchQueue.main.async { [weak self] in
                guard let self, commandBarModel.focusRequestID == requestID,
                      sidebarLayoutWidth > 0, commandBarModel.isPresented,
                      !currentPageCommandBarModel.isPresented else { return }
                commandBarModel.dismiss()
            }
        }
        tabEvents.onTab = { [weak model] reverse in model?.advanceTabSwitcher(reverse: reverse) ?? false }
        tabEvents.onCommit = { [weak model] in model?.commitTabSwitcher() ?? false }
        tabEvents.onCancel = { [weak model] in model?.cancelTabSwitcher() ?? false }
        extensionResize
            .getWidth = { [weak model] in
                model?.extensionSidePanelWidth ?? BrowserChromeModel.defaultExtensionSidePanelWidth
            }
        extensionResize.setWidth = { [weak model] in model?.setExtensionSidePanelWidth($0) }
        extensionResize.defaultWidth = BrowserChromeModel.defaultExtensionSidePanelWidth
        extensionResize.direction = -1
        extensionResize.setAccessibilityIdentifier("browser.extensions.resize")
        chatResize.getWidth = { [weak model] in model?.chatPanelWidth ?? BrowserChromeModel.defaultChatPanelWidth }
        chatResize.setWidth = { [weak model] in model?.setChatPanelWidth($0) }
        chatResize.defaultWidth = BrowserChromeModel.defaultChatPanelWidth
        chatResize.setAccessibilityIdentifier("browser.chat-panel.resize")
        model.onFocusChatPanel = { [weak self] in self?.chatPanel?.focus() ?? false }
        coalescedRefresh.observe([
            model.objectWillChange.eraseToAnyPublisher(),
            preferences.objectWillChange.eraseToAnyPublisher(),
            shortcutStore.objectWillChange.eraseToAnyPublisher(),
            model.bookmarksModel.objectWillChange.eraseToAnyPublisher(),
            updateController.objectWillChange.eraseToAnyPublisher(),
        ])
        commandBarPresenceRefresh.observe([
            commandBarModel.objectWillChange.eraseToAnyPublisher(),
            currentPageCommandBarModel.objectWillChange.eraseToAnyPublisher(),
        ])
        refresh()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }
    isolated deinit {
        revealTask?.cancel()
        if let linkStatusPointerMonitor { NSEvent.removeMonitor(linkStatusPointerMonitor) }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let linkStatusPointerMonitor {
            NSEvent.removeMonitor(linkStatusPointerMonitor)
            self.linkStatusPointerMonitor = nil
        }
        if window == nil {
            pageTopDrag.stop()
            navigationButtons.stop()
            if let extensionCycleMonitor {
                NSEvent.removeMonitor(extensionCycleMonitor)
                self.extensionCycleMonitor = nil
            }
        } else {
            pageTopDrag.start(in: window)
            if let window { navigationButtons.start(in: window) }
            if extensionCycleMonitor == nil {
                extensionCycleMonitor = NSEvent
                    .addLocalMonitorForEvents(matching: .flagsChanged) { [weak model] event in
                        if !event.modifierFlags.contains(.command) {
                            model?.extensionCycleReleased = true
                        }
                        return event
                    }
            }
            linkStatusPointerMonitor = NSEvent.addLocalMonitorForEvents(matching: [.mouseMoved, .leftMouseDragged]) {
                [weak self] event in
                guard let self, event.window === window, model.linkStatus != nil else { return event }
                layoutLinkStatus(pointer: convert(event.locationInWindow, from: nil))
                return event
            }
        }
    }

    override func layout() {
        super.layout()
        let resizePanels = animatePanelFrames
        animatePanelFrames = false
        let animate = animateNextLayout && window != nil && !isWindowFullscreenTransitioning
        let curve = nextLayoutCurve
        let delay = nextLayoutDelay
        nextLayoutDelay = 0
        animateNextLayout = false
        nextLayoutCurve = .sidebar
        background.frame = bounds
        margins.frame = bounds
        margins.configure(
            blockedLeadingWidth: contentEdgeDragBlockedLeadingWidth,
            blockedTrailingWidth: windowGeometry.trailingReservedWidth,
            leading: browserContentLeadingInset,
            top: browserContentTopInset,
            trailing: browserContentTrailingInset,
            bottom: browserContentBottomInset,
        )
        for overlay in [command, currentPageCommand, tabEvents, tabSwitcher, sidebarDismiss, chatDismiss] {
            overlay.frame = bounds
        }
        command.placementFrame =
            if let split = model.pendingSplit, let index = split.pairIndex {
                BrowserSplitPaneLayout.frames(
                    in: windowGeometry.contentFrame, count: 2, orientation: split.orientation, fractions: nil,
                    flipped: true,
                )[index]
            } else {
                nil
            }
        layoutCaptureToast()
        layoutPasswordPrompt()
        layoutDownloadFlight()
        maxOverlays.layout(
            sidebarFrame: windowGeometry.sidebarFrame,
            isSidebarShown: model.isSidebarVisible || isSidebarHoverOverlayPresented,
            contentFrame: windowGeometry.contentFrame,
        )
        let onRight = preferences.sidebarPosition == .right
        libraryScrollObserver.frame = CGRect(
            x: onRight ? bounds.width - presentedLibraryWidth : 0,
            y: 0,
            width: presentedLibraryWidth,
            height: bounds.height,
        )
        sidebarInteraction.frame = NSRect(
            x: onRight ? bounds.width - sidebarLayoutWidth : 0,
            y: 0,
            width: sidebarLayoutWidth,
            height: bounds.height,
        )
        let revealWidth = BrowserChromeLayout.sidebarHoverRevealWidth
        revealEdge.frame = NSRect(
            x: onRight ? bounds.width - revealWidth : 0,
            y: 0,
            width: revealWidth,
            height: bounds.height,
        )
        chatEdge.frame = NSRect(
            x: onRight ? 0 : bounds.width - revealWidth,
            y: 0,
            width: revealWidth,
            height: bounds.height,
        )
        chatDismiss.update(
            isPresented: hoverChat,
            sidebarFrame: windowGeometry.chatFrame,
            allowsPointerSyncDismissal: true,
            onPointerMovement: {},
            onDismiss: { [weak self] in self?.dismissHoverChat() },
        )
        sidebarDismiss.update(
            isPresented: isSidebarHoverOverlayActive,
            sidebarFrame: sidebarFrame(in: bounds.size),
            allowsPointerSyncDismissal: allowsSidebarHoverOverlayPointerSyncDismissal,
            onPointerMovement: { [weak self] in self?.handleSidebarHoverOverlayPointerMovement() },
            onDismiss: { [weak self] in self?.dismissSidebarHoverOverlay() },
        )
        let geometry = windowGeometry
        let recoveryWidth = min(max(bounds.width - 32, 0), 640)
        let recoveryHeight = sessionRecovery.height(for: recoveryWidth)
        sessionRecovery.frame = NSRect(
            x: (bounds.width - recoveryWidth) / 2,
            y: max(bounds.height - recoveryHeight - 16, 0),
            width: recoveryWidth,
            height: recoveryHeight,
        )
        let libraryWidth = presentedLibraryWidth
        let libraryShown = model.librarySection != nil
        // Reveal the docked or floating sidebar before its slide. Library owns its own fade.
        if isSidebarPresented, !libraryShown, !libraryFollowsSwipe {
            sidebar.isHidden = false
        }
        toolbar.pageBackground.isHidden = !showsSiteToolbar || !geometry.pageToolbar
        toolbar.pageBackground.cornerRadius = geometry.isFullscreen ? 0 : BrowserChromeLayout.leadingContentCornerRadius
        developerToolbar.isHidden = !showsDeveloperToolbar
        var targets: [(NSView, CGRect)] = [
            (toolbar.pageBackground, geometry.toolbarFrame.union(
                geometry.toolbarFrame.offsetBy(dx: 0, dy: BrowserChromeLayout.leadingContentCornerRadius),
            )),
            (content, pageFrameDuringLibrarySwipe(geometry.contentFrame)), (find, geometry.contentFrame),
            // It reaches behind the page so the page's rounded corners show the bar.
            (
                developerToolbar,
                geometry.developerToolbarFrame.union(
                    geometry.developerToolbarFrame.offsetBy(dx: 0, dy: BrowserChromeLayout.leadingContentCornerRadius),
                ),
            ),
            // The Library takes the sidebar's place: the sidebar keeps its size while it fades.
            (sidebar, libraryShown || libraryFollowsSwipe ? sidebar.frame : geometry.sidebarFrame),
            (
                pageLoadingIndicator,
                CGRect(
                    x: geometry.contentFrame.midX - BrowserPageLoadingIndicatorView.size.width / 2,
                    y: 3,
                    width: BrowserPageLoadingIndicatorView.size.width,
                    height: BrowserPageLoadingIndicatorView.size.height,
                ),
            ),
            (
                library,
                libraryFrame(width: libraryWidth, progress: librarySwipeProgress ?? (libraryShown ? 1 : 0)),
            ),
            (
                toolbar,
                showsSiteToolbar
                    ? geometry.toolbarFrame
                    : geometry.toolbarFrame.offsetBy(dx: 0, dy: -geometry.toolbarFrame.height),
            ),
            (
                bookmarks,
                showsBookmarksBar
                    ? geometry.bookmarksFrame
                    : geometry.bookmarksFrame.offsetBy(dx: 0, dy: -geometry.bookmarksFrame.height),
            ),
            (extensionResize, geometry.extensionResizeFrame),
            (chatResize, geometry.chatResizeFrame),
        ]
        if let chatPanel {
            chatPanel.verticalPadding = geometry.edgeInset
            let hidden = chatPanel.frame.offsetBy(
                dx: onRight ? -chatPanel.frame.maxX : bounds.width - chatPanel.frame.minX, dy: 0,
            )
            targets.append((chatPanel, isChatPanelPresented ? geometry.chatFrame : hidden))
        }
        if let extensionPanel {
            let frame = isExtensionSidePanelPresented
                ? geometry.extensionFrame
                : CGRect(
                    x: bounds.width,
                    y: extensionPanel.frame.minY,
                    width: extensionPanel.frame.width,
                    height: extensionPanel.frame.height,
                )
            targets.append((extensionPanel, frame))
        }
        let targetFrames = Dictionary(uniqueKeysWithValues: targets.map { (ObjectIdentifier($0.0), $0.1) })
        // Model notifications unrelated to geometry must not interrupt an in-flight transition.
        if isAnimatingFrames, targetFrames == lastFrameTargets {
            return
        }
        lastFrameTargets = targetFrames
        frameAnimation.cancel()
        presentationMotion.endSlideOuts(atTarget: !animate)
        isAnimatingFrames = animate
        // Keep hit regions and anchored panels on the same geometry as the page.
        let updateHitRegions = { [weak self] (page: CGRect) in
            guard let self else { return }
            layoutAgentPresence()
            if preferences.sidebarPosition == .right {
                let minX = min(max(page.maxX, extensionPanel?.frame.maxX ?? 0), bounds.width)
                sidebarInteraction.frame = NSRect(x: minX, y: 0, width: bounds.width - minX, height: bounds.height)
            } else {
                sidebarInteraction.frame.size.width = max(page.minX, 0)
            }
        }
        guard animate else {
            for (view, frame) in targets {
                view.frame = frame
            }
            for (view, _) in targets {
                view.layoutSubtreeIfNeeded()
            }
            updateHitRegions(geometry.contentFrame)
            finishPresentationAnimation()
            return
        }
        if resizePanels {
            // A panel changes the trailing edge too. Move both edges together, including the toolbar.
            let changes = targets.compactMap { view, target in
                view.frame == target ? nil : (view, view.frame, target)
            }
            frameAnimation.start(curve, updates: { [weak self] fraction in
                guard let self else { return }
                for (view, start, target) in changes {
                    view.frame = BrowserNativeAnimation.interpolate(start, target, fraction)
                }
                updateHitRegions(content.frame)
            }, completion: { [weak self] in self?.finishPresentationAnimation() })
            return
        }
        // Everything moves on the render server: resizing the page takes longer than a
        // frame, so stepping frames on the main thread would stutter. The page resizes
        // once, and until then stays large enough to leave no gap while it moves.
        let page = geometry.contentFrame
        let pageWhileMoving = CGRect(
            origin: page.origin,
            size: CGSize(width: max(content.frame.width, page.width), height: max(content.frame.height, page.height)),
        )
        for (view, frame) in targets {
            if !frame.intersects(bounds), view.frame.intersects(bounds) {
                presentationMotion.slideOut(view, to: frame, curve: curve, delay: delay)
            } else {
                presentationMotion.slide(
                    view,
                    to: view === content ? pageWhileMoving : frame,
                    animated: true,
                    curve: curve,
                    delay: delay,
                )
            }
        }
        for (view, _) in targets {
            view.layoutSubtreeIfNeeded()
        }
        updateHitRegions(page)
        frameAnimation.start(.easeOut(curve.duration + delay), updates: { _ in }) { [weak self] in
            guard let self else { return }
            presentationMotion.endSlideOuts(atTarget: true)
            content.frame = page
            content.layoutSubtreeIfNeeded()
            finishPresentationAnimation()
        }
    }

    private static func sidebarSwipeOpacity(progress: CGFloat) -> CGFloat { min(max(1 - progress * 2, 0), 1) }

    /// The link pill at the page's bottom leading corner, or its trailing one while the pointer is near the leading.
    private func layoutLinkStatus(pointer: CGPoint?) {
        let page = windowGeometry.contentFrame
        let inset = BrowserLinkStatusView.inset
        let width = linkStatus.frame.width
        if let pointer {
            linkStatusOnTrailingSide = coreLinkStatusOnTrailingSide(
                place: CoreLinkStatusPlace(
                    pageLeft: page.minX,
                    pageRight: page.maxX,
                    pageBottom: page.maxY,
                    width: width,
                    height: BrowserLinkStatusView.height,
                    inset: inset,
                ),
                x: pointer.x,
                y: pointer.y,
            )
        }
        linkStatus.frame.origin = CGPoint(
            x: linkStatusOnTrailingSide ? page.maxX - inset - width : page.minX + inset,
            y: page.maxY - BrowserLinkStatusView.height - inset,
        )
    }

    private func sidebarFrame(in _: CGSize) -> CGRect { windowGeometry.sidebarFrame }

    private func reservedSidebarWidth(swipeProgress: CGFloat?) -> CGFloat {
        guard let swipeProgress else {
            return model.librarySection == nil ? model.sidebarWidth : libraryReservedWidth
        }
        let start = sidebarWidthBeforeLibrary
        return start + (libraryReservedWidth - start) * swipeProgress
    }

    /// How far a Library that takes the window has moved the page off it: all the way when open.
    private func pageOffsetForLibrary(swipeProgress: CGFloat?) -> CGFloat {
        guard !isPageFullscreen, libraryTakesWindow else { return 0 }
        let progress = swipeProgress ?? (model.librarySection == nil ? 0 : 1)
        return max(bounds.width - sidebarWidthBeforeLibrary, 0) * progress
    }

    private func libraryFrame(width: CGFloat, progress: CGFloat) -> CGRect {
        let away = width * (1 - progress)
        return CGRect(
            x: preferences.sidebarPosition == .right ? bounds.width - width + away : -away,
            y: 0,
            width: width,
            height: bounds.height,
        )
    }

    /// Resizing the page takes longer than a frame, so during a swipe it only moves.
    /// It keeps the size it has with the sidebar, and the layout resizes it at the end.
    private func pageFrameDuringLibrarySwipe(_ page: CGRect) -> CGRect {
        guard let librarySwipeProgress else { return page }
        let moved = reservedSidebarWidth(swipeProgress: librarySwipeProgress) - reservedSidebarWidth(swipeProgress: 0)
        return CGRect(origin: page.origin, size: CGSize(width: page.width + moved, height: page.height))
    }

    /// Off screen after its slide, and out of reach of the keyboard and accessibility.
    private func hideLibraryAfterSlide() {
        DispatchQueue.main.asyncAfter(deadline: .now() + BrowserNativeAnimation.Curve.library.duration) { [weak self] in
            guard let self, model.librarySection == nil, !libraryFollowsSwipe else { return }
            library.isHidden = true
        }
    }

    private func bindLibrarySwipes() {
        let state = sidebar.sidebar.state
        state.onLibrarySwipe = { [weak self] progress in self?.followLibrarySwipe(progress: progress) }
        state.onLibrarySwipeEnded = { [weak self] opens in self?.finishLibrarySwipe(opens: opens) }
        libraryScrollObserver.onScrollDelta = { [weak self] delta in
            guard let self else { return }
            if !libraryFollowsSwipe {
                librarySwipeStart = CACurrentMediaTime()
                librarySwipeTranslation = 0
            }
            librarySwipeTranslation = min(librarySwipeTranslation + delta * 0.5, 0)
            followLibrarySwipe(progress: 1 - min(-librarySwipeTranslation / BrowserLibraryLayout.width, 1))
        }
        libraryScrollObserver.acceptsSwipe = { [weak self] delta in
            self?.library.canScrollSpaces(byDelta: delta) != true
        }
        libraryScrollObserver.onScrollReleased = { [weak self] in
            guard let self, libraryFollowsSwipe else { return }
            let isQuick = CACurrentMediaTime() - librarySwipeStart < 0.5
            let closes = librarySwipeTranslation < 0
                && (isQuick || -librarySwipeTranslation >= BrowserLibraryLayout.width / 2)
            finishLibrarySwipe(opens: !closes)
        }
        libraryScrollObserver.onScrollEnded = { [weak self] in
            guard let self, libraryFollowsSwipe else { return }
            finishLibrarySwipe(opens: model.librarySection != nil)
        }
    }

    /// `progress` 1 is the Library in place. The page's edge follows the swipe from the
    /// start, and the sidebar fades and shrinks away in its place over the first half,
    /// under the Library sliding in over it.
    private func followLibrarySwipe(progress: CGFloat) {
        librarySwipeProgress = progress
        librarySwipeRelease = nil
        library.isHidden = false
        sidebar.isHidden = false
        sidebar.layer?.removeAnimation(forKey: "browser.sidebar.library.swipe")
        sidebar.alphaValue = Self.sidebarSwipeOpacity(progress: progress)
        setSidebarLayerTransform(sidebarSwipeTransform(progress: progress))
        needsLayout = true
        layoutSubtreeIfNeeded()
    }

    private func sidebarSwipeTransform(progress: CGFloat) -> CATransform3D {
        let anchor = CGPoint(
            x: preferences.sidebarPosition == .right ? sidebar.bounds.width - 354 : 354,
            y: sidebar.bounds.height / 2,
        )
        let scale = 1 - 0.1 * min(progress, 0.5)
        var transform = CATransform3DMakeTranslation(anchor.x, anchor.y, 0)
        transform = CATransform3DScale(transform, scale, scale, 1)
        return CATransform3DTranslate(transform, -anchor.x, -anchor.y, 0)
    }

    private func setSidebarLayerTransform(_ transform: CATransform3D) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        sidebar.layer?.transform = transform
        CATransaction.commit()
    }

    /// The sidebar's fade and shrink while the Library slides on from where a swipe was let
    /// go: the same amounts at the same place as under the fingers.
    private func sidebarAnimation(
        alongLibrarySlideFrom start: CGFloat,
        to end: CGFloat,
        curve: BrowserNativeAnimation.Curve,
    ) -> CAAnimationGroup {
        let steps = max(Int((curve.duration * 120).rounded(.up)), 1)
        let places = (0...steps).map { step in
            start + (end - start) * curve.value(at: curve.duration * Double(step) / Double(steps))
        }
        let fade = CAKeyframeAnimation(keyPath: "opacity")
        fade.values = places.map { Float(Self.sidebarSwipeOpacity(progress: $0)) }
        let scale = CAKeyframeAnimation(keyPath: "transform")
        scale.values = places.map { NSValue(caTransform3D: sidebarSwipeTransform(progress: $0)) }
        let group = CAAnimationGroup()
        group.animations = [fade, scale]
        group.duration = curve.duration
        return group
    }

    private func finishLibrarySwipe(opens: Bool) {
        let released = librarySwipeProgress
        librarySwipeProgress = nil
        if opens != (model.librarySection != nil) {
            librarySwipeRelease = released
            model.toggleLibrary()
            return
        }
        // The swipe changed nothing: everything goes back where it was.
        sidebar.alphaValue = 1
        setSidebarLayerTransform(CATransform3DIdentity)
        sidebar.isHidden = opens
        if !opens, let released, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            sidebar.layer?.add(
                sidebarAnimation(alongLibrarySlideFrom: released, to: 0, curve: .library),
                forKey: "browser.sidebar.library.swipe",
            )
        }
        animateNextLayout = true
        nextLayoutCurve = opens ? .libraryOpen : .library
        needsLayout = true
        if !opens {
            hideLibraryAfterSlide()
        }
    }

    /// Uses the sound macOS plays for its own screenshots.
    private func playCaptureSound() {
        guard preferences.soundEffectsEnabled else { return }
        let path = "/System/Library/Components/CoreAudio.component/Contents/SharedSupport/SystemSounds/system/Screen Capture.aif"
        NSSound(contentsOfFile: path, byReference: true)?.play()
    }

    /// Only over the tab that asked; the question waits while another one shows.
    private func refreshDownloadFlight() {
        // The sidebar's own overlays go back above everything as it updates.
        if !downloadFlight.isHidden, subviews.last !== downloadFlight {
            addSubview(downloadFlight, positioned: .above, relativeTo: nil)
        }
        guard let launch = model.downloadLaunch, launch.id != lastDownloadLaunchID, let window,
              window.isVisible else { return }
        lastDownloadLaunchID = launch.id
        let pointer = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        // For a typed URL the pointer may be outside this window, even on another display.
        let source = bounds.contains(pointer)
            ? CGPoint(x: pointer.x, y: max(pointer.y - 19, 0))
            : CGPoint(x: bounds.midX, y: bounds.midY)
        let tint = model.selectedSpaceTheme?.palette?.tintedLight.nsColor ?? .white
        // The bin sits above and to the right of the archive button, or the window's corner without a sidebar.
        var binCenter = CGPoint(x: 34, y: bounds.height - 37)
        if let button = sidebar.descendant(withIdentifier: "browser.sidebar.library"),
           !button.isHiddenOrHasHiddenAncestor
        {
            let frame = button.convert(button.bounds, to: self)
            binCenter = CGPoint(x: frame.midX + 10, y: frame.midY - 12)
        }
        downloadFlight.frame = bounds
        addSubview(downloadFlight, positioned: .above, relativeTo: nil)
        guard isSidebarDocked else {
            downloadFlight.launchWithoutSidebar(
                from: source,
                tint: tint,
                fill: model.selectedSpaceTheme?.palette?.shadedDark.scaled(0.3).nsColor ?? NSColor(
                    white: 0.12,
                    alpha: 1,
                ),
            )
            return
        }
        let downloads = model.downloadsModel
        downloadFlight.launch(from: source, toBinCenter: binCenter, tint: tint) {
            BrowserDownloadFlightView.outcome(of: downloads.items.first { $0.id == launch.id })
        }
    }

    private func refreshPasswordPrompt() {
        model.dropStalePasswordPrompt()
        if let prompt = model.passwordPrompt, let session = prompt.peekSessionID {
            passwordPrompt.update(prompt)
            passwordPrompt.isHidden = !model.hostPasswordPrompt(
                passwordPrompt,
                height: passwordPrompt.preferredHeight,
                inPeekSession: session,
            )
            return
        }
        guard let prompt = model.passwordPrompt, model.isTabVisibleForPasswordPrompt(prompt.tabID) else {
            passwordPrompt.isHidden = true
            return
        }
        passwordPrompt.update(prompt)
        passwordPrompt.autoresizingMask = []
        passwordPrompt.isHidden = false
        addSubview(passwordPrompt, positioned: .above, relativeTo: nil)
        layoutPasswordPrompt()
    }

    private func layoutDownloadFlight() {
        downloadFlight.frame = bounds
    }

    private func layoutPasswordPrompt() {
        // In a Peek, the panel places it.
        guard passwordPrompt.superview === self else { return }
        let page = windowGeometry.contentFrame
        passwordPrompt.frame = CGRect(
            x: page.maxX - BrowserPasswordPromptView.width - 12,
            y: page.minY + 12,
            width: BrowserPasswordPromptView.width,
            height: passwordPrompt.preferredHeight,
        )
    }

    private func presentPortraitCapture(png: Data) {
        portraitCapture?.removeFromSuperview()
        let card = BrowserPortraitCaptureView(pagePNG: png)
        card.onFinish = { [weak self] in self?.dismissPortraitCapture() }
        let page = windowGeometry.contentFrame
        let size = BrowserPortraitCaptureView.size
        if let anchor = model.portraitCaptureAnchor, anchor.window === window {
            let frame = convert(anchor.bounds, from: anchor)
            card.frame.origin = CGPoint(
                x: min(frame.midX - size.width / 2, bounds.width - size.width - 8),
                y: frame.maxY + 8,
            )
        } else {
            card.frame.origin = CGPoint(x: page.midX - size.width / 2, y: page.midY - size.height / 2)
        }
        model.portraitCaptureAnchor = nil
        addSubview(card, positioned: .above, relativeTo: nil)
        portraitCapture = card
        portraitCaptureMonitor = NSEvent.addLocalMonitorForEvents(matching: [
            .leftMouseDown,
            .keyDown,
        ]) { [weak self, weak card] event in
            guard let self, let card else { return event }
            if event.type == .keyDown {
                guard event.keyCode == 53 else { return event }
                dismissPortraitCapture()
                return nil
            }
            if event.window === window, !card.frame.contains(convert(event.locationInWindow, from: nil)) {
                dismissPortraitCapture()
            }
            return event
        }
    }

    private func dismissPortraitCapture() {
        portraitCapture?.removeFromSuperview()
        portraitCapture = nil
        if let portraitCaptureMonitor {
            NSEvent.removeMonitor(portraitCaptureMonitor)
            self.portraitCaptureMonitor = nil
        }
    }

    private func showCaptureToast(_ configure: (BrowserCaptureToastView) -> Void) {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        captureToast.isDark = dark
        captureToast.fill = dark
            ? NSColor(white: 0.26, alpha: 0.97)
            : model.selectedSpaceTheme?.palette?.tintedLight.nsColor ?? NSColor(white: 0.93, alpha: 1)
        configure(captureToast)
        addSubview(captureToast, positioned: .above, relativeTo: nil)
        layoutCaptureToast()
    }

    private func showAgentPresence(_ caller: BrowserAgentCaller) {
        agentPresence.show(caller)
        addSubview(agentPresence, positioned: .above, relativeTo: nil)
        layoutAgentPresence()
    }

    /// Keep page controls clear when the toolbar has room beside the full address.
    private func layoutAgentPresence() {
        let page = windowGeometry.contentFrame
        let width = min(agentPresence.preferredWidth, max(page.width - 32, 0))
        let address = toolbar.urlButton
        let slot: CGRect? =
            if showsDeveloperToolbar, developerToolbar.spaceAfterAddress.width >= width + 24 {
                developerToolbar.convert(developerToolbar.spaceAfterAddress, to: self)
            } else if showsSiteToolbar, !model.isCustomizingToolbar, !address.isHiddenOrHasHiddenAncestor,
                      !address.isSearchPresented, address.bounds.width > address.pageTitleWidth + 2 * (width + 24)
            {
                address.convert(address.bounds, to: self)
            } else {
                nil
            }
        if let slot {
            agentPresence.frame = CGRect(
                x: slot.maxX - width - 8,
                y: (slot.midY - BrowserAgentPresenceView.height / 2).rounded(),
                width: width,
                height: BrowserAgentPresenceView.height,
            )
            return
        }
        agentPresence.frame = CGRect(
            x: (page.midX - width / 2).rounded(),
            y: page.minY + 10,
            width: width,
            height: BrowserAgentPresenceView.height,
        )
    }

    private func layoutCaptureToast() {
        captureToast.frame = windowGeometry.pageNoteFrame(
            width: captureToast.preferredWidth,
            height: captureToast.preferredHeight,
        )
    }

    /// Holding Shift-Command and dragging on the page captures that part. A click
    /// with those keys stays the page's own.
    private func installCaptureDragMonitor() {
        captureDragMonitor = NSEvent.addLocalMonitorForEvents(matching: [
            .leftMouseDown,
            .leftMouseDragged,
            .leftMouseUp,
        ]) {
            [weak self] event in
            guard let self, event.window === window else { return event }
            return handleCaptureDrag(event)
        }
    }

    private func handleCaptureDrag(_ event: NSEvent) -> NSEvent? {
        switch event.type {
        case .leftMouseDown:
            isCaptureDragging = false
            let keys = event.modifierFlags.intersection([.command, .shift, .option, .control])
            guard keys == [.command, .shift], model.canCaptureArea,
                  content.frame.contains(convert(event.locationInWindow, from: nil))
            else {
                captureDragStart = nil
                return event
            }
            captureDragStart = event
            return nil
        case .leftMouseDragged:
            guard let start = captureDragStart else { return event }
            if !isCaptureDragging {
                let distance = hypot(
                    event.locationInWindow.x - start.locationInWindow.x,
                    event.locationInWindow.y - start.locationInWindow.y,
                )
                guard distance >= 4, model.beginAreaCapture(copyingToClipboard: true),
                      let overlay = content.areaCapture else { return nil }
                isCaptureDragging = true
                overlay.mouseDown(with: start)
            }
            content.areaCapture?.mouseDragged(with: event)
            return nil
        case .leftMouseUp:
            guard let start = captureDragStart else { return event }
            captureDragStart = nil
            if isCaptureDragging {
                isCaptureDragging = false
                content.areaCapture?.mouseUp(with: event)
                return nil
            }
            // Only a click: it was the page's after all.
            window?.sendEvent(start)
            return event
        default:
            return event
        }
    }

    /// The sidebar shrinks a little and fades as the Library arrives, and comes back the same way.
    private func transitionSidebar(forLibraryPresented presented: Bool) {
        sidebarLibraryEnd += 1
        let released = librarySwipeRelease
        librarySwipeRelease = nil
        guard window != nil, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion,
              let layer = sidebar.layer
        else {
            // A swipe may have left it faded and shrunk.
            sidebar.alphaValue = 1
            setSidebarLayerTransform(CATransform3DIdentity)
            sidebar.isHidden = presented
            return
        }
        if let released {
            // Let go of a swipe, it goes on as it went under the fingers, beside the Library's slide.
            sidebar.alphaValue = 1
            setSidebarLayerTransform(CATransform3DIdentity)
            sidebar.isHidden = false
            for key in ["scale", "fade", "return"] {
                layer.removeAnimation(forKey: "browser.sidebar.library.\(key)")
            }
            let curve: BrowserNativeAnimation.Curve = presented ? .libraryOpen : .library
            let group = sidebarAnimation(alongLibrarySlideFrom: released, to: presented ? 1 : 0, curve: curve)
            guard presented else {
                layer.add(group, forKey: "browser.sidebar.library.swipe")
                return
            }
            group.fillMode = .forwards
            group.isRemovedOnCompletion = false
            layer.add(group, forKey: "browser.sidebar.library.swipe")
            let end = sidebarLibraryEnd
            DispatchQueue.main.asyncAfter(deadline: .now() + curve.duration) { [weak self] in
                guard let self, sidebarLibraryEnd == end else { return }
                sidebar.isHidden = true
                layer.removeAnimation(forKey: "browser.sidebar.library.swipe")
            }
            return
        }
        layer.removeAnimation(forKey: "browser.sidebar.library.swipe")
        let center = CGPoint(
            x: preferences.sidebarPosition == .right
                ? sidebar.bounds.width - BrowserLibraryLayout.width / 2
                : BrowserLibraryLayout.width / 2,
            y: sidebar.bounds.height / 2,
        )
        var small = CATransform3DMakeTranslation(center.x, center.y, 0)
        small = CATransform3DScale(small, 0.95, 0.95, 1)
        small = CATransform3DTranslate(small, -center.x, -center.y, 0)
        // A swipe may have started the fade and the shrink already.
        let swipeOpacity = sidebar.alphaValue
        sidebar.alphaValue = 1
        let swipeTransform = CATransform3DIsIdentity(layer.transform) ? nil : layer.transform
        setSidebarLayerTransform(CATransform3DIdentity)
        let curve: BrowserNativeAnimation.Curve = presented ? .sidebarToLibrary : .sidebarFromLibrary
        let scale = curve.layerAnimation(keyPath: "transform")
        scale.fromValue = swipeTransform ?? (presented
            ? layer.presentation()?.transform ?? CATransform3DIdentity
            : small)
        scale.toValue = presented ? small : CATransform3DIdentity
        let fade = curve.layerAnimation(keyPath: "opacity")
        fade.fromValue = swipeOpacity < 1 ? Float(swipeOpacity) : layer.presentation()?.opacity ?? (presented ? 1 : 0)
        fade.toValue = presented ? 0 : 1
        if presented {
            for animation in [scale, fade] {
                animation.fillMode = .forwards
                animation.isRemovedOnCompletion = false
            }
            layer.add(scale, forKey: "browser.sidebar.library.scale")
            layer.add(fade, forKey: "browser.sidebar.library.fade")
        } else {
            if sidebar.isHidden, swipeOpacity == 1 {
                fade.fromValue = 0
            }
            sidebar.isHidden = false
            layer.removeAnimation(forKey: "browser.sidebar.library.scale")
            layer.removeAnimation(forKey: "browser.sidebar.library.fade")
            // A group starts when the transaction commits, together with the Library's slide.
            let delay: CFTimeInterval = 0.05
            let group = CAAnimationGroup()
            for animation in [scale, fade] {
                animation.beginTime = delay
                animation.fillMode = .backwards
            }
            group.animations = [scale, fade]
            group.duration = curve.duration + delay
            layer.add(group, forKey: "browser.sidebar.library.return")
        }
        guard presented else { return }
        let end = sidebarLibraryEnd
        DispatchQueue.main.asyncAfter(deadline: .now() + curve.duration) { [weak self] in
            guard let self, sidebarLibraryEnd == end else { return }
            sidebar.isHidden = true
            layer.removeAnimation(forKey: "browser.sidebar.library.scale")
            layer.removeAnimation(forKey: "browser.sidebar.library.fade")
        }
    }

    /// Committed at once, so the slide and the fade run while the tab switches.
    private func beginSpaceTransition(to spaceID: String) {
        let delay = sidebar.sidebar.slidePager(toSpaceID: spaceID)
        background.setTheme(model.spaceThemesByID[spaceID], animated: !isEditingSpaceTheme, delay: delay + 0.02)
        CATransaction.flush()
    }

    private func updateURLFrame(_ frame: CGRect?) {
        guard frame != currentURLRowWindowFrame else { return }
        currentURLRowWindowFrame = frame
        layoutAgentPresence()
        configureCommandBars()
    }

    private func configureCommandBars() {
        let blockedTrailingInset = windowGeometry.trailingReservedWidth
        command.configure(
            blockedLeadingInset: browserContentMinX,
            blockedTrailingInset: blockedTrailingInset,
            style: .standard,
            faviconCandidate: nil,
        )
        if model.isCurrentPageCommandBarCentered {
            // Command-L: centered on the page like New Tab.
            currentPageCommand.configure(
                blockedLeadingInset: browserContentMinX,
                blockedTrailingInset: blockedTrailingInset,
                style: .standard,
                faviconCandidate: currentPageCommandBarFaviconCandidate,
            )
            currentPageCommand.selectsTextOnFocus = true
            return
        }
        currentPageCommand.selectsTextOnFocus = nil
        // A click on the sidebar dismisses this bar, as one on the page does.
        currentPageCommand.configure(
            blockedLeadingInset: 0,
            blockedTrailingInset: preferences.sidebarPosition == .right ? 0 : blockedTrailingInset,
            style: .compact(
                anchorFrame: currentURLRowWindowFrame,
                sidebarWidth: model.sidebarWidth,
                matchesAnchorWidth: showsSiteToolbar,
            ),
            faviconCandidate: currentPageCommandBarFaviconCandidate,
        )
    }

    private func refresh() {
        sessionRecovery.update(model.sessionPersistenceFailure)
        followPageFullscreen()
        // Navigation and site preferences can change a pane's bar without changing membership.
        if model.appliedSplitLayout != nil {
            model.syncSplitLayout()
        }
        var state = [LayoutFlag: Bool]()
        state[.pageFullscreen] = isPageFullscreen
        state[.sidebarVisible] = model.isSidebarVisible
        state[.hoverSidebar] = isSidebarHoverOverlayPresented
        state[.bookmarksBar] = showsBookmarksBar
        state[.siteToolbar] = showsSiteToolbar
        state[.developerToolbar] = showsDeveloperToolbar
        state[.extensionPanel] = isExtensionSidePanelPresented
        state[.sidebarOnRight] = preferences.sidebarPosition == .right
        if hoverChat, !canRevealChat { model.chatPanelPresentation = .hidden }
        if previousLayoutState?[.chatPanel] == true, !isChatPanelPresented, let window {
            // Hiding with the shortcut must not re-open a preview under a stationary pointer.
            waitForChatEdgeExit = chatEdge.frame.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
        }
        chatEdge.isHidden = !canRevealChat || hoverChat
        if chatEdge.isHidden { chatRevealTask?.cancel() }
        state[.chatPanel] = isChatPanelPresented
        state[.hoverChat] = hoverChat
        if let previousLayoutState, previousLayoutState != state {
            animateNextLayout = true
            let changed = Set(LayoutFlag.allCases.filter { previousLayoutState[$0] != state[$0] })
            if !changed.isDisjoint(with: [.extensionPanel, .chatPanel, .hoverChat]) {
                animatePanelFrames = true
            }
            // Only a floating panel slides with its own spring; everything else
            // moves the page and keeps the shared ease.
            let floatingChat = changed == [.chatPanel, .hoverChat]
            nextLayoutCurve = changed == [.hoverSidebar] || floatingChat ? .floatingSidebar : .sidebar
            if changed == [.sidebarVisible] {
                nextLayoutDelay = model.isSidebarVisible
                    ? BrowserChromeLayout.sidebarShowDelay
                    : BrowserChromeLayout.sidebarHideDelay
            }
            // The toolbar and bookmarks bar appear and leave at once.
            if changed.isSubset(of: [.bookmarksBar, .siteToolbar]) {
                animateNextLayout = false
            }
            if previousLayoutState[.hoverChat] == true, model.chatPanelPresentation == .pinned {
                isChatOverlayPinning = true
            }
            if model.isSidebarVisible, previousLayoutState[.sidebarVisible] == false {
                isSidebarOverlayPinning = isSidebarHoverOverlayChromeVisible
                finishSidebarHoverOverlayPromotionIfNeeded()
            }
        }
        previousLayoutState = state
        background.mode = chromeBackgroundMode
        // An incognito window is a dark slate, set apart from the profile's windows.
        background.plainFill = model.isIncognito ? BrowserChromeColors.incognitoBackground : nil
        content.emptyPageColor = model.isIncognito ? BrowserChromeColors.incognitoEmptyPage : nil
        background.setTheme(model.selectedSpaceTheme, animated: !isEditingSpaceTheme)
        pageLoadingIndicator.setColor(
            model.selectedSpaceTheme?.chromePalette?.title.nsColor
                ?? (effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? .white : .black),
        )
        pageLoadingIndicator.setLoading(model.canStopLoading)
        if window?.isMainWindow == true || BrowserPageScripts.pageStartScript == nil {
            BrowserPageScripts.pageStartScript = preferences.sharesThemeWithWebsites
                ? model.selectedSpaceTheme?.pageScript
                : nil
        }
        let libraryPresented = model.librarySection != nil
        if libraryPresented != wasLibraryPresented {
            wasLibraryPresented = libraryPresented
            if libraryPresented {
                library.isHidden = false
            } else {
                hideLibraryAfterSlide()
            }
            transitionSidebar(forLibraryPresented: libraryPresented)
            animateNextLayout = true
            nextLayoutCurve = libraryPresented ? .libraryOpen : .library
        }
        // Moving to or from Spaces widens or narrows the open Library, and the page with it.
        let libraryWidth = libraryPresented ? presentedLibraryWidth : nil
        if let libraryWidth, let lastLibraryWidth, libraryWidth != lastLibraryWidth, !animateNextLayout {
            animateNextLayout = true
            nextLayoutCurve = .libraryOpen
        }
        lastLibraryWidth = libraryWidth
        library.refresh()
        let page = windowGeometry.contentFrame
        let inset = BrowserLinkStatusView.inset
        let statusWidth = linkStatus.update(status: model.linkStatus, maximumWidth: max(page.width * 0.6, 1))
        linkStatus.frame = CGRect(
            x: page.minX + inset,
            y: page.maxY - BrowserLinkStatusView.height - inset,
            width: statusWidth,
            height: BrowserLinkStatusView.height,
        )
        layoutLinkStatus(pointer: window.map { convert($0.mouseLocationOutsideOfEventStream, from: nil) })
        libraryScrollObserver.isEnabled = libraryPresented
        let contentAppearance = BrowserChromeColors.chromeAppearance(
            incognito: model.isIncognito,
            palette: model.selectedSpaceTheme?.chromePalette,
        )
        if toolbar.appearance?.name != contentAppearance?.name {
            toolbar.appearance = contentAppearance
            bookmarks.appearance = contentAppearance
        }
        content.update(
            hostView: model.hostView,
            isContextReady: model.isContextReady,
            // While a Space is being set up, the page area is the new Space's empty page in its theme.
            hasSelectedTab: model.selectedTabID != nil && !model.showsMovedPage && model.spaceCreationDraft == nil,
            isSidebarVisible: isSidebarDocked,
            windowControlsInOverlay: isSidebarHoverOverlayPresented || libraryPresented || libraryFollowsSwipe,
            usesWindowContentInsets: usesWindowContentInsets,
            belowPageToolbar: showsSiteToolbar && toolbar.pageStyle,
            sidebarPosition: preferences.sidebarPosition,
            selectedTabCreationState: model.selectedTabCreationState,
            movedPage: model.showsMovedPage ? .some(model.movedPagePicture) : .none,
        )
        sidebar.sidebarPosition = preferences.sidebarPosition
        sidebar.showsWindowControls = showsWindowControlsInSidebarChrome
        sidebar.isOverlayPresentation = isSidebarOverlayPresentation
        // A floating sidebar being pinned loses its border while it moves into place.
        sidebar.fadesOverlayBorder = isSidebarOverlayPinning
        sidebar.refresh()
        toolbarVisibility.setVisible(showsSiteToolbar, view: toolbar, curve: .sidebar)
        developerToolbar.refresh()
        if !agentPresence.isHidden { layoutAgentPresence() }
        refreshPasswordPrompt()
        refreshDownloadFlight()
        // Incognito and blank windows use the neutral selection.
        let selectionColor = model.selectedSpaceTheme?.commandSelection
            ?? BrowserChromeColors.commandBarNeutralSelection
        command.themeSelectionColor = selectionColor
        currentPageCommand.themeSelectionColor = selectionColor
        toolbar.refresh()
        bookmarksVisibility.setVisible(showsBookmarksBar, view: bookmarks, curve: .sidebar)
        bookmarks.refresh()
        if let panel = model.extensionSidePanel, let host = model.extensionSidePanelHostView {
            let view = extensionPanel ?? BrowserExtensionSidePanelNSView(hostView: host)
            if extensionPanel == nil {
                extensionPanel = view
                addSubview(view, positioned: .above, relativeTo: library)
                view.frame = windowGeometry.extensionFrame.offsetBy(dx: windowGeometry.extensionFrame.width, dy: 0)
                extensionVisibility.setVisible(false, view: view, curve: .sidebar)
            }
            extensionVisibility.setVisible(true, view: view, curve: .sidebar)
            view.onClose = { [weak model] in model?.closeExtensionSidePanel() }
            view.update(
                sidePanel: panel,
                hostView: host,
                isContextReady: model.isContextReady,
                usesWindowContentInsets: usesWindowContentInsets,
            )
        } else if let extensionPanel {
            extensionVisibility.setVisible(false, view: extensionPanel, curve: .sidebar)
        }
        refreshChatPanel()
        extensionResize.isHidden = !isExtensionSidePanelPresented
        extensionResize.hapticsEnabled = preferences.hapticFeedbackEnabled
        revealEdge.isHidden = isSidebarPresented
        tabEvents.isEnabled = model.selectedTabID != nil
        // The switcher appears and leaves at once, like the command bar.
        tabSwitcher.isHidden = model.tabSwitcherState?.isVisible != true
        tabSwitcher.alphaValue = 1
        if let state = model.tabSwitcherState {
            // The chosen card takes the Space's color, as the sidebar's selection does.
            tabSwitcher.selectionTint = model.selectedSpaceID
                .flatMap { model.spaceThemesByID[$0]?.palette?.key.nsColor(alpha: 0.3) }
            tabSwitcher.update(state: state)
        }
        find.refresh(from: model, blockedLeadingInset: 0)
        configureCommandBars()
        needsLayout = true
    }

    /// Shows the chat panel the model asks for, sliding in from its edge the first time.
    private func refreshChatPanel() {
        chatResize.isHidden = !isChatPanelPresented
        chatResize.hapticsEnabled = preferences.hapticFeedbackEnabled
        // The panel grows toward the page.
        chatResize.direction = preferences.sidebarPosition == .left ? -1 : 1
        guard isChatPanelPresented, let store = model.chatStore, let chatID = model.chatPanelChatID else {
            if let chatPanel {
                chatVisibility.setVisible(false, view: chatPanel, curve: .sidebar)
            }
            return
        }
        let panel = chatPanel ?? {
            let panel = BrowserChatPanelView(store: store)
            panel.onToggle = { [weak model] in model?.toggleChatPanel() }
            panel.onNewChat = { [weak model] in model?.showChatPanel(startingNewChatWith: nil) }
            panel.onSelectChat = { [weak model] id in model?.showChatInPanel(id: id) }
            panel.onDeleteChat = { [weak model] id in model?.deleteChat(id: id) }
            panel.onOpenLink = { [weak model] url in model?.openURLInNewTab(url, atTop: true) }
            addSubview(panel, positioned: .above, relativeTo: library)
            panel.frame = windowGeometry.hiddenChatFrame
            chatVisibility.setVisible(false, view: panel, curve: .sidebar)
            chatPanel = panel
            return panel
        }()
        panel.setChrome(
            theme: model.selectedSpaceTheme,
            mode: chromeBackgroundMode,
            floating: hoverChat,
            coveringPage: isChatOverlayPinning,
        )
        chatVisibility.setVisible(true, view: panel, curve: .sidebar)
        panel.setShortcuts(
            newChat: model.shortcutStore.shortcut(for: .newChat),
            hide: model.shortcutStore.shortcut(for: .toggleChat),
        )
        panel.show(chatID: chatID, title: model.chatPanelTitle)
    }

    private func finishPresentationAnimation() {
        let wasAnimating = isAnimatingFrames
        isAnimatingFrames = false
        isSidebarOverlayPinning = false
        if isChatOverlayPinning {
            isChatOverlayPinning = false
            chatPanel?.setChrome(theme: model.selectedSpaceTheme, mode: chromeBackgroundMode, floating: hoverChat)
        }
        if !isExtensionSidePanelPresented {
            extensionPanel?.removeFromSuperview()
            extensionPanel = nil
        }
        if !isChatPanelPresented {
            chatPanel?.removeFromSuperview()
            chatPanel = nil
        }
        if !isSidebarPresented {
            // Moving the view outside the window leaves its controls in the accessibility tree.
            if model.librarySection == nil, !libraryFollowsSwipe {
                sidebar.isHidden = true
            }
            isSidebarHoverOverlayChromeVisible = false
        }
        showsSidebarWindowControls = isSidebarPresented
        let shown = BrowserSidebarPresentation(
            showsWindowControls: sidebar.showsWindowControls,
            isOverlay: sidebar.isOverlayPresentation,
            fadesOverlayBorder: sidebar.fadesOverlayBorder,
        )
        let next = BrowserSidebarPresentation(
            showsWindowControls: showsWindowControlsInSidebarChrome,
            isOverlay: isSidebarOverlayPresentation,
            fadesOverlayBorder: false,
        )
        sidebar.showsWindowControls = next.showsWindowControls
        sidebar.isOverlayPresentation = next.isOverlay
        sidebar.fadesOverlayBorder = next.fadesOverlayBorder
        if BrowserSidebarPresentation.needsRefresh(from: shown, to: next, afterAnimation: wasAnimating) {
            sidebar.refresh()
        }
    }

    private func handleChatEdge(_ entered: Bool) {
        chatRevealTask?.cancel()
        if !entered { waitForChatEdgeExit = false }
        guard entered, canRevealChat, !waitForChatEdgeExit else { return }
        chatRevealTask = Task { [weak self] in
            do { try await Task.sleep(nanoseconds: BrowserChromeLayout.sidebarHoverRevealDelayNanoseconds) }
            catch { return }
            guard let self, canRevealChat, window?.isKeyWindow == true else { return }
            model.previewChatPanel()
            refresh()
        }
    }

    private func dismissHoverChat() {
        // A drag of the preview's edge may run past the width it stops at.
        guard hoverChat, !chatResize.isResizing else { return }
        model.chatPanelPresentation = .hidden
        refresh()
    }

    private func handleSidebarRevealEdgeHoverChange(_ hovering: Bool) {
        guard !isSidebarDocked, isSidebarRevealEdgeHovered != hovering else { return }
        isSidebarRevealEdgeHovered = hovering
        revealTask?.cancel()
        guard hovering,!isSidebarPresented else { return }
        revealTask = Task { [weak self] in
            do {
                try await Task.sleep(nanoseconds: BrowserChromeLayout.sidebarHoverRevealDelayNanoseconds)
            } catch {
                return
            }
            guard let self, isSidebarRevealEdgeHovered,!isSidebarPresented else { return }
            presentSidebarHoverOverlay()
        }
    }

    /// A page entering fullscreen takes the window into full screen, and leaving
    /// it brings the window back if the page took it there.
    private func followPageFullscreen() {
        guard shownPageFullscreenTabID != model.pageFullscreenTabID else { return }
        let entering = shownPageFullscreenTabID == nil
        shownPageFullscreenTabID = model.pageFullscreenTabID
        // The sidebar hovered out over the page gives way to the pinned one beside it.
        if model.pageFullscreenTabID == nil, model.isSidebarVisible, isSidebarHoverOverlayPresented {
            finishSidebarHoverOverlayPromotionIfNeeded()
        }
        guard let window, !isWindowFullscreenTransitioning else { return }
        if entering, model.pageFullscreenTabID != nil {
            if isSidebarHoverOverlayPresented {
                dismissSidebarHoverOverlay()
            }
            if !isWindowFullscreen {
                pageFullscreenEnteredWindowFullscreen = true
                window.toggleFullScreen(nil)
            }
        } else if model.pageFullscreenTabID == nil, pageFullscreenEnteredWindowFullscreen {
            pageFullscreenEnteredWindowFullscreen = false
            if isWindowFullscreen {
                window.toggleFullScreen(nil)
            }
        }
    }

    private func handleWindowFullscreenStateChange(_ state: BrowserWindowFullscreenState) {
        // Leaving the window's full screen, by its button or a shortcut, ends the page's.
        if isWindowFullscreen, !state.isFullscreen, !state.isTransitioning, isPageFullscreen {
            pageFullscreenEnteredWindowFullscreen = false
            model.exitPageFullscreen()
        }
        let enteredFullscreen = state.isFullscreen && !state.isTransitioning && isWindowFullscreenTransitioning
        let finishedTransition = !state.isTransitioning && isWindowFullscreenTransitioning
        isWindowFullscreen = state.isFullscreen
        isWindowFullscreenTransitioning = state.isTransitioning
        // A full screen window, not a page's, says once how to leave it.
        if enteredFullscreen, !isPageFullscreen, window?.isKeyWindow == true {
            showCaptureToast { $0.showNote(BrowserStrings.fullScreenExitNote) }
        }
        if state.isTransitioning {
            preserveSidebarHoverOverlayDuringFullscreenTransitionIfNeeded()
        } else {
            restoreSidebarHoverOverlayAfterFullscreenTransitionIfNeeded()
        }
        refresh()
        // The page loses the keyboard while the window moves in or out of full screen, so a
        // player taken full screen with F would not hear Escape or the space bar; it gets it back.
        if finishedTransition, let window, window.isKeyWindow, window.firstResponder === window {
            model.focusSelectedPage()
        }
    }

    /// Open Extensions opens the control center of the visible URL controls.
    /// With the sidebar hidden and no toolbar it points at the page's top
    /// corner on the sidebar side.
    /// Opens the theme editor beside the sidebar, at the Space's title. The Space
    /// is selected first, so edits show on the window at once.
    private func presentSpaceThemeEditor(spaceID: String) {
        model.selectSpace(id: spaceID)
        showSpaceThemeEditor(theme: model.spaceThemesByID[spaceID]) { [weak self] theme, commit in
            self?.model.setTheme(theme, forSpaceID: spaceID, persist: commit)
        }
    }

    /// The Space being created has no ID yet; its draft holds the theme.
    private func presentSpaceCreationThemeEditor() {
        showSpaceThemeEditor(theme: model.spaceCreationDraft?.theme) { [weak self] theme, _ in
            self?.model.updateSpaceCreationDraft { $0.theme = theme.colors.isEmpty ? nil : theme }
        }
    }

    private func showSpaceThemeEditor(
        theme: BrowserSpaceTheme?,
        onChange: @escaping (BrowserSpaceTheme, Bool) -> Void,
    ) {
        spaceThemePopover?.performClose(nil)
        let editor = BrowserSpaceThemeEditorViewController(theme: theme)
        editor.hapticsEnabled = preferences.hapticFeedbackEnabled
        editor.onChange = onChange
        let popover = BrowserNativePopover()
        popover.behavior = .transient
        popover.animates = true
        popover.contentViewController = editor
        popover.contentSize = BrowserSpaceThemeEditorLayout.size
        popover.appearance = NSAppearance(named: .darkAqua)
        popover.setValue(true, forKey: "shouldHideAnchor")
        spaceThemePopover = popover
        let onLeft = preferences.sidebarPosition == .left
        let x = onLeft ? sidebarLayoutWidth : bounds.width - sidebarLayoutWidth
        popoverAnchor.frame = CGRect(x: x, y: BrowserChromeLayout.spaceThemeEditorAnchorY, width: 1, height: 1)
        popover.show(relativeTo: popoverAnchor.bounds, of: popoverAnchor, preferredEdge: onLeft ? .maxX : .minX)
    }

    /// The Boost editor floats on the window's trailing edge and stays open
    /// while the page is used, so zapping can click it; its close button,
    /// Escape, another site's page or another site's editor closes it.
    private func presentBoostEditor(_ target: BrowserBoostTarget) {
        boostEditor.present(target, model: model, in: window)
    }

    /// A site was just allowed to notify, yet macOS has notifications off for
    /// OpenArc: says where to turn them on.
    private func showSystemNotificationsOff(origin: String) {
        guard let window else { return }
        let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String
            ?? BrowserStrings.applicationName
        let alert = BrowserAlert()
        alert.messageText = BrowserStrings.systemNotificationsOffTitle(appName: appName)
        alert.informativeText = BrowserStrings.systemNotificationsOffMessage(origin: origin, appName: appName)
        alert.addButton(withTitle: BrowserStrings.systemNotificationsOffOpenSettings)
        alert.addButton(withTitle: BrowserStrings.systemNotificationsOffNotNow)
        alert.beginSheetModal(for: window) { response in
            guard response == .alertFirstButtonReturn,
                  let url = BrowserNotificationAuthorization.settingsURL
            else { return }
            NSWorkspace.shared.open(url)
        }
    }

    private func openExtensions() {
        if showsSiteToolbar {
            toolbar.showControlCenter()
            return
        }
        let controls = sidebar.header.urlControls
        guard !isSidebarDocked, !isSidebarHoverOverlayActive else {
            controls.showControlCenter()
            return
        }
        let page = windowGeometry.contentFrame
        let inset = BrowserChromeLayout.sidebarCurrentURLButtonSize
        let x = preferences.sidebarPosition == .right ? page.maxX - inset : page.minX + inset
        popoverAnchor.frame = CGRect(x: x, y: page.minY + inset, width: 1, height: 1)
        controls.showControlCenter(anchor: popoverAnchor, preferredEdge: .maxY)
    }

    /// View Downloads opens the sidebar footer's list. With the sidebar hidden or
    /// without the footer button, the list points at the page's bottom corner on
    /// the sidebar side instead.
    /// Downloads live in the Library; in a window without one they stay in a
    /// popover over the page.
    private func toggleDownloads() {
        guard model.hasLibrary else {
            showDownloadsPopover()
            return
        }
        if model.librarySection == .downloads {
            model.closeLibrary()
        } else {
            model.openLibrary(section: .downloads)
        }
    }

    private func showDownloadsPopover() {
        let footer = sidebar.footer
        // Without a Library the footer has no button for it.
        let showsButton = (isSidebarDocked || isSidebarHoverOverlayActive) && model.hasLibrary
        guard !showsButton, !footer.isDownloadsPresented else {
            footer.toggleDownloads()
            return
        }
        let page = windowGeometry.contentFrame
        let inset = BrowserChromeLayout.sidebarCurrentURLButtonSize
        let x = preferences.sidebarPosition == .right ? page.maxX - inset : page.minX + inset
        footer.toggleDownloads(anchor: (CGRect(x: x, y: page.maxY - inset, width: 1, height: 1), self, .minY))
    }

    private func finishSidebarHoverOverlayPromotionIfNeeded() {
        isSidebarHoverOverlayPresented = false
        isSidebarHoverOverlayChromeVisible = false
        preservesSidebarHoverOverlayDuringFullscreenTransition = false
        isSidebarHoverOverlayPointerSyncSuspended = false
        isSidebarRevealEdgeHovered = false
        revealTask?.cancel()
        showsSidebarWindowControls = true
    }

    private func presentSidebarHoverOverlay() {
        guard !isSidebarDocked, !isSidebarHoverOverlayPresented else { return }
        isSidebarRevealEdgeHovered = false
        isSidebarHoverOverlayPointerSyncSuspended = false
        isSidebarHoverOverlayChromeVisible = true
        // Prepare the owned background before moving the sidebar into the window.
        sidebar.isOverlayPresentation = true
        sidebar.showsWindowControls = true
        sidebar.refresh()
        frameAnimation.cancel()
        isAnimatingFrames = false
        sidebar.frame = windowGeometry.sidebarFrame
        sidebar.layoutSubtreeIfNeeded()
        isSidebarHoverOverlayPresented = true
        refresh()
    }

    /// Reveal Current Tab shows a hidden sidebar as the hover overlay. It stays
    /// until the pointer moves, then follows the pointer like a hover reveal.
    private func revealSidebarFromKeyboard() {
        guard !isSidebarDocked, !isSidebarHoverOverlayPresented else { return }
        presentSidebarHoverOverlay()
        isSidebarHoverOverlayPointerSyncSuspended = true
        refresh()
    }

    private func dismissSidebarHoverOverlay() {
        // Dragging its edge can take the pointer past the safe zone; the sidebar stays until the drag ends.
        guard isSidebarHoverOverlayPresented, !sidebar.sidebar.state.isDraggingSidebarItem,
              !model.isSidebarResizing else { return }
        guard !isWindowFullscreenTransitioning else { preserveSidebarHoverOverlayDuringFullscreenTransitionIfNeeded()
            return
        }
        guard !isSidebarHoverOverlayPointerSyncSuspended else { return }
        isSidebarRevealEdgeHovered = false
        revealTask?.cancel()
        isSidebarHoverOverlayPointerSyncSuspended = false
        isSidebarHoverOverlayPresented = false
        refresh()
    }

    private func preserveSidebarHoverOverlayDuringFullscreenTransitionIfNeeded() {
        guard isSidebarHoverOverlayActive || isSidebarOverlayPresentation else { return }
        preservesSidebarHoverOverlayDuringFullscreenTransition = true
        isSidebarHoverOverlayPointerSyncSuspended = true
        isSidebarRevealEdgeHovered = false
        revealTask?.cancel()
        isSidebarHoverOverlayChromeVisible = true
        isSidebarHoverOverlayPresented = true
    }

    private func restoreSidebarHoverOverlayAfterFullscreenTransitionIfNeeded() {
        guard preservesSidebarHoverOverlayDuringFullscreenTransition else { return }
        preservesSidebarHoverOverlayDuringFullscreenTransition = false
        guard !isSidebarDocked else {
            isSidebarHoverOverlayPointerSyncSuspended = false
            isSidebarHoverOverlayPresented = false
            isSidebarHoverOverlayChromeVisible = false
            return
        }
        isSidebarRevealEdgeHovered = false
        revealTask?.cancel()
        isSidebarHoverOverlayChromeVisible = true
        isSidebarHoverOverlayPresented = true
    }

    private func handleSidebarHoverOverlayPointerMovement() {
        guard !isWindowFullscreenTransitioning, isSidebarHoverOverlayPointerSyncSuspended else { return }
        isSidebarHoverOverlayPointerSyncSuspended = false
        refresh()
    }
}

// MARK: - Finding a control by its identifier

private extension NSView {
    func descendant(withIdentifier identifier: String) -> NSView? {
        if accessibilityIdentifier() == identifier {
            return self
        }
        for view in subviews {
            if let found = view.descendant(withIdentifier: identifier) {
                return found
            }
        }
        return nil
    }
}
