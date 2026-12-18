// BrowserNativeSidebarState.swift

import AppKit
import QuartzCore

// MARK: - BrowserNativeSidebarState

/// Selection, editing and space paging stay separate from the owned drag session.
@MainActor final class BrowserNativeSidebarState {
    /// How far a swipe goes past the last Space before a new one is ready, in swipe points.
    static let spaceCreationPullDistance: CGFloat = 150

    private static let spacePagerScrollGain: CGFloat = 0.5
    private static let spacePagerQuickSwipeDuration = 0.5
    /// The new-Space pull resists less than the bounce at the ends, so the circle has room.
    private static let spaceCreationPullResistance: CGFloat = 110

    // MARK: Internal

    let model: BrowserChromeModel
    private(set) var snapshot: BrowserSidebarSnapshot
    var sidebarWidth: CGFloat
    var isSidebarResizing = false
    var onChange: (Bool) -> Void = { _ in }
    let drag: BrowserSidebarDragState
    var selectedSidebarTabIDs = Set<String>() {
        didSet {
            invalidate()
            model.sidebarMultiSelection = selectedSidebarTabIDs
        }
    }

    var sidebarTabSelectionAnchorID: String?
    var spacePagerRawDragTranslation: CGFloat = 0
    /// How the Space pager moves next: a slide, or settling after a swipe.
    private(set) var rowMoveCurve = BrowserNativeAnimation.Curve.rowList
    var spacePagerCurve = BrowserNativeAnimation.Curve.spaceSelect
    /// The Space the pager is already sliding to, before the snapshot says so.
    var pagerTargetSpaceID: String?
    var renameDismissSuppressedUntil = Date.distantPast
    var isClearButtonHovered = false { didSet { invalidate() } }
    var activeTemporaryTabClearConfirmationTabID: String? { didSet { invalidate() } }
    var isSidebarHovered = false { didSet { invalidate() } }
    var renamingSpaceID: String? { didSet { invalidate() } }
    var renamingTabID: String? { didSet { invalidate() } }
    var renamingPinnedTabFolderID: String? { didSet { invalidate() } }
    var revealedPinnedFolderTabIDsByFolderID = [String: Set<String>]() {
        didSet {
            invalidate()
            model.sidebarRevealedPinnedTabIDsByFolderID = revealedPinnedFolderTabIDsByFolderID
        }
    }

    var tabRowInteractionResetID = 0 { didSet { invalidate() } }
    var topChromeDividerVisibilityBySpaceID = [String: Bool]() { didSet { invalidate() } }
    var bottomChromeDividerVisibilityBySpaceID = [String: Bool]() { didSet { invalidate() } }
    /// A swipe past the first Space pulls the Library in: how far, from 0 to 1.
    var onLibrarySwipe: (CGFloat) -> Void = { _ in }
    /// The swipe ended, and whether the Library should open.
    var onLibrarySwipeEnded: (Bool) -> Void = { _ in }
    var isSpacePagerDragging = false {
        didSet {
            BrowserNativeTooltipPresenter.shared.isSuppressed = isSpacePagerDragging
            invalidate()
        }
    }

    var spacePagerDragTranslation: CGFloat = 0 { didSet { invalidate() } }
    /// A swipe past the last Space pulls in a new one: how far, from 0 to 1 (ready),
    /// while it does.
    private(set) var spaceCreationPull: CGFloat? { didSet { invalidate() } }

    private var isLibrarySwipeActive = false

    private var spacePagerScrollStart: CFTimeInterval = 0
    private var spacePagerLastScroll: CFTimeInterval = 0
    private var spacePagerScrollVelocity: CGFloat = 0

    // MARK: Private

    private var updateScheduled = false
    private var shouldAnimate = false

    var draggedTabID: String? {
        if case .tab(let id) = drag.payload?.primary {
            id
        } else {
            nil
        }
    }

    var draggedPinnedFolderID: String? { drag.hiddenFolderID }
    var draggedTabIDs: Set<String> { drag.hiddenTabIDs }

    var isDraggingSidebarItem: Bool { drag.isDragging }

    var hasSpacePagerReleaseVelocity: Bool { spacePagerScrollVelocity != 0 }

    /// The pick as the core hands it over, in the order the rows show.
    var sidebarPick: CoreSidebarPick {
        let visible = visibleSidebarTabIDs
        let ordered = visible.filter(selectedSidebarTabIDs.contains)
            + selectedSidebarTabIDs.subtracting(visible).sorted()
        return CoreSidebarPick(tabIds: ordered, anchorId: sidebarTabSelectionAnchorID)
    }

    private var visibleSidebarTabIDs: [String] {
        guard let spaceID = snapshot.selectedSpaceID else { return [] }
        let collapsed = model.supportsSpaces && snapshot.isPinnedSectionCollapsed(in: spaceID)
        let pinnedIDs: [String] = collapsed
            ? []
            : snapshot.visiblePinnedRows(
                in: spaceID,
                revealedTabIDsByFolderID: revealedPinnedFolderTabIDsByFolderID,
            )
            .compactMap { row in
                if case .tab(let value) = row {
                    return value.tab.id
                }
                return nil
            }
        return pinnedIDs + snapshot.temporaryTabs.map(\.id)
    }

    init(model: BrowserChromeModel, snapshot: BrowserSidebarSnapshot, sidebarWidth: CGFloat) {
        self.model = model
        self.snapshot = snapshot
        self.sidebarWidth = sidebarWidth
        self.drag = BrowserSidebarDragState(model: model)
        drag.onWillCommitDrop = { [weak self] in self?.animateRows(with: .rowMove) }
        updateRevealedPinnedFolderTabs(for: snapshot)
    }

    /// Uses this curve for row moves for the next moment, for changes with a pace of
    /// their own.
    func animateRows(with curve: BrowserNativeAnimation.Curve) {
        rowMoveCurve = curve
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in
            self?.rowMoveCurve = .rowList
        }
    }

    func invalidate(animated: Bool = false) {
        shouldAnimate = shouldAnimate || animated
        guard !updateScheduled else { return }
        updateScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let animated = shouldAnimate
            updateScheduled = false
            shouldAnimate = false
            onChange(animated)
        }
    }

    func withSidebarAnimation<T>(_ updates: () -> T) -> T {
        let result = updates()
        invalidate(animated: true)
        return result
    }

    func update(snapshot newSnapshot: BrowserSidebarSnapshot, sidebarWidth: CGFloat, isResizing: Bool) {
        self.sidebarWidth = sidebarWidth
        if isSidebarResizing != isResizing {
            isSidebarResizing = isResizing
            if isResizing {
                clearTabDragState()
                isClearButtonHovered = false
                isSidebarHovered = false
            }
        }
        guard newSnapshot != snapshot else { return }
        if newSnapshot.selectedSpaceID != snapshot.selectedSpaceID {
            if drag.phase == .settling {
                clearTabDragState()
            }
            isSpacePagerDragging = false
            spacePagerRawDragTranslation = 0
            spacePagerDragTranslation = 0
            activeTemporaryTabClearConfirmationTabID = nil
        }
        if newSnapshot.selectedTabID != snapshot.selectedTabID,
           activeTemporaryTabClearConfirmationTabID != newSnapshot.selectedTabID
        {
            activeTemporaryTabClearConfirmationTabID = nil
        }
        // A tab that comes back, through Undo of Clear for one, or a new tab
        // ends the step where Clear would take the active tab too.
        if let confirmed = activeTemporaryTabClearConfirmationTabID {
            let shown = Set(snapshot.temporaryTabs.map(\.id))
            if newSnapshot.temporaryTabs.contains(where: { $0.id != confirmed && !shown.contains($0.id) }) {
                activeTemporaryTabClearConfirmationTabID = nil
            }
        }
        snapshot = newSnapshot
        updateRevealedPinnedFolderTabs(for: snapshot)
        drag.modelDidChange()
        // The pick keeps only tabs the selected Space still lists.
        let kept = coreSidebarPickKept(
            pick: sidebarPick,
            listed: (snapshot.spacePinnedTabs + snapshot.temporaryTabs).map(\.id),
        )
        selectedSidebarTabIDs = Set(kept.tabIds)
        sidebarTabSelectionAnchorID = kept.anchorId
        if let draggedTabID, !snapshot.containsTab(withID: draggedTabID) {
            clearTabDragState()
        }
        if let draggedPinnedFolderID,
           snapshot.pinnedTabFolder(withID: draggedPinnedFolderID) == nil
        {
            clearTabDragState()
        }
    }

    func clearTemporaryTabs(in spaceID: String) {
        let tabs = snapshot.temporaryTabs(in: spaceID)
        let activeID = tabs.contains { $0.id == snapshot.selectedTabID } ? snapshot.selectedTabID : nil
        let includesActive = tabs
            .count == 1 || (activeID != nil && activeTemporaryTabClearConfirmationTabID == activeID)
        clearTabDragState()
        dismissRenamingIfNeeded()
        withSidebarAnimation {
            model.clearTemporaryTabs(includingActiveTab: includesActive)
            activeTemporaryTabClearConfirmationTabID = includesActive ? nil : activeID
        }
    }

    func isPinnedFolderDropTarget(folderID: String) -> Bool {
        drag.proposal?.feedback == .folder(folderID)
    }

    func isSpaceHeaderDropTarget(spaceID: String) -> Bool {
        drag.proposal?.feedback == .space(spaceID)
    }

    func selectedSpaceIndex(in snapshot: BrowserSidebarSnapshot) -> Int? {
        guard !snapshot.spaces.isEmpty else {
            return nil
        }

        guard let selectedSpaceID = snapshot.selectedSpaceID else {
            return 0
        }

        return snapshot.spaces.firstIndex { $0.id == selectedSpaceID } ?? 0
    }

    func shouldRenderSpacePage(at index: Int, selectedIndex: Int) -> Bool {
        abs(index - selectedIndex) <= 2
    }

    func spacePagerOffset(selectedIndex: Int, pageWidth: CGFloat) -> CGFloat {
        -CGFloat(selectedIndex) * pageWidth + spacePagerDragTranslation
    }

    func updateSpacePagerDrag(
        _ value: BrowserNativeDragValue,
        in snapshot: BrowserSidebarSnapshot,
        pageWidth: CGFloat,
    ) {
        guard
            pageWidth > 0,
            snapshot.spaces.count > 1,
            !isSidebarResizing,
            !isDraggingSidebarItem,
            let selectedIndex = selectedSpaceIndex(in: snapshot)
        else {
            resetSpacePagerDrag()
            return
        }

        guard isSpacePagerDragging || isHorizontalSpacePagerDrag(value) else {
            return
        }

        if !isSpacePagerDragging {
            dismissRenamingIfNeeded()
            isSpacePagerDragging = true
        }

        withoutSidebarDragAnimation {
            spacePagerRawDragTranslation = value.translation.width
            spacePagerDragTranslation = constrainedSpacePagerTranslation(
                spacePagerRawDragTranslation,
                selectedIndex: selectedIndex,
                spaceCount: snapshot.spaces.count,
                pageWidth: pageWidth,
            )
        }
    }

    func finishSpacePagerDrag(
        _ value: BrowserNativeDragValue,
        in snapshot: BrowserSidebarSnapshot,
        pageWidth: CGFloat,
    ) {
        guard isSpacePagerDragging else {
            resetSpacePagerDrag()
            return
        }

        let targetSpaceID = targetSpaceID(for: value, in: snapshot, pageWidth: pageWidth)
        spacePagerCurve = .spaceSelect
        withSidebarAnimation {
            isSpacePagerDragging = false
            spacePagerRawDragTranslation = 0
            spacePagerDragTranslation = 0
            if let targetSpaceID {
                model.selectSpace(id: targetSpaceID)
            }
        }
    }

    /// The velocity a finished swipe hands to the slide, in points per second. Once.
    func takeSpacePagerReleaseVelocity() -> CGFloat {
        defer { spacePagerScrollVelocity = 0 }
        return spacePagerScrollVelocity
    }

    func updateSpacePagerScroll(
        by delta: CGFloat,
        in snapshot: BrowserSidebarSnapshot,
        pageWidth: CGFloat,
    ) {
        guard
            pageWidth > 0,
            !snapshot.spaces.isEmpty,
            !isSidebarResizing,
            !isDraggingSidebarItem,
            let selectedIndex = selectedSpaceIndex(in: snapshot)
        else {
            resetSpacePagerDrag()
            return
        }

        let now = CACurrentMediaTime()
        if !isSpacePagerDragging {
            dismissRenamingIfNeeded()
            isSpacePagerDragging = true
            spacePagerScrollStart = now
            spacePagerLastScroll = now
        }
        let moved = delta * Self.spacePagerScrollGain
        // Events can arrive in a burst after a busy moment, so a frame is the shortest step.
        let step = moved / max(now - spacePagerLastScroll, 1 / 60)
        spacePagerScrollVelocity = spacePagerScrollVelocity == 0 ? step : (spacePagerScrollVelocity + step) / 2
        spacePagerLastScroll = now

        // The page that sets up a new Space comes after the last one.
        let isCreating = model.spaceCreationDraft != nil
        let index = isCreating ? snapshot.spaces.count : selectedIndex
        let pageCount = snapshot.spaces.count + (isCreating ? 1 : 0)
        spacePagerCurve = .spaceSelect
        withoutSidebarDragAnimation {
            spacePagerRawDragTranslation += moved
            let raw = spacePagerRawDragTranslation
            let pullsLibrary = index == 0 && raw > 0 && model.supportsSpaces
            let pullsNewSpace = !isCreating && index == pageCount - 1 && raw < 0 && model.supportsSpaces
            spacePagerDragTranslation =
                if pullsLibrary {
                    0
                } else if pullsNewSpace {
                    -rubberBandDistance(
                        -raw,
                        limit: Self.spaceCreationPullResistance,
                        stiffness: 1,
                    )
                } else {
                    constrainedSpacePagerTranslation(
                        raw,
                        selectedIndex: index,
                        spaceCount: pageCount,
                        pageWidth: pageWidth,
                    )
                }
            updateSpaceCreationPull(pullsNewSpace ? min(-raw / Self.spaceCreationPullDistance, 1) : nil)
            if pullsLibrary || isLibrarySwipeActive {
                isLibrarySwipeActive = true
                onLibrarySwipe(pullsLibrary ? min(raw / BrowserLibraryLayout.width, 1) : 0)
            }
        }
    }

    func finishSpacePagerScroll(
        in snapshot: BrowserSidebarSnapshot,
        pageWidth: CGFloat,
    ) {
        guard isSpacePagerDragging else {
            resetSpacePagerDrag()
            return
        }

        // A quick swipe always turns the page; a slow one has to pass the middle.
        let translation = spacePagerRawDragTranslation
        let isQuick = CACurrentMediaTime() - spacePagerScrollStart < Self.spacePagerQuickSwipeDuration
        let turnsPage = translation != 0 && (isQuick || abs(translation) >= pageWidth / 2)
        if isLibrarySwipeActive {
            isLibrarySwipeActive = false
            spacePagerScrollVelocity = 0
            isSpacePagerDragging = false
            spacePagerRawDragTranslation = 0
            spacePagerDragTranslation = 0
            onLibrarySwipeEnded(translation > 0 && (isQuick || translation >= BrowserLibraryLayout.width / 2))
            return
        }
        // A pull past the last Space that filled the circle slides on to the new Space's page;
        // one let go before that springs back.
        if let pull = spaceCreationPull {
            spaceCreationPull = nil
            spacePagerCurve = .spaceSelect
            withSidebarAnimation {
                isSpacePagerDragging = false
                spacePagerRawDragTranslation = 0
                spacePagerDragTranslation = 0
                if pull >= 1 {
                    model.beginCreatingSpace()
                }
            }
            return
        }
        // Back from the new Space's page to the last Space leaves the new one unmade.
        if model.spaceCreationDraft != nil {
            spacePagerCurve = .spaceSelect
            withSidebarAnimation {
                isSpacePagerDragging = false
                spacePagerRawDragTranslation = 0
                spacePagerDragTranslation = 0
                if turnsPage, translation > 0 {
                    model.cancelCreatingSpace()
                }
            }
            return
        }
        let targetSpaceID = targetSpaceID(
            forProjectedTranslation: turnsPage ? (translation < 0 ? -pageWidth : pageWidth) : 0,
            in: snapshot,
            pageWidth: pageWidth,
        )
        spacePagerCurve = .spaceSelect
        withSidebarAnimation {
            isSpacePagerDragging = false
            spacePagerRawDragTranslation = 0
            spacePagerDragTranslation = 0
            if let targetSpaceID {
                model.selectSpace(id: targetSpaceID)
            }
        }
    }

    func resetSpacePagerDrag() {
        if isLibrarySwipeActive {
            isLibrarySwipeActive = false
            onLibrarySwipeEnded(false)
        }
        spaceCreationPull = nil
        guard isSpacePagerDragging || spacePagerRawDragTranslation != 0 || spacePagerDragTranslation != 0 else {
            return
        }

        withSidebarAnimation {
            isSpacePagerDragging = false
            spacePagerRawDragTranslation = 0
            spacePagerDragTranslation = 0
        }
    }

    func isHorizontalSpacePagerDrag(_ value: BrowserNativeDragValue) -> Bool {
        let horizontal = abs(value.translation.width)
        let vertical = abs(value.translation.height)
        return horizontal > max(vertical * 1.25, BrowserChromeLayout.sidebarTabDragMinimumDistance * 2)
    }

    func constrainedSpacePagerTranslation(
        _ translation: CGFloat,
        selectedIndex: Int,
        spaceCount: Int,
        pageWidth: CGFloat,
    ) -> CGFloat {
        guard pageWidth > 0, translation != 0 else {
            return 0
        }

        let direction: CGFloat = translation > 0 ? 1 : -1
        let magnitude = abs(translation)
        let canMoveToAdjacentSpace = direction > 0
            ? selectedIndex > 0
            : selectedIndex < spaceCount - 1
        let pageLimit = canMoveToAdjacentSpace ? pageWidth : 0

        guard magnitude > pageLimit else {
            return translation
        }

        let overscrollLimit: CGFloat = 255
        let resistedOverflow = rubberBandDistance(
            magnitude - pageLimit,
            limit: overscrollLimit,
        )
        return direction * (pageLimit + resistedOverflow)
    }

    func targetSpaceID(
        for value: BrowserNativeDragValue,
        in snapshot: BrowserSidebarSnapshot,
        pageWidth: CGFloat,
    ) -> String? {
        guard
            pageWidth > 0,
            selectedSpaceIndex(in: snapshot) != nil
        else {
            return nil
        }

        let projectedTranslation = abs(value.predictedEndTranslation.width) > abs(value.translation.width)
            ? value.predictedEndTranslation.width
            : value.translation.width
        return targetSpaceID(
            forProjectedTranslation: projectedTranslation,
            in: snapshot,
            pageWidth: pageWidth,
        )
    }

    func targetSpaceID(
        forProjectedTranslation projectedTranslation: CGFloat,
        in snapshot: BrowserSidebarSnapshot,
        pageWidth: CGFloat,
    ) -> String? {
        guard
            pageWidth > 0,
            let selectedIndex = selectedSpaceIndex(in: snapshot)
        else {
            return nil
        }

        let threshold = max(min(pageWidth * 0.28, 140), 48)
        let targetIndex: Int? =
            if projectedTranslation <= -threshold {
                selectedIndex + 1
            } else if projectedTranslation >= threshold {
                selectedIndex - 1
            } else {
                nil
            }

        guard
            let targetIndex,
            snapshot.spaces.indices.contains(targetIndex)
        else {
            return nil
        }

        return snapshot.spaces[targetIndex].id
    }

    func rubberBandDistance(_ distance: CGFloat, limit: CGFloat, stiffness: CGFloat = 0.15) -> CGFloat {
        CGFloat(coreOverscrollOffset(
            distance: Double(distance),
            dimension: Double(limit),
            resistance: Double(stiffness),
        ))
    }

    func renderedSnapshot(for snapshot: BrowserSidebarSnapshot) -> BrowserSidebarSnapshot {
        guard let plan = drag.projectedPlan else { return snapshot }
        return BrowserSidebarSnapshot(
            spaces: snapshot.spaces, selectedSpaceID: snapshot.selectedSpaceID, activeSpace: snapshot.activeSpace,
            isActiveSpacePinnedSectionCollapsed: snapshot.isActiveSpacePinnedSectionCollapsed,
            allTabs: snapshot.allTabs, pinnedTabFolders: snapshot.pinnedTabFolders,
            appTabs: plan.tabs.filter { $0.placement == .app }, spacePinnedTabs: snapshot.spacePinnedTabs,
            temporaryTabs: snapshot.temporaryTabs, selectedTabID: snapshot.selectedTabID,
            archivableTabIDs: snapshot.archivableTabIDs, canGoBack: snapshot.canGoBack,
            canGoForward: snapshot.canGoForward, canStopLoading: snapshot.canStopLoading, canReload: snapshot.canReload,
        )
    }

    func toggleCommandBar() {
        dismissRenamingIfNeeded()
        clearSidebarTabSelection()
        model.toggleCommandBar()
    }

    /// A double click on the sidebar's empty space: a new tab, as New Tab does, unless the bar already shows.
    func openNewTabFromEmptySpace() {
        guard !model.commandBarModel.isPresented else { return }
        toggleCommandBar()
    }

    /// A click on a tab's row. The core decides the pick: Command adds or removes the tab, Shift adds the rows
    /// from the anchor, a plain click starts over and shows the tab.
    func handleSidebarTabSelection(
        _ tab: BrowserChromeModel.Tab,
        in section: BrowserSidebarTabSection,
        modifiers: NSEvent.ModifierFlags = [],
    ) {
        let click: CoreSidebarClick =
            if modifiers.contains(.shift) {
                .extend
            } else if modifiers.contains(.command) {
                .toggle
            } else {
                .plain
            }
        if applySidebarClick(click, on: tab.id, favorite: section == .app, shown: snapshot.selectedTabID) {
            model.selectTab(id: tab.id)
        }
    }

    func updateRevealedPinnedFolderTabs(for snapshot: BrowserSidebarSnapshot) {
        if let selectedTab = snapshot.selectedTab, let folderID = selectedTab.pinnedFolderID {
            revealedPinnedFolderTabIDsByFolderID[folderID, default: []].insert(selectedTab.id)
        }

        var updatedRevealedTabIDsByFolderID = [String: Set<String>]()
        for (folderID, tabIDs) in revealedPinnedFolderTabIDsByFolderID {
            guard let folder = snapshot.pinnedTabFolder(withID: folderID),
                  !folder.isExpanded || snapshot.selectedTab?.pinnedFolderID == folderID
            else {
                continue
            }

            let validTabIDs = tabIDs.filter { tabID in
                guard let tab = snapshot.tab(withID: tabID) else {
                    return false
                }

                return tab.pinnedFolderID == folderID
            }
            if !validTabIDs.isEmpty {
                updatedRevealedTabIDsByFolderID[folderID] = validTabIDs
            }
        }
        revealedPinnedFolderTabIDsByFolderID = updatedRevealedTabIDsByFolderID
    }

    func toggleSidebarTabSelection(_ tabID: String) {
        applySidebarClick(.toggle, on: tabID, favorite: false, shown: nil)
    }

    func selectSidebarTabRange(endingAt tabID: String) {
        applySidebarClick(.extend, on: tabID, favorite: false, shown: snapshot.selectedTabID)
    }

    func clearSidebarTabSelection() {
        selectedSidebarTabIDs.removeAll()
        sidebarTabSelectionAnchorID = nil
    }

    func pinnedTabFolderCreationTabIDs(
        fromTabID tabID: String,
        in section: BrowserSidebarTabSection,
    ) -> Set<String> {
        guard section != .app else {
            return []
        }
        let listTabIDs = Set((snapshot.spacePinnedTabs + snapshot.temporaryTabs).map(\.id))

        return BrowserSidebarPinnedTabFolderCreationSelection(
            clickedTabID: tabID,
            activeTabID: snapshot.selectedTabID,
            selectedTabIDs: selectedSidebarTabIDs,
            listTabIDs: listTabIDs,
        )
        .tabIDs
    }

    func createPinnedTabFolder(containingTabIDs tabIDs: Set<String>) {
        guard !tabIDs.isEmpty else {
            return
        }

        dismissRenamingIfNeeded()
        clearSidebarTabSelection()
        withSidebarAnimation {
            _ = model.createPinnedTabFolder(containingTabIDs: tabIDs)
        }
    }

    func dismissRenamingIfNeeded(in window: NSWindow? = NSApp?.keyWindow) {
        guard renamingTabID != nil || renamingSpaceID != nil || renamingPinnedTabFolderID != nil else {
            return
        }

        let activeRenamingTabID = renamingTabID
        let activeRenamingSpaceID = renamingSpaceID
        let activeRenamingPinnedTabFolderID = renamingPinnedTabFolderID
        window?.makeFirstResponder(nil)

        DispatchQueue.main.async { [self] in
            guard
                renamingTabID == activeRenamingTabID,
                renamingSpaceID == activeRenamingSpaceID,
                renamingPinnedTabFolderID == activeRenamingPinnedTabFolderID
            else {
                return
            }

            renamingTabID = nil
            renamingSpaceID = nil
            renamingPinnedTabFolderID = nil
        }
    }

    func resignRenamingFirstResponderIfNeeded(for event: NSEvent, in observerView: NSView) {
        guard renamingTabID != nil || renamingSpaceID != nil || renamingPinnedTabFolderID != nil,
              Date() >= renameDismissSuppressedUntil,
              let window = observerView.window,
              !isEventInsideSidebarRenameTextField(event, in: window)
        else {
            return
        }

        dismissRenamingIfNeeded(in: window)
    }

    func isEventInsideSidebarRenameTextField(_ event: NSEvent, in window: NSWindow) -> Bool {
        guard let contentView = window.contentView else {
            return false
        }

        func containsRenameField(_ view: NSView) -> Bool {
            if view is BrowserSidebarRenameNSTextField, !view.isHiddenOrHasHiddenAncestor,
               view.bounds.contains(view.convert(event.locationInWindow, from: nil))
            {
                return true
            }
            return view.subviews.contains(where: containsRenameField)
        }
        return containsRenameField(contentView)
    }

    func beginRenamingTab(id tabID: String) {
        let shouldDeferRenameActivation = renamingSpaceID != nil
            || renamingPinnedTabFolderID != nil
            || (renamingTabID != nil && renamingTabID != tabID)
        suppressRenameDismissalDuringActivation()

        if renamingSpaceID != nil {
            dismissRenamingIfNeeded()
        }
        if renamingPinnedTabFolderID != nil {
            dismissRenamingIfNeeded()
        }
        if let renamingTabID, renamingTabID != tabID {
            dismissRenamingIfNeeded()
        }

        if shouldDeferRenameActivation {
            DispatchQueue.main.async { [self] in
                renamingTabID = tabID
            }
        } else {
            renamingTabID = tabID
        }
    }

    func beginRenamingSpace(id spaceID: String) {
        let shouldDeferRenameActivation = renamingTabID != nil
            || renamingPinnedTabFolderID != nil
            || (renamingSpaceID != nil && renamingSpaceID != spaceID)
        suppressRenameDismissalDuringActivation()

        if renamingTabID != nil {
            dismissRenamingIfNeeded()
        }
        if renamingPinnedTabFolderID != nil {
            dismissRenamingIfNeeded()
        }
        if let renamingSpaceID, renamingSpaceID != spaceID {
            dismissRenamingIfNeeded()
        }

        if shouldDeferRenameActivation {
            DispatchQueue.main.async { [self] in
                renamingSpaceID = spaceID
            }
        } else {
            renamingSpaceID = spaceID
        }
    }

    func beginRenamingPinnedTabFolder(id folderID: String) {
        let shouldDeferRenameActivation = renamingTabID != nil
            || renamingSpaceID != nil
            || (renamingPinnedTabFolderID != nil && renamingPinnedTabFolderID != folderID)
        suppressRenameDismissalDuringActivation()

        if renamingTabID != nil || renamingSpaceID != nil {
            dismissRenamingIfNeeded()
        }
        if let renamingPinnedTabFolderID, renamingPinnedTabFolderID != folderID {
            dismissRenamingIfNeeded()
        }

        if shouldDeferRenameActivation {
            DispatchQueue.main.async { [self] in
                renamingPinnedTabFolderID = folderID
            }
        } else {
            renamingPinnedTabFolderID = folderID
        }
    }

    func suppressRenameDismissalDuringActivation() {
        renameDismissSuppressedUntil = Date()
            .addingTimeInterval(BrowserChromeLayout.sidebarRenameActivationGraceInterval)
    }

    func isTopChromeDividerVisible(forSpaceID spaceID: String) -> Bool {
        topChromeDividerVisibilityBySpaceID[spaceID] ?? false
    }

    func isBottomChromeDividerVisible(in snapshot: BrowserSidebarSnapshot) -> Bool {
        guard let selectedSpaceID = snapshot.selectedSpaceID else {
            return false
        }

        return bottomChromeDividerVisibilityBySpaceID[selectedSpaceID] ?? false
    }

    func updateTopChromeDividerVisibility(_ shouldShow: Bool, forSpaceID spaceID: String) {
        guard topChromeDividerVisibilityBySpaceID[spaceID, default: false] != shouldShow else {
            return
        }

        withSidebarAnimation {
            topChromeDividerVisibilityBySpaceID[spaceID] = shouldShow
        }
    }

    func updateBottomChromeDividerVisibility(_ shouldShow: Bool, forSpaceID spaceID: String) {
        guard bottomChromeDividerVisibilityBySpaceID[spaceID, default: false] != shouldShow else {
            return
        }

        withSidebarAnimation {
            bottomChromeDividerVisibilityBySpaceID[spaceID] = shouldShow
        }
    }

    func clearTabDragState() {
        let hadDrag = drag.phase != .idle
        drag.complete()
        if hadDrag {
            tabRowInteractionResetID += 1
        }
    }

    func withoutSidebarDragAnimation(_ updates: () -> Void) {
        updates()
        invalidate()
    }

    /// Applies a click to the pick and returns whether the tab shows.
    @discardableResult private func applySidebarClick(
        _ click: CoreSidebarClick,
        on tabID: String,
        favorite: Bool,
        shown: String?,
    ) -> Bool {
        let result = coreSidebarPickClick(
            pick: sidebarPick,
            click: click,
            clicked: tabID,
            favorite: favorite,
            shown: shown,
            visible: visibleSidebarTabIDs,
        )
        let picked = Set(result.pick.tabIds)
        if picked != selectedSidebarTabIDs {
            selectedSidebarTabIDs = picked
        }
        sidebarTabSelectionAnchorID = result.pick.anchorId
        return result.showsTab
    }

    /// Follows the pull toward a new Space, with a tap of the trackpad when it is ready.
    private func updateSpaceCreationPull(_ pull: CGFloat?) {
        guard pull != spaceCreationPull else { return }
        let becameReady = pull == 1 && spaceCreationPull != 1
        spaceCreationPull = pull
        if becameReady, model.userPreferencesStore.hapticFeedbackEnabled {
            NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .now)
        }
    }
}

// MARK: - Folder preview

extension BrowserNativeSidebarState {
    /// When a tab in a folder's preview was last used, such as "1 hour ago".
    static let lastUsedFormatter: RelativeDateTimeFormatter = {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .full
        return formatter
    }()

    /// Every tab in a folder and its subfolders, in sidebar order.
    func folderPreviewItems(folderID: String) -> [BrowserFolderPreviewItem] {
        guard let folder = snapshot.pinnedTabFolder(withID: folderID) else { return [] }
        let tree = BrowserSidebarTabTree(snapshot: snapshot)
        return tree.tabIDs(in: .pinned(folder.spaceID, folderID: folderID)).compactMap { id in
            snapshot.tab(withID: id).map {
                BrowserFolderPreviewItem(
                    id: $0.id,
                    title: $0.displayTitle,
                    urlString: $0.urlString,
                    faviconURL: $0.faviconURL,
                    subtitle: Self.lastUsedFormatter.localizedString(for: $0.lastActivityAt, relativeTo: Date()),
                )
            }
        }
    }
}
