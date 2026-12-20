// BrowserMobileTabsViewController.swift

import UIKit

// MARK: - BrowserMobileTabsViewController

final class BrowserMobileTabsViewController: UITableViewController, UITableViewDragDelegate, UITableViewDropDelegate {
    // MARK: Private

    private enum Row: Equatable {
        case tab(String, depth: Int)
        case folder(String, depth: Int)

        // MARK: Internal

        var reference: BrowserSyncEntityReference {
            switch self {
            case .tab(let id, _): .init(entityType: .tab, entityID: id)
            case .folder(let id, _): .init(entityType: .folder, entityID: id)
            }
        }

        var depth: Int {
            switch self { case .tab(_, let depth),
                 .folder(_, let depth): depth }
        }
    }

    private struct DropHover {
        let target: BrowserMobileSidebarDrop.Target
        let point: CGPoint
        var insideFolder: IndexPath?
        var indentation: CGFloat = 0
    }

    private struct TargetKey: Hashable {
        let item: BrowserSyncEntityReference
        let position: Int
    }

    private struct PlanCache {
        let source: BrowserMobileSidebarDrop.Source
        let target: BrowserMobileSidebarDrop.Target
        let snapshot: BrowserTabSessionSnapshot
        let plan: BrowserMobileSidebarDrop.Plan?
    }

    private struct FolderHoverCandidate {
        let tokenID: ObjectIdentifier
        let sessionID: ObjectIdentifier
        let folderID: String
        let target: BrowserMobileSidebarDrop.Target
        let generation: UUID
        var isDue = false
        var retryCount = 0
        var retryScheduled = false
    }

    private struct FolderExpansionCache {
        let source: BrowserMobileSidebarDrop.Source
        let target: BrowserMobileSidebarDrop.Target
        let snapshot: BrowserTabSessionSnapshot
        let isEligible: Bool
    }

    /// How rows move when a folder opens or closes: the Mac sidebar's curves.
    private enum RowChangeAnimation {
        /// Rows making room for a folder that opens: 0.25 s, (0.25, 0.1, 0.25, 1).
        case folderExpand
        /// Rows closing up under a folder that closes: 0.2 s, (0, 0, 0.58, 1).
        case folderCollapse

        var duration: CFTimeInterval {
            switch self {
            case .folderExpand: 0.25
            case .folderCollapse: 0.2
            }
        }

        var timing: CAMediaTimingFunction {
            switch self {
            case .folderExpand: CAMediaTimingFunction(controlPoints: 0.25, 0.1, 0.25, 1)
            case .folderCollapse: CAMediaTimingFunction(controlPoints: 0, 0, 0.58, 1)
            }
        }
    }

    /// The Spaces as a row of still pages while they slide sideways.
    @MainActor private final class PhonePager {
        /// Over the table's rows, holding a page for each Space in view.
        let cover = UIView()
        var pages = [String: UIView]()
        var titles = [String: UILabel]()
        /// Holds the names in the bar, cut off where the close button starts.
        let titleClip = UIView()
        /// How far the selected Space's page is from its place, positive to the right.
        var offset: CGFloat = 0
        /// Where the drag started from.
        var dragStart: CGFloat = 0
        /// Where the table's rows stay while the pages move over them.
        var lockedOffsetY: CGFloat = 0
        /// The slide onto the selected Space after a release.
        var settle: (start: CFTimeInterval, from: CGFloat, velocity: CGFloat)?
        var link: CADisplayLink?
    }

    static let phoneSheetColor = UIColor(white: 0.2, alpha: 1)
    /// How far a row in a folder steps in, per level, in the phone sheet.
    static let phoneSheetIndent: CGFloat = 20

    /// An empty image as large as the row icons, where the folder icon goes.
    private static let folderIconRoom = UIGraphicsImageRenderer(size: CGSize(width: 22, height: 22)).image { _ in }

    // MARK: Internal

    override var canBecomeFirstResponder: Bool { true }
    override var keyCommands: [UIKeyCommand]? {
        guard isHoldingRows else { return super.keyCommands }
        let escape = UIKeyCommand(
            input: UIKeyCommand.inputEscape,
            modifierFlags: [],
            action: #selector(cancelSidebarDrag),
        )
        escape.wantsPriorityOverSystemBehavior = true
        return (super.keyCommands ?? []) + [escape]
    }

    let workspace: BrowserMobileWorkspace
    var didSelectTab: (() -> Void)?

    private var renderedSideInsets: (CGFloat, CGFloat) = (0, 0)

    private let hoverScheduler: any BrowserMobileSidebarHoverScheduling
    private let suppliedTableView: UITableView?
    private var folderHoverCandidate: FolderHoverCandidate?
    private var folderExpansionCache: FolderExpansionCache?
    private weak var hoverDropSession: (any UIDropSession)?
    private var transientExpandedFolderIDs = Set<String>()
    private var renderedAvailableTabIDs = Set<String>()
    private var isApplyingHoverProjection = false

    private var rows = [[Row]]()
    private var renderedSnapshot: BrowserTabSessionSnapshot?
    private var renderedTabs = [String: BrowserMobileTab]()
    private weak var renderedDocument: BrowserMobileProfileDocument?
    private var renderedSpaceID: String?
    private var activeSource: BrowserMobileSidebarDragSession?
    private var observedDragMembershipRevision: Int?
    private var initialDragItems = [BrowserSyncEntityReference: UIDragItem]()
    private var suppliedInitialItems = Set<BrowserSyncEntityReference>()
    private var sourceSessionID: ObjectIdentifier?
    private var dropSessionID: ObjectIdentifier?
    private var hover: DropHover?
    private weak var dragScene: UIWindowScene?
    private var highlightedFolder: IndexPath?
    private var needsStructuralRefresh = false
    private var isCommittingDrop = false
    private var dragAdmissionSuspended = false
    private let insertionLine = UIView()
    private var capturedTargets = [TargetKey: BrowserMobileSidebarDrop.Target]()
    private var planCache: PlanCache?
    private var terminalRefreshTask: Task<Void, Never>?

    private let spaceActions = UIBarButtonItem(image: UIImage(systemName: "ellipsis.circle"), menu: nil)
    private var moreSpaces: UIBarButtonItem?
    private var renderedCapacity = 0
    private let phoneTitleButton = UIButton(type: .system)
    private var phoneSpaceItems = [String: UIBarButtonItem]()
    /// Set while the Spaces page sideways, by a drag or a Space's button.
    private var phonePager: PhonePager?
    /// Set while a folder opens or closes, so its rows move instead of the
    /// table reloading.
    private var rowChangeAnimation: RowChangeAnimation?
    /// The drag session UIKit began, as opposed to one it only asked items for.
    private var startedSessionID: ObjectIdentifier?
    private weak var phoneSpacePan: UIPanGestureRecognizer?

    var sidebarDragHasHoverProjection: Bool { isApplyingHoverProjection }

    var sidebarDragHasNativeHold: Bool {
        sourceSessionID != nil || dropSessionID != nil || isCommittingDrop || isApplyingHoverProjection
    }

    private var isHoldingRows: Bool {
        sidebarDragHasNativeHold || activeSource?.isHoldingRows == true
    }

    private var acceptsSidebarDrops: Bool {
        !dragAdmissionSuspended && viewIfLoaded?.window?.windowScene?.activationState == .foregroundActive
    }

    /// The line between pinned tabs and Today, when both have rows.
    private var showsPhoneDivider: Bool {
        rows.count > 2 && !rows[2].isEmpty && rows.prefix(2).contains { !$0.isEmpty }
    }

    /// The tabs the rows list: the Spaces' tabs, or a window's own tabs without a profile.
    private var listedTabs: [BrowserMobileTab] {
        workspace.profileDocument == nil ? workspace.tabs : workspace.spaceTabs
    }

    /// The listed tabs of the Space on screen: its own and the Favorites.
    private var spaceListedTabs: [BrowserMobileTab] {
        guard workspace.profileDocument != nil else { return workspace.tabs }
        return listedTabs.filter { $0.placement == .app || $0.spaceID == workspace.selectedSpaceID }
    }

    /// The Space tab the open mobile tab shows, marked in the rows.
    private var highlightedTabID: String? { highlightedTabID(inSpace: workspace.selectedSpaceID) }

    /// Previews include the side insets. A full-width step takes every row
    /// past the screen edge, including the area under a vertical tab bar.
    private var phonePageWidth: CGFloat { max(tableView.bounds.width, 1) }

    private var spaceCapacity: Int {
        guard BrowserMobileTabLayout.isDuo else { return .max }
        // A folded rail shares its height with status and Space actions.
        // When unfolded, the horizontal toolbar uses 56 pt per button.
        let insets = tableView.safeAreaInsets
        if max(insets.left, insets.right) > 0 || tableView.bounds.width < 500 {
            return max(2, Int((tableView.bounds.height - 272) / 52))
        }
        return max(2, Int((tableView.bounds.width - 48) / 56))
    }

    init(
        workspace: BrowserMobileWorkspace,
        hoverScheduler: any BrowserMobileSidebarHoverScheduling = BrowserMobileSidebarHoverScheduler(),
        tableView: UITableView? = nil,
    ) {
        self.workspace = workspace
        self.hoverScheduler = hoverScheduler
        self.suppliedTableView = tableView
        super.init(style: .grouped)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        if let suppliedTableView {
            tableView = suppliedTableView
        } else {
            super.loadView()
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        navigationController?.setNavigationBarHidden(false, animated: animated)
        navigationController?.setToolbarHidden(false, animated: animated)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.dataSource = self
        tableView.delegate = self
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Tab")
        tableView.accessibilityIdentifier = "browser.tabs"
        tableView.dragDelegate = self
        tableView.dropDelegate = self
        tableView.dragInteractionEnabled = true
        tableView.estimatedRowHeight = 60
        for name in [
            UIScene.willDeactivateNotification,
            UIScene.didActivateNotification,
            UIScene.didEnterBackgroundNotification,
            UIScene.didDisconnectNotification,
        ] {
            NotificationCenter.default.addObserver(
                self, selector: #selector(sidebarDragSceneChanged(_:)), name: name, object: nil,
            )
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(refreshVisibleRows), name: BrowserMobileFavicons.didChange, object: nil,
        )
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Self, _) in
            self.refreshVisibleRows()
        }
        configurePhoneSheet()
        render()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        keepPhoneToolbarBlurred()
        if BrowserMobileTabLayout.isDuo, renderedCapacity != spaceCapacity {
            renderPhoneSheet(workspace.profileDocument)
        }
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        let sides = (tableView.safeAreaInsets.left, tableView.safeAreaInsets.right)
        if sides != renderedSideInsets {
            renderedSideInsets = sides
            // The selected row's highlight keeps clear of the sides.
            tableView.reconfigureRows(at: tableView.indexPathsForVisibleRows ?? [])
        }
    }

    override func numberOfSections(in _: UITableView) -> Int { rows.count }
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        endPhonePaging()
        dragAdmissionSuspended = true
        terminalRefreshTask?.cancel()
        terminalRefreshTask = nil
        endSidebarDragForSceneLoss()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        dragAdmissionSuspended = view.window?.windowScene?.activationState != .foregroundActive
        render()
    }

    override func tableView(_: UITableView, heightForHeaderInSection section: Int) -> CGFloat {
        section == 2 && showsPhoneDivider ? 21 : .leastNormalMagnitude
    }

    override func tableView(_: UITableView, heightForFooterInSection _: Int) -> CGFloat { .leastNormalMagnitude }

    override func tableView(_: UITableView, viewForHeaderInSection section: Int) -> UIView? {
        guard section == 2, showsPhoneDivider else { return nil }
        let header = UIView()
        let line = UIView()
        line.backgroundColor = UIColor(white: 1, alpha: 0.14)
        line.translatesAutoresizingMaskIntoConstraints = false
        header.addSubview(line)
        NSLayoutConstraint.activate([
            line.leadingAnchor.constraint(equalTo: header.leadingAnchor, constant: 29),
            line.trailingAnchor.constraint(equalTo: header.trailingAnchor, constant: -29),
            line.centerYAnchor.constraint(equalTo: header.centerYAnchor),
            line.heightAnchor.constraint(equalToConstant: 1),
        ])
        return header
    }

    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int {
        rows.indices.contains(section) ? rows[section].count : 0
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Tab", for: indexPath)
        configure(cell, at: indexPath)
        return cell
    }

    override func tableView(_: UITableView, didSelectRowAt indexPath: IndexPath) {
        guard !isHoldingRows else { return }
        switch row(at: indexPath) {
        case .tab(let id, _):
            if workspace.profileDocument != nil {
                // A Space tab opens as a mobile tab; the Space keeps its own.
                guard workspace.openSpaceTab(id: id) != nil else { return }
            } else {
                guard workspace.tabs.contains(where: { $0.id == id }) else { return }
                workspace.selectTab(id: id)
            }
            didSelectTab?()
        case .folder(let id, _):
            guard let document = workspace.profileDocument,
                  let folder = document.snapshot.pinnedTabFolders?.first(where: { $0.id == id }) else { return }
            // Its rows make room and fade in, or close up, as on the Mac;
            // the change can render as it is made.
            rowChangeAnimation = folder.isExpanded ? .folderCollapse : .folderExpand
            document.setFolderExpanded(id: id, isExpanded: !folder.isExpanded)
            render()
            rowChangeAnimation = nil
        case nil: break
        }
    }

    override func tableView(_: UITableView, willSelectRowAt indexPath: IndexPath) -> IndexPath? {
        isHoldingRows ? nil : indexPath
    }

    override func tableView(_: UITableView, willDeselectRowAt indexPath: IndexPath) -> IndexPath? {
        isHoldingRows ? nil : indexPath
    }

    override func tableView(_: UITableView, contextMenuConfigurationForRowAt indexPath: IndexPath, point _: CGPoint)
        -> UIContextMenuConfiguration?
    {
        guard let row = row(at: indexPath) else { return nil }
        workspace.dismissFindInPage()
        return UIContextMenuConfiguration(actionProvider: { [weak self] _ in self?.menu(for: row) })
    }

    override func scrollViewDidScroll(_ scrollView: UIScrollView) {
        // The table keeps scrolling enabled while the pages move, or its edge
        // effect under the toolbar would go, so its rows are held in place.
        if scrollView === tableView, let pager = phonePager, tableView.contentOffset.y != pager.lockedOffsetY {
            tableView.contentOffset.y = pager.lockedOffsetY
        }
        guard scrollView === tableView, !isApplyingHoverProjection, let session = hoverDropSession else { return }
        _ = tableView(tableView, dropSessionDidUpdate: session, withDestinationIndexPath: nil)
    }

    /// A long press asks for drag items before UIKit knows whether a drag or
    /// the row's menu wins. When the menu wins, no drag session begins or
    /// ends, so the rows it held are let go once the menu closes.
    override func tableView(
        _: UITableView, willEndContextMenuInteraction _: UIContextMenuConfiguration,
        animator: (any UIContextMenuInteractionAnimating)?,
    ) {
        guard let sessionID = sourceSessionID else { return }
        let release = { [weak self] in
            guard let self, sourceSessionID == sessionID, startedSessionID != sessionID else { return }
            needsStructuralRefresh = true
            endSourceSession()
        }
        if let animator {
            animator.addCompletion(release)
        } else {
            release()
        }
    }

    private static func phonePagerRubberBand(_ overshoot: CGFloat) -> CGFloat {
        CGFloat(coreOverscrollOffset(distance: Double(overshoot), dimension: 120, resistance: 1))
    }

    func render() {
        guard isViewLoaded else { return }
        // The table changes once the pages over it have settled, so the bars'
        // edge effects keep what they show while the pages move.
        guard phonePager == nil else { return }
        if isHoldingRows || tableView.hasUncommittedUpdates {
            needsStructuralRefresh = true
            if renderedSpaceID != workspace.selectedSpaceID || renderedDocument !== workspace.profileDocument {
                cancelSidebarDrag()
            }
            if !isHoldingRows {
                scheduleTerminalRefresh()
            }
            return
        }
        if let document = workspace.profileDocument {
            // A new profile has no Space until sign-in brings the computers' or one is made.
            let hasNoSpaces = workspace.isReady && workspace.spaces.isEmpty
            applyRows(
                hasNoSpaces
                    ? []
                    : sharedRows(
                        document.snapshot, spaceID: workspace.selectedSpaceID,
                        available: Set(spaceListedTabs.map(\.id)), expanded: [],
                    ),
                snapshot: document.snapshot,
            )
            if hasNoSpaces {
                var empty = UIContentUnavailableConfiguration.empty()
                empty.image = UIImage(systemName: "square.stack")
                empty.text = String(mobile: "No Spaces Yet")
                empty
                    .secondaryText =
                    String(
                        mobile: "Sign in to sync Spaces from your Mac, or choose New Space from the Spaces button above.",
                    )
                contentUnavailableConfiguration = empty
            } else {
                contentUnavailableConfiguration = nil
            }
        } else {
            applyRows([workspace.tabs.map { .tab($0.id, depth: 0) }], snapshot: nil)
        }
        renderPhoneSheet(workspace.profileDocument)
    }

    func tableView(
        _: UITableView,
        itemsForBeginning session: any UIDragSession,
        at indexPath: IndexPath,
    ) -> [UIDragItem] {
        let sessionID = ObjectIdentifier(session)
        if sourceSessionID == sessionID, let payload = activeSource {
            guard !payload.isCancelled, !payload.isCommitted, payload.document === workspace.profileDocument,
                  payload.spaceID == workspace.selectedSpaceID, let row = row(at: indexPath) else { return [] }
            return initialDragItem(for: row.reference)
        }
        guard !isHoldingRows, acceptsSidebarDrops, workspace.isReady, let document = workspace.profileDocument,
              document.canEdit,
              let row = row(at: indexPath),
              let source = BrowserMobileSidebarDrop.source(items: [row.reference], in: document.snapshot),
              source.items.contains(row.reference) else { return [] }
        let payload = BrowserMobileSidebarDragSession(
            owner: self,
            document: document,
            spaceID: workspace.selectedSpaceID,
            source: source,
            sourceSessionID: sessionID,
        )
        initialDragItems.removeAll(keepingCapacity: true)
        suppliedInitialItems.removeAll(keepingCapacity: true)
        for reference in source.items {
            let label = dragLabel(for: reference)
            let item = UIDragItem(itemProvider: NSItemProvider(object: label as NSString))
            item.localObject = payload
            initialDragItems[reference] = item
        }
        payload.setInitialItems(Array(initialDragItems.values))
        session.localContext = payload
        activeSource = payload
        observedDragMembershipRevision = payload.membershipRevision
        dragScene = view.window?.windowScene
        sourceSessionID = sessionID
        becomeFirstResponder()
        return initialDragItem(for: row.reference)
    }

    func tableView(
        _ tableView: UITableView,
        itemsForAddingTo session: any UIDragSession,
        at indexPath: IndexPath,
        point: CGPoint,
    ) -> [UIDragItem] {
        guard acceptsSidebarDrops, workspace.isReady, let document = workspace.profileDocument, document.canEdit,
              let payload = activeSource, payload.canAddItems, ownsSidebarDrag(payload),
              session.localContext as? BrowserMobileSidebarDragSession === payload,
              ObjectIdentifier(session) == payload.sourceSessionID, payload.matches(session.items),
              renderedDocument === document, renderedSpaceID == workspace.selectedSpaceID,
              tableView.indexPathForRow(at: point) == indexPath, let row = row(at: indexPath),
              !payload.source.items.contains(row.reference), let snapshot = renderedSnapshot,
              let addition = BrowserMobileSidebarDrop.source(item: row.reference, in: snapshot)
        else { return [] }
        let references = Set(payload.source.items).union(addition.items)
        let ordered = rows.flatMap(\.self).map(\.reference).filter { references.contains($0) }
        guard let capturedGroup = BrowserMobileSidebarDrop.source(items: ordered, in: snapshot),
              capturedGroup.items == ordered,
              let extended = BrowserMobileSidebarDrop.extending(
                  source: payload.source, adding: addition, orderedItems: ordered, in: document.snapshot,
              ) else { return [] }
        let item = UIDragItem(itemProvider: NSItemProvider(object: dragLabel(for: row.reference) as NSString))
        item.localObject = payload
        guard payload.append(item, source: extended) else { return [] }
        initialDragItems[row.reference] = item
        suppliedInitialItems.insert(row.reference)
        return [item]
    }

    func tableView(_: UITableView, dragSessionAllowsMoveOperation _: any UIDragSession) -> Bool { true }
    func tableView(_: UITableView, dragSessionIsRestrictedToDraggingApplication _: any UIDragSession) -> Bool { true }

    func tableView(_: UITableView, dragSessionWillBegin session: any UIDragSession) {
        startedSessionID = ObjectIdentifier(session)
    }

    func tableView(_: UITableView, dragSessionDidEnd session: any UIDragSession) {
        guard sourceSessionID == ObjectIdentifier(session) else { return }
        endSourceSession()
    }

    func tableView(_: UITableView, canHandle session: any UIDropSession) -> Bool { payload(for: session) != nil }

    func tableView(_: UITableView, dropSessionDidEnter session: any UIDropSession) {
        guard let payload = payload(for: session), joinSidebarDrag(payload) else { return }
        dropSessionID = ObjectIdentifier(session)
    }

    func tableView(_: UITableView, dropSessionDidExit session: any UIDropSession) {
        guard dropSessionID == ObjectIdentifier(session) else { return }
        cancelPendingFolderExpansion(clearSession: true)
        dropSessionID = nil
        hover = nil
        clearDropFeedback()
        activeSource?.notifyParticipants()
        finishInteractionIfPossible()
    }

    func tableView(_: UITableView, dropSessionDidEnd session: any UIDropSession) {
        guard dropSessionID == ObjectIdentifier(session) else { return }
        cancelPendingFolderExpansion(clearSession: true)
        dropSessionID = nil
        hover = nil
        clearDropFeedback()
        activeSource?.notifyParticipants()
        finishInteractionIfPossible()
    }

    func tableView(
        _ tableView: UITableView,
        dropSessionDidUpdate session: any UIDropSession,
        withDestinationIndexPath _: IndexPath?,
    ) -> UITableViewDropProposal {
        clearDropFeedback()
        guard !isApplyingHoverProjection,
              let payload = payload(for: session), joinSidebarDrag(payload), let document = workspace.profileDocument,
              let target = dropTarget(at: session.location(in: tableView))
        else {
            cancelPendingFolderExpansion()
            hover = nil
            return .init(operation: .forbidden)
        }
        hoverDropSession = session
        dropSessionID = ObjectIdentifier(session)
        let canMove = validatedPlan(source: payload.source, target: target.target, snapshot: document.snapshot) != nil
        updateFolderExpansion(session: session, payload: payload, target: target)
        guard canMove else {
            hover = nil
            return .init(operation: .forbidden)
        }
        hover = target
        if let index = target.insideFolder, let cell = tableView.cellForRow(at: index) {
            var background = UIBackgroundConfiguration.listCell()
            background.backgroundColor = view.tintColor.withAlphaComponent(0.16)
            cell.backgroundConfiguration = background
            highlightedFolder = index
        } else {
            insertionLine.backgroundColor = view.tintColor
            insertionLine.isUserInteractionEnabled = false
            insertionLine.accessibilityIdentifier = "browser.dropBoundary"
            insertionLine.frame = CGRect(
                x: tableView.layoutMargins.left + target.indentation,
                y: target.point.y - 1,
                width: max(
                    0,
                    tableView.bounds.width - tableView.layoutMargins.left - tableView.layoutMargins.right - target
                        .indentation,
                ),
                height: 2,
            )
            if insertionLine.superview == nil {
                tableView.addSubview(insertionLine)
            }
            tableView.bringSubviewToFront(insertionLine)
            insertionLine.isHidden = false
        }
        // Flattened folder rows do not share UIKit's insertion index semantics.
        // Draw the exact sibling boundary, including the whole visible subtree.
        return .init(
            operation: .move,
            intent: target.insideFolder == nil
                ? .unspecified
                : .insertIntoDestinationIndexPath,
        )
    }

    func tableView(_ tableView: UITableView, performDropWith coordinator: any UITableViewDropCoordinator) {
        guard !isApplyingHoverProjection, coordinator.proposal.operation == .move,
              let payload = payload(for: coordinator.session), let document = workspace.profileDocument,
              matches(coordinator.items.map(\.dragItem), payload: payload),
              dropSessionID == ObjectIdentifier(coordinator.session), let hover,
              let finalTarget = dropTarget(at: coordinator.session.location(in: tableView)),
              finalTarget.target == hover.target,
              coordinator.proposal
                .intent == (hover.insideFolder == nil ? .unspecified : .insertIntoDestinationIndexPath),
              let plan = validatedPlan(source: payload.source, target: hover.target, snapshot: document.snapshot)
        else { return }
        // Keep the data source frozen through synchronous document observers and
        // UIKit's drop animation. The terminal refresh reads the latest tree.
        isCommittingDrop = true
        defer {
            isCommittingDrop = false
            activeSource?.notifyParticipants()
            finishInteractionIfPossible()
        }
        guard let batchID = commit(plan, document: document, payload: payload) else { return }
        let target = UIDragPreviewTarget(container: tableView, center: hover.point)
        for item in coordinator.items {
            let itemID = ObjectIdentifier(item.dragItem)
            coordinator.drop(item.dragItem, to: target).addCompletion { [payload] _ in
                payload.finishAnimation(itemID: itemID, batchID: batchID)
            }
        }
    }

    func tabMenu(id: String) -> UIMenu? {
        guard let tab = listedTabs.first(where: { $0.id == id }) else { return nil }
        guard let document = workspace.profileDocument else {
            return UIMenu(children: [UIAction(
                title: String(mobile: "Close Tab"),
                image: UIImage(systemName: "xmark"),
                attributes: .destructive,
            ) { [weak self] _ in self?.removeTab(id: id) }])
        }
        let disabled: UIMenuElement.Attributes = document.canEdit ? [] : .disabled
        var actions = [UIMenuElement]()
        if tab.placement != .app {
            actions.append(UIAction(
                title: tab.placement == .spacePinned
                    ? String(mobile: "Unpin")
                    : String(mobile: "Pin"),
                image: UIImage(systemName: tab.placement == .spacePinned ? "pin.slash" : "pin"),
                attributes: disabled,
            ) { [weak document] _ in
                document?.setTabPinned(id: id, isPinned: tab.placement != .spacePinned)
            })
        }
        actions.append(UIAction(
            title: tab.placement == .app
                ? String(mobile: "Remove from Favorites")
                : String(mobile: "Add to Favorites"),
            image: UIImage(systemName: "star"),
            attributes: disabled,
        ) { [weak self, weak document] _ in
            document?.setPlacement(
                tabID: id,
                placement: tab.placement == .app ? .temporary : .app,
                spaceID: tab.placement == .app ? self?.workspace.selectedSpaceID : nil,
            )
        })
        actions.append(UIAction(
            title: String(mobile: "Rename"),
            image: UIImage(systemName: "pencil"),
            attributes: disabled,
        ) { [weak self, weak document] _ in
            let latest = self?.listedTabs.first { $0.id == id }
            self?.prompt(
                title: String(mobile: "Rename"),
                value: latest?.userTitleOverride ?? latest?.title ?? "",
                allowsEmpty: true,
            ) { [weak document] in
                document?.renameTab(id: id, title: $0)
            }
        })
        actions.append(moveMenu(item: .init(entityType: .tab, entityID: id), document: document))
        actions.append(UIAction(
            title: tab.placement == .temporary
                ? String(mobile: "Close Tab")
                : String(mobile: "Remove"),
            image: UIImage(systemName: "xmark"),
            attributes: disabled.union(.destructive),
        ) { [weak self] _ in self?.removeTab(id: id) })
        return UIMenu(children: actions)
    }

    func folderMenu(id: String) -> UIMenu? {
        guard let document = workspace.profileDocument,
              let folder = document.snapshot.pinnedTabFolders?.first(where: { $0.id == id }) else { return nil }
        let disabled: UIMenuElement.Attributes = document.canEdit ? [] : .disabled
        return UIMenu(children: [
            UIAction(
                title: String(mobile: "Rename"),
                image: UIImage(systemName: "pencil"),
                attributes: disabled,
            ) { [weak self, weak document] _ in
                guard let value = document?.snapshot.pinnedTabFolders?.first(where: { $0.id == id })?.title
                else { return }
                self?
                    .prompt(title: String(mobile: "Rename"), value: value) { [weak document] in
                        document?.renameFolder(
                            id: id,
                            title: $0,
                        )
                    }
            },
            UIAction(
                title: String(mobile: "New Folder"),
                image: UIImage(systemName: "folder.badge.plus"),
                attributes: disabled,
            ) { [weak self, weak document] _ in
                guard let current = document?.snapshot.pinnedTabFolders?.first(where: { $0.id == id }) else { return }
                self?.createFolder(spaceID: current.spaceID, parent: id)
            },
            moveMenu(item: .init(entityType: .folder, entityID: id), document: document),
            UIAction(
                title: String(mobile: "Delete Folder and Contents"),
                image: UIImage(systemName: "trash"),
                attributes: disabled.union(.destructive),
            ) { [weak self, weak document] _ in
                self?.confirmFolderRemoval(title: folder.title) { [weak document] in document?.delete(entity: .init(
                    entityType: .folder,
                    entityID: id,
                )) }
            },
        ])
    }

    func sidebarDragSessionDidChange(_ session: BrowserMobileSidebarDragSession) {
        guard activeSource === session else { return }
        if observedDragMembershipRevision != session.membershipRevision {
            observedDragMembershipRevision = session.membershipRevision
            cancelPendingFolderExpansion(clearSession: true)
            hover = nil
            planCache = nil
            folderExpansionCache = nil
            clearDropFeedback()
        }
        if session.isCancelled || session.isCommitted {
            cancelPendingFolderExpansion(clearSession: true)
        }
        if session.isCancelled {
            hover = nil
            clearDropFeedback()
        }
        if session.isCommitted {
            needsStructuralRefresh = true
        }
        finishInteractionIfPossible()
    }

    func updateSidebarDragSceneState(_ state: UIScene.ActivationState) {
        switch state {
        case .foregroundActive: dragAdmissionSuspended = false
        case .foregroundInactive:
            cancelPendingFolderExpansion(clearSession: true)
            dragAdmissionSuspended = true
            hover = nil
            clearDropFeedback()
        case .background,
             .unattached:
            dragAdmissionSuspended = true
            endSidebarDragForSceneLoss()
        @unknown default:
            dragAdmissionSuspended = true
            endSidebarDragForSceneLoss()
        }
    }

    /// The toolbar blurs what is under it only while the table's rows reach
    /// under it, so rows that end above it get an empty footer reaching a
    /// point under it: the blur stays the same however many rows there are.
    private func keepPhoneToolbarBlurred() {
        let footer = tableView.tableFooterView?.frame.height ?? 0
        let rowsEnd = tableView.contentSize.height - footer
        let visible = tableView.bounds.height - tableView.adjustedContentInset.top
            - tableView.adjustedContentInset.bottom
        let toolbar = navigationController.map { !$0.isToolbarHidden } ?? false
        let height = toolbar ? max(0, visible + 1 - rowsEnd) : 0
        guard abs(height - footer) > 0.5 else { return }
        let offset = tableView.contentOffset
        tableView.tableFooterView = height > 0
            ? UIView(frame: CGRect(x: 0, y: 0, width: tableView.bounds.width, height: height))
            : nil
        tableView.contentOffset = offset
    }

    /// The tab of `spaceID` the open mobile tab shows.
    private func highlightedTabID(inSpace spaceID: String?) -> String? {
        guard workspace.profileDocument != nil else { return workspace.selectedTabID }
        guard let selected = workspace.selectedTab, !selected.isPrivate else { return nil }
        return workspace.spaceTabs
            .first {
                ($0.placement == .app || $0.spaceID == spaceID) && $0.urlString == selected.urlString
            }?.id
    }

    private func endSourceSession() {
        cancelPendingFolderExpansion(clearSession: true)
        sourceSessionID = nil
        startedSessionID = nil
        initialDragItems.removeAll(keepingCapacity: true)
        suppliedInitialItems.removeAll(keepingCapacity: true)
        activeSource?.notifyParticipants()
        finishInteractionIfPossible()
    }

    private func configurePhoneSheet() {
        tableView.backgroundColor = Self.phoneSheetColor
        tableView.separatorStyle = .none
        tableView.rowHeight = 56
        tableView.estimatedRowHeight = 56
        tableView.sectionHeaderTopPadding = 0
        tableView.estimatedSectionHeaderHeight = 0
        tableView.estimatedSectionFooterHeight = 0
        // A grouped table leaves room above its first section without a header view.
        tableView.tableHeaderView = UIView(frame: CGRect(x: 0, y: 0, width: 0, height: CGFloat.leastNormalMagnitude))
        tableView.showsVerticalScrollIndicator = false
        let bar = UINavigationBarAppearance()
        bar.configureWithTransparentBackground()
        navigationItem.standardAppearance = bar
        navigationItem.scrollEdgeAppearance = bar
        let toolbar = UIToolbarAppearance()
        toolbar.configureWithOpaqueBackground()
        toolbar.backgroundColor = UIColor(white: 0.26, alpha: 1)
        toolbar.shadowColor = .clear
        navigationController?.toolbar.standardAppearance = toolbar
        navigationController?.toolbar.scrollEdgeAppearance = toolbar
        navigationController?.view.backgroundColor = Self.phoneSheetColor
        phoneTitleButton.showsMenuAsPrimaryAction = true
        phoneTitleButton.accessibilityIdentifier = "browser.spaces"
        phoneTitleButton.contentHorizontalAlignment = .leading
        phoneTitleButton.titleLabel?.lineBreakMode = .byTruncatingTail
        let title = UIBarButtonItem(customView: phoneTitleButton)
        title.hidesSharedBackground = true
        // New Tab, Archive and Account live in the switcher and Settings.
        navigationItem.leftBarButtonItems = [title]
        if BrowserMobileTabLayout.isDuo, let close = navigationItem.rightBarButtonItem {
            spaceActions.accessibilityLabel = String(mobile: "Spaces")
            spaceActions.accessibilityIdentifier = "browser.space.actions"
            if #available(iOS 27.1, *) { spaceActions.axisBehavior = .verticalPreferred }
            navigationItem.rightBarButtonItems = [close, spaceActions]
        }
        let pan = UIPanGestureRecognizer(target: self, action: #selector(phoneSpacePanned(_:)))
        pan.delegate = self
        tableView.addGestureRecognizer(pan)
        phoneSpacePan = pan
    }

    private func setPhoneTitle(_ title: String) {
        var configuration = UIButton.Configuration.plain()
        configuration.attributedTitle = AttributedString(
            title,
            attributes: AttributeContainer([
                .font: UIFont.systemFont(ofSize: 22, weight: .bold), .foregroundColor: UIColor.white,
            ]),
        )
        configuration.contentInsets = .init(top: 0, leading: 12, bottom: 0, trailing: 0)
        configuration.titleLineBreakMode = .byTruncatingTail
        phoneTitleButton.configuration = configuration
    }

    private func highlightPhoneSpace(_ id: String?) {
        for (spaceID, item) in phoneSpaceItems {
            if BrowserMobileTabLayout.isDuo { item.isSelected = spaceID == id }
            else { item.tintColor = spaceID == id ? .white : UIColor(white: 1, alpha: 0.3) }
            item.accessibilityTraits = spaceID == id ? [.button, .selected] : [.button]
        }
        moreSpaces?.isSelected = !phoneSpaceItems.keys.contains { $0 == id }
    }

    private func phoneSpaceTitle(_ id: String?) -> String {
        workspace.spaces.first { $0.id == id }?.title ?? String(mobile: "Spaces")
    }

    @objc private func phoneSpacePanned(_ gesture: UIPanGestureRecognizer) {
        let spaces = workspace.spaces
        guard let host = tableView.superview,
              let index = spaces.firstIndex(where: { $0.id == workspace.selectedSpaceID }) else { return }
        let width = phonePageWidth
        switch gesture.state {
        case .began, .changed:
            let pager = phonePager ?? beginPhonePaging()
            if gesture.state == .began {
                // A page caught while it settles goes on from where it is.
                stopSettlingPhonePager()
                pager.dragStart = pager.offset
            }
            // Past the first or the last Space the row gives only a little.
            let raw = pager.dragStart + gesture.translation(in: host).x
            let upper = CGFloat(index) * width
            let lower = -CGFloat(spaces.count - 1 - index) * width
            pager.offset =
                if raw > upper {
                    upper + Self.phonePagerRubberBand(raw - upper)
                } else if raw < lower {
                    lower - Self.phonePagerRubberBand(lower - raw)
                } else {
                    raw
                }
            layoutPhonePager()
        case .cancelled, .ended, .failed:
            guard let pager = phonePager else { return }
            let velocity = gesture.state == .ended ? gesture.velocity(in: host).x : 0
            // Released past half a page, counting the flick, it turns one
            // page, never past the pages already in view.
            let moved = -pager.offset / width
            let projected = (-(pager.offset + velocity * 0.15) / width).rounded()
            let step = gesture.state == .ended
                ? Int(min(max(projected, moved.rounded(.down)), moved.rounded(.up)))
                : 0
            settlePhonePager(on: min(max(index + step, 0), spaces.count - 1), velocity: velocity)
        default: break
        }
    }

    /// Puts still pages of the Spaces over the rows, the selected one as it
    /// is scrolled, so the row of pages can move without the table.
    @discardableResult private func beginPhonePaging() -> PhonePager {
        if let phonePager { return phonePager }
        let pager = PhonePager()
        // In the table, so the pages fade under the bars as the rows do.
        pager.cover.backgroundColor = Self.phoneSheetColor
        pager.cover.clipsToBounds = true
        tableView.addSubview(pager.cover)
        // A scroll still gliding stops where it is, and the rows hold still
        // under the pages.
        tableView.setContentOffset(tableView.contentOffset, animated: false)
        pager.lockedOffsetY = tableView.contentOffset.y
        phonePager = pager
        if let id = workspace.selectedSpaceID {
            pager.pages[id] = phoneSpacePreview(for: id)
        }
        phoneTitleButton.alpha = 0
        return pager
    }

    /// Selects the Space on page `target` at once and lets the row of pages
    /// settle on it from where it is, at `velocity`.
    private func settlePhonePager(on target: Int, velocity: CGFloat) {
        guard let pager = phonePager else { return }
        let spaces = workspace.spaces
        if let index = spaces.firstIndex(where: { $0.id == workspace.selectedSpaceID }), target != index,
           spaces.indices.contains(target)
        {
            // The pages stay where they are while the Space under them changes.
            pager.offset += CGFloat(target - index) * phonePageWidth
            workspace.dismissFindInPage()
            workspace.selectSpace(id: spaces[target].id)
        }
        pager.settle = (CACurrentMediaTime(), pager.offset, velocity)
        if pager.link == nil {
            let link = CADisplayLink(target: self, selector: #selector(stepPhonePager))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
            link.add(to: .main, forMode: .common)
            pager.link = link
        }
        layoutPhonePager()
    }

    private func stopSettlingPhonePager() {
        phonePager?.link?.invalidate()
        phonePager?.link = nil
        phonePager?.settle = nil
    }

    /// The Mac sidebar's slide between Spaces: critically damped, 0.2 s response.
    @objc private func stepPhonePager() {
        guard let pager = phonePager, let settle = pager.settle else { return }
        let omega = 2 * CGFloat.pi / 0.2
        let time = CGFloat(CACurrentMediaTime() - settle.start)
        let pull = settle.velocity + omega * settle.from
        let decay = exp(-omega * time)
        let offset = (settle.from + pull * time) * decay
        let velocity = (settle.velocity - omega * pull * time) * decay
        if abs(offset) < 0.5, abs(velocity) < 20 {
            endPhonePaging()
            return
        }
        pager.offset = offset
        layoutPhonePager()
    }

    /// Lays out the pages, moves the Space's name a little with its page, and
    /// lights the Space nearest the middle in the toolbar.
    private func layoutPhonePager() {
        guard let pager = phonePager else { return }
        let spaces = workspace.spaces
        guard let base = spaces.firstIndex(where: { $0.id == workspace.selectedSpaceID }) else {
            endPhonePaging()
            return
        }
        let width = phonePageWidth
        pager.cover.frame = tableView.bounds
        placePhonePagerCover(pager.cover)
        let host = (navigationController?.navigationBar).map { phonePagerTitleClip(pager, in: $0) }
        for (index, space) in spaces.enumerated() {
            let x = CGFloat(index - base) * width + pager.offset
            guard abs(x) < tableView.bounds.width else {
                pager.pages[space.id]?.removeFromSuperview()
                pager.titles[space.id]?.isHidden = true
                continue
            }
            let page = pager.pages[space.id] ?? phoneSpacePreview(for: space.id)
            pager.pages[space.id] = page
            if page.superview !== pager.cover {
                pager.cover.addSubview(page)
            }
            page.frame.origin = CGPoint(x: x, y: 0)
            guard let host, phoneTitleButton.window != nil else { continue }
            let title = pager.titles[space.id] ?? phoneTitleLabel(space.id, in: host)
            pager.titles[space.id] = title
            title.isHidden = false
            // The name stays in the bar: it moves an eighth of its page's way
            // and is gone by half a page, so the next one comes in over the
            // second half without the two crossing.
            title.transform = CGAffineTransform(translationX: x / 8, y: 0)
            title.alpha = max(0, 1 - 2 * abs(x) / width)
        }
        let nearest = base + Int((-pager.offset / width).rounded())
        highlightPhoneSpace(spaces[min(max(nearest, 0), spaces.count - 1)].id)
    }

    /// The names slide in and out from under the close button, whose
    /// see-through circle would show them.
    private func phonePagerTitleClip(_ pager: PhonePager, in bar: UINavigationBar) -> UIView {
        let clip = pager.titleClip
        if clip.superview !== bar {
            clip.clipsToBounds = true
            clip.isUserInteractionEnabled = false
            bar.insertSubview(clip, at: 0)
        }
        let close = navigationItem.rightBarButtonItem?.customView
        let end = close.flatMap { $0.window == nil ? nil : $0.convert($0.bounds, to: bar).minX } ?? bar.bounds.width
        clip.frame = CGRect(x: 0, y: 0, width: end, height: bar.bounds.height)
        return clip
    }

    /// Over the rows, under the bars' edge effects the table holds above them,
    /// so those blur the pages as they blur the rows.
    private func placePhonePagerCover(_ cover: UIView) {
        let views = tableView.subviews.filter { $0 !== cover }
        let lastRow = views.lastIndex { $0 is UITableViewCell } ?? -1
        let effects = views.indices.first { index in
            index > lastRow && NSStringFromClass(type(of: views[index])).hasPrefix("_")
        }
        if let effects {
            tableView.insertSubview(cover, belowSubview: views[effects])
        } else {
            tableView.bringSubviewToFront(cover)
        }
    }

    /// Takes the still pages away once the row has settled: the table under
    /// them shows the same rows.
    private func endPhonePaging() {
        guard let pager = phonePager else { return }
        pager.link?.invalidate()
        phonePager = nil
        let changesSpace = renderedSpaceID != workspace.selectedSpaceID
        render()
        if changesSpace {
            tableView.setContentOffset(CGPoint(x: 0, y: -tableView.adjustedContentInset.top), animated: false)
        }
        tableView.layoutIfNeeded()
        pager.cover.removeFromSuperview()
        pager.titleClip.removeFromSuperview()
        phoneTitleButton.alpha = 1
    }

    /// A still copy of the title for `spaceID`, where the title button shows
    /// its text, under the bar's buttons.
    private func phoneTitleLabel(_ spaceID: String?, in host: UIView) -> UILabel {
        let label = UILabel()
        label.text = phoneSpaceTitle(spaceID)
        label.font = .systemFont(ofSize: 22, weight: .bold)
        label.textColor = .white
        label.lineBreakMode = .byTruncatingTail
        label.isUserInteractionEnabled = false
        let leading = phoneTitleButton.configuration?.contentInsets.leading ?? 0
        let frame = phoneTitleButton.convert(phoneTitleButton.bounds, to: host)
        let text = phoneTitleButton.titleLabel.map { $0.convert($0.bounds, to: host) }
        let x = text.map(\.minX).flatMap { $0.isFinite ? $0 : nil } ?? frame.minX + leading
        // As wide as the bar lets a name be, clear of the close button, not
        // as the button showing the current name is.
        let width = max(host.bounds.width - x - 64, frame.maxX - x, 0)
        label.frame = CGRect(x: x, y: frame.minY, width: width, height: frame.height)
        host.insertSubview(label, at: 0)
        return label
    }

    /// The rows `spaceID` shows, laid out as the table shows them: the
    /// selected Space's as scrolled, another's from the top.
    private func phoneSpacePreview(for spaceID: String) -> UIView {
        let preview = UIView(frame: CGRect(origin: .zero, size: tableView.bounds.size))
        preview.backgroundColor = Self.phoneSheetColor
        preview.clipsToBounds = true
        preview.isUserInteractionEnabled = false
        guard let document = workspace.profileDocument else { return preview }
        let tabs = listedTabs.filter { $0.placement == .app || $0.spaceID == spaceID }
        let sections = sharedRows(
            document.snapshot, spaceID: spaceID, available: Set(tabs.map(\.id)), expanded: [],
        )
        // The table's own rows are where the table has them.
        let live = spaceID == renderedSpaceID && sections == rows
        let top = tableView.contentOffset.y
        let selected = highlightedTabID(inSpace: spaceID)
        let width = tableView.bounds.width
        let rowX = tableView.visibleCells.first?.frame.minX ?? 0
        let rowWidth = tableView.visibleCells.first?.frame.width ?? width
        let rowHeight = tableView.rowHeight > 0 ? tableView.rowHeight : tableView.visibleCells.first?.frame.height ?? 44
        var y = tableView.adjustedContentInset.top + (rows.isEmpty ? 0 : tableView.rect(forSection: 0).minY)
        let divides = sections.count > 2 && !sections[2].isEmpty
            && sections.prefix(2).contains { !$0.isEmpty }
        for (section, sectionRows) in sections.enumerated() {
            if section == 2, divides {
                if live {
                    y = tableView.rectForHeader(inSection: 2).minY - top
                }
                let line = UIView(frame: CGRect(x: 29, y: y + 10, width: width - 58, height: 1))
                line.backgroundColor = UIColor(white: 1, alpha: 0.14)
                preview.addSubview(line)
                y += 21
            }
            for (item, row) in sectionRows.enumerated() {
                if live {
                    y = tableView.rectForRow(at: IndexPath(row: item, section: section)).minY - top
                }
                guard y < preview.bounds.height else { return preview }
                defer { y += rowHeight }
                guard y + rowHeight > 0 else { continue }
                let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
                cell.frame = CGRect(x: rowX, y: y, width: rowWidth, height: rowHeight)
                configure(cell, row: row, selectedTabID: selected)
                cell.layoutIfNeeded()
                preview.addSubview(cell)
            }
        }
        return preview
    }

    private func renderPhoneSheet(_ document: BrowserMobileProfileDocument?) {
        guard phonePager == nil else { return }
        setPhoneTitle(phoneSpaceTitle(workspace.selectedSpaceID))
        phoneTitleButton.menu = document.map(spaceMenu)
        phoneTitleButton.isEnabled = workspace.isReady && document != nil
        phoneTitleButton.frame.size = CGSize(width: max(view.bounds.width - 140, 120), height: 44)
        let duo = BrowserMobileTabLayout.isDuo
        if duo { spaceActions.menu = phoneTitleButton.menu }
        let spaces = workspace.spaces
        // Leave a separate menu button at the end of the rail when the
        // remaining Spaces would otherwise collapse into toolbar actions.
        renderedCapacity = spaceCapacity
        let visible = spaces.count > renderedCapacity ? renderedCapacity - 1 : spaces.count
        moreSpaces = nil
        var items = [UIBarButtonItem.flexibleSpace()]
        phoneSpaceItems.removeAll()
        for (index, space) in spaces.prefix(visible).enumerated() {
            if !duo, index > 0 { items.append(.fixedSpace(28)) }
            let selected = space.id == workspace.selectedSpaceID
            let item = UIBarButtonItem(
                title: space.title, image: UIImage(systemName: space.systemImageName),
                primaryAction: UIAction { [weak self] _ in self?.selectPhoneSpace(space.id) },
            )
            item.tintColor = duo ? nil : selected ? .white : UIColor(white: 1, alpha: 0.3)
            item.hidesSharedBackground = !duo
            if duo { item.isSelected = selected }
            item.accessibilityTraits = selected ? [.button, .selected] : [.button]
            item.accessibilityIdentifier = "browser.space.\(space.id)"
            // Held, the Space's icon offers renaming and deleting it.
            item.menu = document.map { spaceItemMenu(spaceID: space.id, document: $0) }
            // UIKit otherwise substitutes the long-press edit menu for
            // the tap action when it compresses a narrow toolbar.
            item.menuRepresentation = spaceChoice(space)
            phoneSpaceItems[space.id] = item
            items.append(item)
        }
        if visible < spaces.count {
            let menu = UIMenu(children: spaces.dropFirst(visible).map(spaceChoice))
            let more = UIBarButtonItem(image: UIImage(systemName: "ellipsis"), menu: menu)
            more.sharesBackground = false
            more.accessibilityIdentifier = "browser.spaces.more"
            more.accessibilityLabel = String(mobile: "Spaces")
            more.isSelected = spaces.dropFirst(visible).contains { $0.id == workspace.selectedSpaceID }
            moreSpaces = more
            items.append(more)
        }
        if !duo || tableView.bounds.width >= 500 { items.append(.flexibleSpace()) }
        setToolbarItems(spaces.count > 1 ? items : [], animated: false)
    }

    private func spaceChoice(_ space: BrowserSpaceSessionSnapshot) -> UIAction {
        UIAction(
            title: space.title,
            image: UIImage(systemName: space.systemImageName),
            state: workspace.selectedSpaceID == space.id ? .on : .off,
        ) { [weak self] _ in self?.selectPhoneSpace(space.id) }
    }

    /// The pages slide to the Space, as on the Mac.
    private func selectPhoneSpace(_ id: String) {
        guard id != workspace.selectedSpaceID, let target = workspace.spaces.firstIndex(where: { $0.id == id })
        else { return }
        guard view.window != nil, !isHoldingRows else {
            workspace.dismissFindInPage()
            workspace.selectSpace(id: id)
            render()
            return
        }
        beginPhonePaging()
        stopSettlingPhonePager()
        settlePhonePager(on: target, velocity: 0)
    }

    private func dragLabel(for item: BrowserSyncEntityReference) -> String {
        switch item.entityType {
        case .tab: renderedTabs[item.entityID].map(displayTitle) ?? String(mobile: "Tabs")
        case .folder: renderedSnapshot?.pinnedTabFolders?
            .first(where: { $0.id == item.entityID })?
            .title ?? String(mobile: "Tabs")
        case .space: String(mobile: "Spaces")
        }
    }

    private func initialDragItem(for reference: BrowserSyncEntityReference) -> [UIDragItem] {
        guard let item = initialDragItems[reference], suppliedInitialItems.insert(reference).inserted else { return [] }
        return [item]
    }

    private func configure(_ cell: UITableViewCell, at indexPath: IndexPath) {
        configure(cell, row: row(at: indexPath), selectedTabID: highlightedTabID)
    }

    private func configure(_ cell: UITableViewCell, row: Row?, selectedTabID: String?) {
        cell.accessoryType = .none
        cell.accessibilityTraits = [.button]
        cell.accessibilityIdentifier = nil
        cell.accessibilityValue = nil
        cell.contentConfiguration = nil
        cell.backgroundConfiguration = .listCell()
        var content = cell.defaultContentConfiguration()
        switch row {
        case .tab(let id, _):
            guard let tab = renderedTabs[id] else { return }
            content.text = displayTitle(tab)
            if tab.state.error == nil, let icon = favicon(forPage: tab.urlString) {
                content.image = icon
                content.imageProperties.maximumSize = CGSize(width: 22, height: 22)
                content.imageProperties.cornerRadius = 4
            } else {
                content.image = UIImage(systemName: tab.state.error == nil ? "globe" : "exclamationmark.circle")
            }
            content.imageProperties.reservedLayoutSize = CGSize(width: 24, height: 24)
            cell.accessibilityIdentifier = "browser.tab." + id
            cell.accessibilityTraits = selectedTabID == id ? [.button, .selected] : [.button]
        case .folder(let id, _):
            guard let folder = renderedSnapshot?.pinnedTabFolders?.first(where: { $0.id == id })
            else { return }
            let isExpanded = folder.isExpanded || transientExpandedFolderIDs.contains(id)
            content.text = folder.title
            content
                .image = UIImage(systemName: folder.systemImageName ?? (isExpanded ? "folder.fill" : "folder"))
            cell.accessibilityIdentifier = "browser.folder." + id
            cell.accessibilityValue = isExpanded
                ? String(mobile: "Expanded")
                : String(mobile: "Collapsed")
        case nil: break
        }
        let folderIcon = stylePhoneSheet(cell, content: &content, row: row, selectedTabID: selectedTabID)
        cell.contentConfiguration = content
        // Into the content view the configuration has set up.
        placeFolderIcon(folderIcon, in: cell, leading: content.directionalLayoutMargins.leading)
    }

    /// The site's icon; a mark too dark for a dark list sits on a light plate.
    private func favicon(forPage urlString: String?) -> UIImage? {
        let favicons = BrowserMobileFavicons.shared
        return traitCollection.userInterfaceStyle == .dark
            ? favicons.iconOnDark(forPage: urlString)
            : favicons.icon(forPage: urlString)
    }

    /// Shows icons that arrived, or that suit a new light or dark style, in the rows on screen.
    @objc private func refreshVisibleRows() {
        guard isViewLoaded, !isHoldingRows, !tableView.hasUncommittedUpdates else { return }
        for index in tableView.indexPathsForVisibleRows ?? [] {
            if let cell = tableView.cellForRow(at: index) {
                configure(cell, at: index)
            }
        }
    }

    /// Returns the folder whose swinging icon the row shows, if any.
    private func stylePhoneSheet(
        _ cell: UITableViewCell, content: inout UIListContentConfiguration, row: Row?, selectedTabID: String?,
    ) -> (id: String, isOpen: Bool)? {
        content.textProperties.font = .systemFont(ofSize: 17)
        content.textProperties.color = .white
        content.textProperties.numberOfLines = 1
        content.imageProperties.maximumSize = CGSize(width: 22, height: 22)
        content.imageProperties.reservedLayoutSize = CGSize(width: 24, height: 24)
        content.imageProperties.cornerRadius = 4
        content.imageProperties.tintColor = .white
        content.imageToTextPadding = 10
        // Rows in a folder step in under it.
        content.directionalLayoutMargins.leading = 28 + CGFloat(row?.depth ?? 0) * Self.phoneSheetIndent
        var background = UIBackgroundConfiguration.clear()
        var folderIcon: (id: String, isOpen: Bool)?
        switch row {
        case .tab(let id, _):
            if selectedTabID == id {
                background.backgroundColor = UIColor(white: 1, alpha: 0.08)
                background.cornerRadius = 12
                // Clear of a status column at the side (iPhone Duo), as the rows' text is.
                let safe = tableView.safeAreaInsets
                background.backgroundInsets = .init(
                    top: 2, leading: 12 + safe.left, bottom: 2, trailing: 12 + safe.right,
                )
            }
        case .folder(let id, _):
            let folder = renderedSnapshot?.pinnedTabFolders?.first { $0.id == id }
            let isExpanded = folder?.isExpanded == true || transientExpandedFolderIDs.contains(id)
            if folder?.systemImageName == nil {
                // The Mac sidebar's folder, which swings open, holds the
                // image's place.
                content.image = Self.folderIconRoom
                folderIcon = (id, isExpanded)
            }
        case nil: break
        }
        cell.backgroundConfiguration = background
        return folderIcon
    }

    private func placeFolderIcon(_ folder: (id: String, isOpen: Bool)?, in cell: UITableViewCell, leading: CGFloat) {
        // On the cell, which keeps it: the content view can be replaced as
        // its configuration is.
        let existing = cell.subviews.lazy.compactMap { $0 as? BrowserMobileFolderIconView }.first
        guard let folder else {
            existing?.isHidden = true
            return
        }
        let icon = existing ?? {
            let icon = BrowserMobileFolderIconView()
            icon.translatesAutoresizingMaskIntoConstraints = false
            cell.addSubview(icon)
            let leading = icon.leadingAnchor.constraint(equalTo: cell.leadingAnchor)
            NSLayoutConstraint.activate([
                leading,
                icon.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
                icon.widthAnchor.constraint(equalToConstant: BrowserMobileFolderIconView.side),
                icon.heightAnchor.constraint(equalToConstant: BrowserMobileFolderIconView.side),
            ])
            icon.leadingConstraint = leading
            return icon
        }()
        icon.isHidden = false
        // Centered in the 24-point box the row icons reserve.
        icon.leadingConstraint?.constant = leading + (24 - BrowserMobileFolderIconView.side) / 2
        icon.show(folderID: folder.id, open: folder.isOpen)
    }

    private func ownsSidebarDrag(_ payload: BrowserMobileSidebarDragSession) -> Bool {
        payload.owner === self && activeSource === payload && sourceSessionID == payload.sourceSessionID
            && payload.document === workspace.profileDocument && payload.spaceID == workspace.selectedSpaceID
            && viewIfLoaded?.window?.windowScene === dragScene
            && dragScene
            .map { $0.activationState == .foregroundActive || $0.activationState == .foregroundInactive } == true
    }

    private func payload(for session: any UIDropSession) -> BrowserMobileSidebarDragSession? {
        guard acceptsSidebarDrops, workspace.isReady, let document = workspace.profileDocument, document.canEdit,
              session.allowsMoveOperation, let local = session.localDragSession,
              let payload = local.localContext as? BrowserMobileSidebarDragSession,
              payload.document === document, !payload.isCancelled, !payload.isCommitted,
              activeSource == nil || activeSource === payload,
              payload.owner?.ownsSidebarDrag(payload) == true,
              ObjectIdentifier(local) == payload.sourceSessionID,
              renderedDocument === document, renderedSpaceID == workspace.selectedSpaceID,
              matches(session.items, payload: payload), matches(local.items, payload: payload)
        else { return nil }
        return payload
    }

    private func joinSidebarDrag(_ payload: BrowserMobileSidebarDragSession) -> Bool {
        guard activeSource == nil || activeSource === payload else { return false }
        if activeSource !== payload {
            cancelPendingFolderExpansion(clearSession: true)
            observedDragMembershipRevision = payload.membershipRevision
        }
        activeSource = payload
        dragScene = view.window?.windowScene
        payload.register(self)
        return true
    }

    private func matches(_ items: [UIDragItem], payload: BrowserMobileSidebarDragSession) -> Bool {
        payload.matches(items)
    }

    private func cancelPendingFolderExpansion(clearSession: Bool = false) {
        hoverScheduler.cancel()
        folderHoverCandidate = nil
        if clearSession {
            hoverDropSession = nil
        }
    }

    private func updateFolderExpansion(
        session: any UIDropSession, payload: BrowserMobileSidebarDragSession, target: DropHover,
    ) {
        guard let index = target.insideFolder, case .folder(let folderID, _) = row(at: index),
              !transientExpandedFolderIDs.contains(folderID),
              renderedSnapshot?.pinnedTabFolders?.first(where: { $0.id == folderID })?.isExpanded == false,
              let document = workspace.profileDocument,
              canExpandFolder(source: payload.source, target: target.target, snapshot: document.snapshot)
        else { cancelPendingFolderExpansion()
            return
        }
        if let candidate = folderHoverCandidate, candidate.tokenID == ObjectIdentifier(payload),
           candidate.sessionID == ObjectIdentifier(session), candidate.folderID == folderID,
           candidate.target == target.target
        {
            if candidate.isDue {
                expandHoveredFolder(generation: candidate.generation)
            }
            return
        }
        cancelPendingFolderExpansion()
        let generation = UUID()
        folderHoverCandidate = .init(
            tokenID: ObjectIdentifier(payload), sessionID: ObjectIdentifier(session), folderID: folderID,
            target: target.target, generation: generation,
        )
        hoverScheduler.schedule(after: .milliseconds(600)) { [weak self] in
            guard let self, folderHoverCandidate?.generation == generation else { return }
            folderHoverCandidate?.isDue = true
            expandHoveredFolder(generation: generation)
        }
    }

    private func canExpandFolder(
        source: BrowserMobileSidebarDrop.Source, target: BrowserMobileSidebarDrop.Target,
        snapshot: BrowserTabSessionSnapshot,
    ) -> Bool {
        if let cache = folderExpansionCache, cache.source == source, cache.target == target,
           cache.snapshot == snapshot
        {
            return cache.isEligible
        }
        let eligible = BrowserMobileSidebarDrop.canExpandFolder(source: source, target: target, in: snapshot)
        folderExpansionCache = .init(source: source, target: target, snapshot: snapshot, isEligible: eligible)
        return eligible
    }

    private func scheduleFolderExpansionRetry(generation: UUID) {
        guard var candidate = folderHoverCandidate, candidate.generation == generation,
              !candidate.retryScheduled, candidate.retryCount < 10 else { return }
        candidate.retryScheduled = true
        candidate.retryCount += 1
        folderHoverCandidate = candidate
        // One bounded retry chain lets stationary hover outlast UIKit's short
        // insertion/gap transaction. Later native events may retry a due folder.
        hoverScheduler.schedule(after: .milliseconds(50)) { [weak self] in
            guard let self, folderHoverCandidate?.generation == generation else { return }
            folderHoverCandidate?.retryScheduled = false
            expandHoveredFolder(generation: generation)
        }
    }

    private func expandHoveredFolder(generation: UUID) {
        guard let candidate = folderHoverCandidate, candidate.generation == generation, candidate.isDue,
              !isApplyingHoverProjection, let session = hoverDropSession,
              ObjectIdentifier(session) == candidate.sessionID,
              let payload = payload(for: session), ObjectIdentifier(payload) == candidate.tokenID,
              dropSessionID == candidate.sessionID,
              let target = dropTarget(at: session.location(in: tableView)), target.target == candidate.target,
              let index = target.insideFolder, row(at: index)?.reference.entityID == candidate.folderID,
              let snapshot = renderedSnapshot, let document = workspace.profileDocument,
              canExpandFolder(source: payload.source, target: target.target, snapshot: document.snapshot)
        else { cancelPendingFolderExpansion()
            return
        }
        guard !tableView.hasUncommittedUpdates else {
            scheduleFolderExpansionRetry(generation: generation)
            return
        }
        var expanded = transientExpandedFolderIDs
        expanded.insert(candidate.folderID)
        let nextRows = sharedRows(
            snapshot,
            spaceID: renderedSpaceID,
            available: renderedAvailableTabIDs,
            expanded: expanded,
        )
        let previousRows = rows
        let previousIDs = Set(previousRows.flatMap(\.self).map(\.reference))
        let insertions = nextRows.enumerated().flatMap { section, values in
            values.enumerated().compactMap { row, item in
                previousIDs.contains(item.reference) ? nil : IndexPath(row: row, section: section)
            }
        }
        // Expansion may only reveal descendants; no source or existing target
        // may move because a concurrent document update has been deferred.
        guard zip(previousRows, nextRows).allSatisfy({ old, new in
            new.filter { previousIDs.contains($0.reference) } == old
        }) else { cancelPendingFolderExpansion()
            return
        }
        cancelPendingFolderExpansion()
        isApplyingHoverProjection = true
        transientExpandedFolderIDs = expanded
        needsStructuralRefresh = true
        hover = nil
        clearDropFeedback()
        UIView.performWithoutAnimation {
            tableView.performBatchUpdates {
                self.rows = nextRows
                self.tableView.insertRows(at: insertions, with: .none)
            } completion: { [weak self, payload] _ in
                guard let self else { payload.notifyParticipants()
                    return
                }
                isApplyingHoverProjection = false
                if let folderIndex = indexPath(for: .init(entityType: .folder, entityID: candidate.folderID)),
                   let cell = tableView.cellForRow(at: folderIndex)
                {
                    configure(cell, at: folderIndex)
                }
                deselectRows()
                payload.notifyParticipants()
                if let session = hoverDropSession {
                    _ = tableView(tableView, dropSessionDidUpdate: session, withDestinationIndexPath: nil)
                }
                finishInteractionIfPossible()
            }
        }
    }

    private func dropTarget(at point: CGPoint) -> DropHover? {
        guard tableView.bounds.contains(point), let snapshot = renderedSnapshot else { return nil }
        if let index = tableView.indexPathForRow(at: point), let row = row(at: index) {
            let rect = tableView.rectForRow(at: index)
            let position: BrowserMobileSidebarDrop.Position
            let inside: Bool
            if case .folder = row, point.y >= rect.minY + rect.height * 0.25,
               point.y <= rect.maxY - rect.height * 0.25
            {
                position = .inside
                inside = true
            } else {
                position = point.y < rect.midY ? .before : .after
                inside = false
            }
            guard let target = capturedTarget(relativeTo: row.reference, position: position, snapshot: snapshot)
            else { return nil }
            var boundary = position == .before ? rect.minY : rect.maxY
            if case .folder = row, position == .after {
                var last = index.row
                while rows[index.section].indices.contains(last + 1),
                      rows[index.section][last + 1].depth > row.depth
                {
                    last += 1
                }
                boundary = tableView.rectForRow(at: .init(row: last, section: index.section)).maxY
            }
            return .init(
                target: target,
                point: CGPoint(x: rect.midX + CGFloat(row.depth) * 8, y: inside ? rect.midY : boundary),
                insideFolder: inside
                    ? index
                    : nil,
                indentation: CGFloat(row.depth) * 16,
            )
        }
        for section in rows.indices {
            let rect = tableView.rect(forSection: section)
            guard rect.contains(point) || (section == rows.count - 1 && point.y >= rect.maxY) else { continue }
            if let first = rows[section].first,
               point.y < tableView.rectForRow(at: .init(row: 0, section: section)).minY,
               let target = capturedTarget(relativeTo: first.reference, position: .before, snapshot: snapshot)
            {
                return .init(
                    target: target,
                    point: CGPoint(x: rect.midX, y: tableView.rectForRow(at: .init(row: 0, section: section)).minY),
                )
            }
            let placement: BrowserTabPlacement
            switch section {
            case 0: placement = .app
            case 1: placement = .spacePinned
            case 2: placement = .temporary
            default: return nil
            }
            let spaceID = renderedSpaceID ?? (placement == .app
                ? snapshot.tabs.first(where: { $0.placement == .app })?.spaceID
                : nil)
            guard let spaceID else { return nil }
            let boundaryY = rows[section].isEmpty
                ? tableView.rectForHeader(inSection: section).maxY
                : tableView.rectForRow(at: .init(row: rows[section].count - 1, section: section)).maxY
            return .init(
                target: BrowserMobileSidebarDrop.rootTarget(spaceID: spaceID, placement: placement),
                point: CGPoint(x: rect.midX, y: boundaryY),
            )
        }
        return nil
    }

    @objc private func sidebarDragSceneChanged(_ notification: Notification) {
        guard let scene = notification.object as? UIWindowScene,
              scene === (dragScene ?? viewIfLoaded?.window?.windowScene) else { return }
        switch notification.name {
        case UIScene.willDeactivateNotification: updateSidebarDragSceneState(.foregroundInactive)
        case UIScene.didActivateNotification: updateSidebarDragSceneState(.foregroundActive)
        case UIScene.didEnterBackgroundNotification: updateSidebarDragSceneState(.background)
        case UIScene.didDisconnectNotification: updateSidebarDragSceneState(.unattached)
        default: break
        }
    }

    private func endSidebarDragForSceneLoss() {
        cancelPendingFolderExpansion(clearSession: true)
        guard let token = activeSource else { return }
        // An already-exited destination must not cancel a drag elsewhere.
        if token.owner === self || sidebarDragHasNativeHold {
            token.invalidate()
        }
        sourceSessionID = nil
        dropSessionID = nil
        initialDragItems.removeAll(keepingCapacity: true)
        suppliedInitialItems.removeAll(keepingCapacity: true)
        token.notifyParticipants()
        finishInteractionIfPossible()
    }

    private func commit(
        _ plan: BrowserMobileSidebarDrop.Plan, document: BrowserMobileProfileDocument,
        payload: BrowserMobileSidebarDragSession,
    ) -> UUID? {
        cancelPendingFolderExpansion(clearSession: true)
        return payload.commit {
            document.move(items: plan.items, destination: plan.destination, before: plan.before, after: plan.after)
        }
    }

    @objc private func cancelSidebarDrag() {
        cancelPendingFolderExpansion(clearSession: true)
        guard isHoldingRows else { return }
        activeSource?.invalidate()
        hover = nil
        clearDropFeedback()
        needsStructuralRefresh = true
        finishInteractionIfPossible()
    }

    private func clearDropFeedback() {
        insertionLine.isHidden = true
        if let index = highlightedFolder, let cell = tableView.cellForRow(at: index) {
            cell.backgroundConfiguration = .listCell()
        }
        highlightedFolder = nil
    }

    private func capturedTarget(
        relativeTo item: BrowserSyncEntityReference,
        position: BrowserMobileSidebarDrop.Position,
        snapshot: BrowserTabSessionSnapshot,
    ) -> BrowserMobileSidebarDrop.Target? {
        let positionID =
            switch position { case .before: 0
            case .after: 1
            case .inside: 2 }
        let key = TargetKey(item: item, position: positionID)
        if let target = capturedTargets[key] {
            return target
        }
        guard let target = BrowserMobileSidebarDrop.target(relativeTo: item, position: position, in: snapshot)
        else { return nil }
        if capturedTargets.count >= 256 {
            capturedTargets.removeAll(keepingCapacity: true)
        }
        capturedTargets[key] = target
        return target
    }

    private func validatedPlan(
        source: BrowserMobileSidebarDrop.Source,
        target: BrowserMobileSidebarDrop.Target,
        snapshot: BrowserTabSessionSnapshot,
    ) -> BrowserMobileSidebarDrop.Plan? {
        if let cache = planCache, cache.source == source, cache.target == target,
           cache.snapshot == snapshot
        {
            return cache.plan
        }
        let plan = BrowserMobileSidebarDrop.plan(source: source, target: target, in: snapshot)
        planCache = .init(source: source, target: target, snapshot: snapshot, plan: plan)
        return plan
    }

    private func finishInteractionIfPossible() {
        guard !isHoldingRows else { return }
        activeSource = nil
        observedDragMembershipRevision = nil
        dragScene = nil
        guard !tableView.hasUncommittedUpdates else {
            needsStructuralRefresh = true
            scheduleTerminalRefresh()
            return
        }
        cancelPendingFolderExpansion(clearSession: true)
        if !transientExpandedFolderIDs.isEmpty {
            transientExpandedFolderIDs.removeAll()
            needsStructuralRefresh = true
        }
        planCache = nil
        folderExpansionCache = nil
        clearDropFeedback()
        if needsStructuralRefresh {
            needsStructuralRefresh = false
            render()
        }
    }

    private func scheduleTerminalRefresh() {
        guard terminalRefreshTask == nil, viewIfLoaded?.window != nil else { return }
        terminalRefreshTask = Task { @MainActor [weak self] in
            do {
                try await Task.sleep(for: .milliseconds(16))
            } catch {
                return
            }
            guard let self else { return }
            terminalRefreshTask = nil
            finishInteractionIfPossible()
        }
    }

    private func applyRows(_ newRows: [[Row]], snapshot: BrowserTabSessionSnapshot?) {
        let newItems = Set(newRows.flatMap(\.self).map(\.reference))
        let anchor = tableView.indexPathsForVisibleRows?
            .sorted()
            .compactMap { index -> (
                BrowserSyncEntityReference,
                CGFloat
            )? in
                guard let row = row(at: index), newItems.contains(row.reference) else { return nil }
                return (row.reference, tableView.rectForRow(at: index).minY - tableView.contentOffset.y)
            }
            .first
        let structuralChange = rows != newRows
        let oldRows = rows
        if renderedSnapshot != snapshot {
            capturedTargets.removeAll(keepingCapacity: true)
        }
        rows = newRows
        renderedSnapshot = snapshot
        renderedDocument = workspace.profileDocument
        renderedSpaceID = workspace.selectedSpaceID
        let listed = listedTabs
        renderedAvailableTabIDs = Set(spaceListedTabs.map(\.id))
        renderedTabs = Dictionary(listed.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        if structuralChange, let animation = rowChangeAnimation,
           let (deleted, inserted) = rowChanges(from: oldRows, to: newRows)
        {
            CATransaction.begin()
            CATransaction.setAnimationDuration(animation.duration)
            CATransaction.setAnimationTimingFunction(animation.timing)
            tableView.performBatchUpdates {
                tableView.deleteRows(at: deleted, with: .fade)
                tableView.insertRows(at: inserted, with: .fade)
            }
            CATransaction.commit()
            for index in tableView.indexPathsForVisibleRows ?? [] where !inserted.contains(index) {
                if let cell = tableView.cellForRow(at: index) {
                    configure(cell, at: index)
                }
            }
        } else if structuralChange {
            tableView.reloadData()
            tableView.layoutIfNeeded()
            if let anchor, let index = indexPath(for: anchor.0) {
                let y = tableView.rectForRow(at: index).minY - anchor.1
                let minY = -tableView.adjustedContentInset.top
                let maxY = max(
                    minY,
                    tableView.contentSize.height - tableView.bounds.height + tableView.adjustedContentInset.bottom,
                )
                tableView.setContentOffset(
                    CGPoint(x: tableView.contentOffset.x, y: min(maxY, max(minY, y))),
                    animated: false,
                )
            }
        } else {
            for index in tableView.indexPathsForVisibleRows ?? [] {
                if let cell = tableView.cellForRow(at: index) {
                    configure(cell, at: index)
                }
            }
        }
        deselectRows()
    }

    /// A tapped row stays unselected: the mark shows the open tab instead.
    private func deselectRows() {
        for index in tableView.indexPathsForSelectedRows ?? [] {
            tableView.deselectRow(at: index, animated: false)
        }
        for index in tableView.indexPathsForVisibleRows ?? [] {
            if let cell = tableView.cellForRow(at: index) {
                configure(cell, at: index)
            }
        }
    }

    /// The rows removed from `old` and added in `new`, when the rest keep
    /// their order and sections; nil when the change is more than that.
    private func rowChanges(from old: [[Row]], to new: [[Row]]) -> (deleted: [IndexPath], inserted: [IndexPath])? {
        guard old.count == new.count else { return nil }
        var deleted = [IndexPath]()
        var inserted = [IndexPath]()
        for section in old.indices {
            let oldIDs = old[section].map(\.reference)
            let newIDs = new[section].map(\.reference)
            let kept = Set(oldIDs).intersection(newIDs)
            guard oldIDs.filter(kept.contains) == newIDs.filter(kept.contains) else { return nil }
            for (row, id) in oldIDs.enumerated() where !kept.contains(id) {
                deleted.append(IndexPath(row: row, section: section))
            }
            for (row, id) in newIDs.enumerated() where !kept.contains(id) {
                inserted.append(IndexPath(row: row, section: section))
            }
        }
        return (deleted, inserted)
    }

    private func indexPath(for item: BrowserSyncEntityReference) -> IndexPath? {
        for section in rows.indices {
            if let row = rows[section].firstIndex(where: { $0.reference == item }) {
                return .init(
                    row: row,
                    section: section,
                )
            }
        }
        return nil
    }

    private func row(at indexPath: IndexPath) -> Row? {
        guard rows.indices.contains(indexPath.section),
              rows[indexPath.section].indices.contains(indexPath.row) else { return nil }
        return rows[indexPath.section][indexPath.row]
    }

    private func sharedRows(
        _ snapshot: BrowserTabSessionSnapshot, spaceID: String?, available: Set<String>, expanded: Set<String>,
    ) -> [[Row]] {
        // The Rust core (`mobile_workspace`) lays out the rows.
        coreIpadSidebarRows(
            snapshot: snapshot.core, defaultSpaceTitle: BrowserSyncOutboxProjection.defaultSpaceTitle,
            spaceId: spaceID, available: Array(available), expanded: Array(expanded),
        ).map { section in
            section.map { row in
                switch row {
                case .tab(let id, let depth): .tab(id, depth: Int(depth))
                case .folder(let id, let depth): .folder(id, depth: Int(depth))
                }
            }
        }
    }

    private func displayTitle(_ tab: BrowserMobileTab) -> String {
        if let title = tab.userTitleOverride, !title.isEmpty {
            return title
        }
        if !tab.title.isEmpty {
            return tab.title
        }
        return tab.urlString == "about:blank"
            ? String(mobile: "New Tab")
            : URL(string: tab.urlString)?.host ?? tab.urlString
    }

    /// Closes a Space tab in its Space, for every computer; a Today tab goes
    /// to this device's Archive.
    @discardableResult private func removeTab(id: String) -> Bool {
        guard listedTabs.contains(where: { $0.id == id }) else { return false }
        if let document = workspace.profileDocument {
            if document.snapshot.tabs.first(where: { $0.id == id })?.placement == .temporary,
               document.supportsArchive
            {
                let title = renderedTabs[id].map(displayTitle)
                return document.archiveTab(id: id, displayTitle: title)
            }
            return document.removeTab(id: id)
        }
        workspace.closeTab(id: id)
        return true
    }

    private func spaceMenu(_ document: BrowserMobileProfileDocument) -> UIMenu {
        var actions: [UIMenuElement] = BrowserMobileTabLayout.isDuo
            ? []
            : workspace.spaces.map { space in
                UIAction(
                    title: space.title,
                    image: UIImage(systemName: space.systemImageName),
                    state: workspace.selectedSpaceID == space.id ? .on : .off,
                ) { [weak self] _ in
                    self?.workspace.selectSpace(id: space.id)
                    self?.render()
                }
            }
        let disabled: UIMenuElement.Attributes = document.canEdit ? [] : .disabled
        var edits: [UIMenuElement] = [UIAction(
            title: String(mobile: "New Space"),
            image: UIImage(systemName: "plus"),
            attributes: disabled,
        ) { [weak self, weak document] _ in
            self?.prompt(title: String(mobile: "New Space"), value: "") { [
                weak self,
                weak document,
            ] name in
                guard let id = document?.createSpace(title: name) else { return }
                self?.workspace.selectSpace(id: id)
            }
        }]
        if let id = workspace.selectedSpaceID {
            edits.append(UIAction(
                title: String(mobile: "Rename Space"),
                image: UIImage(systemName: "pencil"),
                attributes: disabled,
            ) { [weak self, weak document] _ in
                guard let title = document?.snapshot.spaces?.first(where: { $0.id == id })?.title else { return }
                self?
                    .prompt(
                        title: String(mobile: "Rename Space"),
                        value: title,
                    ) { [weak document] in
                        document?.renameSpace(id: id, title: $0)
                    }
            })
            edits.append(UIAction(
                title: String(mobile: "New Folder"),
                image: UIImage(systemName: "folder.badge.plus"),
                attributes: disabled,
            ) { [weak self] _ in
                self?.createFolder(spaceID: id, parent: nil)
            })
        }
        if let id = workspace.selectedSpaceID {
            edits.append(deleteSpaceAction(spaceID: id, document: document))
        }
        actions.append(UIMenu(options: .displayInline, children: edits))
        return UIMenu(children: actions)
    }

    private func spaceItemMenu(spaceID: String, document: BrowserMobileProfileDocument) -> UIMenu {
        let disabled: UIMenuElement.Attributes = document.canEdit ? [] : .disabled
        let rename = UIAction(
            title: String(mobile: "Rename Space"),
            image: UIImage(systemName: "pencil"),
            attributes: disabled,
        ) { [weak self, weak document] _ in
            guard let title = document?.snapshot.spaces?.first(where: { $0.id == spaceID })?.title else { return }
            self?.prompt(title: String(mobile: "Rename Space"), value: title) { [weak document] in
                document?.renameSpace(id: spaceID, title: $0)
            }
        }
        return UIMenu(
            title: phoneSpaceTitle(spaceID),
            children: [rename, deleteSpaceAction(spaceID: spaceID, document: document)],
        )
    }

    /// Deletes a Space with its pinned tabs, folders and Today tabs, after
    /// asking; Favorites stay. The last Space stays too.
    private func deleteSpaceAction(spaceID: String, document: BrowserMobileProfileDocument) -> UIAction {
        let spaces = workspace.spaces
        var attributes = UIMenuElement.Attributes.destructive
        if !document.canEdit || spaces.count < 2 {
            attributes.insert(.disabled)
        }
        return UIAction(
            title: String(mobile: "Delete Space"),
            image: UIImage(systemName: "trash"),
            attributes: attributes,
        ) { [weak self, weak document] _ in
            guard let self, presentedViewController == nil else { return }
            workspace.dismissFindInPage()
            let alert = UIAlertController(
                title: String(mobile: "Delete Space"),
                message: String(
                    mobile: "Deleting \(phoneSpaceTitle(spaceID)) removes its pinned tabs, folders, and Today tabs. Favorites are kept.",
                ),
                preferredStyle: .alert,
            )
            alert.addAction(UIAlertAction(title: String(mobile: "Cancel"), style: .cancel))
            alert.addAction(UIAlertAction(
                title: String(mobile: "Delete"), style: .destructive,
            ) { [weak self, weak document] _ in
                guard let self, let document else { return }
                let spaces = workspace.spaces
                guard spaces.count > 1, let index = spaces.firstIndex(where: { $0.id == spaceID }) else { return }
                // The Space shown next is its neighbor, as when one closes.
                if workspace.selectedSpaceID == spaceID {
                    workspace.selectSpace(id: spaces[index > 0 ? index - 1 : index + 1].id)
                }
                document.delete(entity: .init(entityType: .space, entityID: spaceID))
                render()
            })
            present(alert, animated: true)
        }
    }

    private func menu(for row: Row) -> UIMenu? {
        switch row {
        case .tab(let id, _): tabMenu(id: id)
        case .folder(let id, _): folderMenu(id: id)
        }
    }

    private func moveMenu(item: BrowserSyncEntityReference, document: BrowserMobileProfileDocument) -> UIMenu {
        let disabled: UIMenuElement.Attributes = document.canEdit ? [] : .disabled
        let folders = document.snapshot.pinnedTabFolders ?? []
        func isDescendant(_ folder: BrowserPinnedTabFolderSessionSnapshot) -> Bool {
            guard item.entityType == .folder else { return false }
            var next: String? = folder.id
            var seen = Set<String>()
            while let id = next, seen.insert(id).inserted {
                if id == item.entityID {
                    return true
                }
                next = folders.first { $0.id == id }?.parentFolderID
            }
            return false
        }
        func moveAction(_ title: String, spaceID: String, placement: BrowserTabPlacement, parent: String?) -> UIAction {
            UIAction(title: title, attributes: disabled) { [weak document] _ in
                document?.move(
                    items: [item],
                    destination: .tabs(spaceID: spaceID, placement: placement, pinnedFolderID: parent),
                )
            }
        }
        let spaces = workspace.spaces.map { space -> UIMenu in
            var children: [UIMenuElement] = [moveAction(
                String(mobile: "Pinned"),
                spaceID: space.id,
                placement: .spacePinned,
                parent: nil,
            )]
            if item.entityType == .tab {
                children.append(moveAction(
                    String(mobile: "Today"),
                    spaceID: space.id,
                    placement: .temporary,
                    parent: nil,
                ))
            }
            for folder in folders where folder.spaceID == space.id && !isDescendant(folder) {
                var names = [folder.title]
                var parent = folder.parentFolderID
                var seen: Set<String> = [folder.id]
                while let id = parent, seen.insert(id).inserted, let ancestor = folders.first(where: { $0.id == id }) {
                    names.insert(ancestor.title, at: 0)
                    parent = ancestor.parentFolderID
                }
                children.append(moveAction(
                    names.joined(separator: " / "),
                    spaceID: space.id,
                    placement: .spacePinned,
                    parent: folder.id,
                ))
            }
            return UIMenu(title: space.title, image: UIImage(systemName: space.systemImageName), children: children)
        }
        return UIMenu(
            title: String(mobile: "Move To"),
            image: UIImage(systemName: "folder"),
            children: spaces,
        )
    }

    private func createFolder(spaceID: String, parent: String?) {
        prompt(title: String(mobile: "New Folder"), value: "") { [weak self] name in
            self?.workspace.profileDocument?.createFolder(spaceID: spaceID, parentFolderID: parent, title: name)
        }
    }

    private func prompt(title: String, value: String, allowsEmpty: Bool = false, apply: @escaping (String) -> Void) {
        guard presentedViewController == nil else { return }
        workspace.dismissFindInPage()
        let alert = UIAlertController(title: title, message: nil, preferredStyle: .alert)
        alert.addTextField { field in field.text = value
            field.autocapitalizationType = .sentences
        }
        alert.addAction(UIAlertAction(title: String(mobile: "Cancel"), style: .cancel))
        alert
            .addAction(UIAlertAction(
                title: String(mobile: "Save"),
                style: .default,
            ) { [weak alert] _ in
                let text = alert?.textFields?.first?.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                guard allowsEmpty || !text.isEmpty else { return }
                apply(text)
            })
        present(alert, animated: true)
    }

    private func confirmFolderRemoval(title: String, apply: @escaping () -> Void) {
        guard presentedViewController == nil else { return }
        workspace.dismissFindInPage()
        let alert = UIAlertController(
            title: String(mobile: "Delete Folder and Contents"),
            message: title,
            preferredStyle: .alert,
        )
        alert.addAction(UIAlertAction(title: String(mobile: "Cancel"), style: .cancel))
        alert
            .addAction(UIAlertAction(title: String(mobile: "Delete"), style: .destructive) { _ in
                apply()
            })
        present(alert, animated: true)
    }
}

// MARK: UIGestureRecognizerDelegate

extension BrowserMobileTabsViewController: UIGestureRecognizerDelegate {
    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        guard gesture === phoneSpacePan, let pan = gesture as? UIPanGestureRecognizer else { return true }
        let velocity = pan.velocity(in: tableView.superview)
        return abs(velocity.x) > abs(velocity.y) * 1.2 && workspace.spaces.count > 1 && workspace.isReady
            && !isHoldingRows
    }
}
