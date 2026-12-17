// BrowserNativeSidebarRowNSView.swift

import AppKit
import QuartzCore

// MARK: - BrowserSidebarCloseAction

/// Opening New Tab hides the selection highlight without changing the page the minus will unload.
enum BrowserSidebarCloseAction {
    case unloadPin, removeRow

    var symbol: String { self == .unloadPin ? "minus" : "xmark" }

    init(tab: BrowserChromeModel.Tab, current: Bool) {
        self = tab.placement == .spacePinned && current ? .unloadPin : .removeRow
    }

    @MainActor @discardableResult func perform(on model: BrowserChromeModel, id: String) -> Bool {
        switch self {
        case .unloadPin:
            return model.closePinnedTabProcessOrReset(id: id)
        case .removeRow:
            // A pin selected between drawing the cross and handling the press must not be removed.
            if model.selectedTabID == id, model.tabs.contains(where: { $0.id == id && $0.placement == .spacePinned }) {
                return false
            }
            return model.closeTab(id: id)
        }
    }
}

// MARK: - BrowserNativeSidebarRowNSView

/// One reusable native row for tabs, favorites, folders, space headers, Split
/// Views and New Tab.
final class BrowserNativeSidebarRowNSView: BrowserNativePressableView, NSTextFieldDelegate {
    enum Kind { case tab, appTab, folder, space, newTab, split }

    /// The next meeting of a pinned calendar: its title stands in for the tab's, with when it starts under it.
    struct CalendarMeeting: Equatable {
        let title: String
        let caption: String
        /// Its call can be joined now: Join stays in place while the pointer moves onto it.
        let joinable: Bool
    }

    /// From the icon's trailing edge: the slash's middle 5 pt after it, the
    /// title 11.5 pt after it.
    private static let pinnedSlashOffset: CGFloat = 6
    /// About three frames.
    private static let removalFadeDuration: CFTimeInterval = 0.06
    private static let pinnedSlashTitleOffset: CGFloat = 10

    // MARK: Internal

    override var tooltipTarget: BrowserTooltipCoordinator.Target { .row }

    override var dragContentBounds: CGRect { CGRect(
        x: indent,
        y: 0,
        width: max(bounds.width - indent, 1),
        height: bounds.height,
    ) }

    private(set) var kind = Kind.tab
    private(set) var isRenaming = false
    var onSelect: () -> Void = {}
    var onModifiedSelect: (NSEvent.ModifierFlags) -> Void = { _ in }
    var onBeginRename: () -> Void = {}
    var onCommitRename: (String) -> Void = { _ in }
    var onCancelRename: () -> Void = {}
    var onBackToPinnedURL: () -> Void = {}
    var onSeparateFromPinnedTab: () -> Void = {}
    var onToggle: () -> Void = {}
    var onClose: () -> Void = {}
    var onToggleMute: () -> Void = {}
    var onShareTabInstead: () -> Void = {}
    var onSelectSplitMember: (String) -> Void = { _ in }
    var onCloseSplitMember: (String) -> Void = { _ in }
    let titleLabel = BrowserNativeControls.label("", size: BrowserChromeLayout.sidebarRowFontSize, weight: .regular)
    let captionLabel = BrowserNativeControls.label(
        "",
        size: 10.5,
        weight: .medium,
        color: BrowserChromeColors.secondaryText,
    )
    let renameField = BrowserSidebarRenameNSTextField()
    let closeButton = BrowserNativeChromeButton(symbol: "xmark", title: "", style: .sidebarClose, action: {})
    /// A tab with sound shows a speaker after its icon that mutes
    /// it, and a muted tab a crossed-out one that unmutes it.
    let muteButton = BrowserNativeChromeButton(
        symbol: "speaker.slash.fill",
        title: BrowserStrings.tabUnmuteAction,
        style: .sidebarClose,
        action: {},
    )
    /// While another tab is shared in a call, a tab offers to be shared in its place.
    let shareTabButton = BrowserNativeChromeButton(
        symbol: "rectangle.on.rectangle",
        title: BrowserStrings.shareThisTabInstead,
        style: .sidebarClose,
        action: {},
    )
    /// Unread mail on a Gmail tab or Favorite.
    var showsUnreadDot = false {
        didSet {
            guard showsUnreadDot != oldValue else { return }
            if showsUnreadDot, unreadDot.superview == nil {
                unreadDot.wantsLayer = true
                unreadDot.layer?.backgroundColor = NSColor.systemRed.cgColor
                unreadDot.layer?.cornerRadius = 4
                addSubview(unreadDot)
            }
            unreadDot.isHidden = !showsUnreadDot
            needsLayout = true
        }
    }

    var calendarMeeting: CalendarMeeting? {
        didSet {
            guard calendarMeeting != oldValue else { return }
            titleLabel.stringValue = displayedTitle
            refreshAppearance()
        }
    }

    var onJoinMeeting: () -> Void = {}

    private(set) var isMuted = false
    private(set) var isAudible = false
    private(set) var isRecording = false
    private(set) var offersShareTabInstead = false
    /// Tab IDs of the split shown by this row, in pane order.
    private(set) var splitMemberIDs = [String]()

    /// A renamed split shows its icon and name, and each pane as a favicon.
    private(set) var splitName: BrowserSidebarSplitName?

    var dragOpacity: CGFloat = 1 { didSet { alphaValue = dragOpacity * appearanceProgress } }

    /// A pinned tab away from its pinned page shows a slash
    /// between its icon, which goes back, and its title.
    let pinnedSlash = BrowserNativeSidebarPinnedSlashView()
    let folderIcon = BrowserFolderIconView()
    let recordingDot = BrowserRecordingDotView()
    /// A tab with a Peek card shows the card's page icon where the close button goes.
    let peekBadge = BrowserNativeSurface()
    private(set) var peekPageURLString: String?

    /// Moves the selection look to this row before the model catches up, so a
    /// press shows at once even while the page switch is still working.
    var onShowSelectionAtOnce: ((BrowserNativeSidebarRowNSView) -> Void)?

    /// While Command is held, a Favorite shows the number Command takes to it.
    var shortcutNumber: Int? {
        didSet {
            guard shortcutNumber != oldValue else { return }
            if let shortcutNumber {
                if shortcutBadge.superview == nil {
                    shortcutBadge.wantsLayer = true
                    shortcutBadge.layer?.cornerRadius = 4
                    shortcutBadge.layer?.cornerCurve = .continuous
                    shortcutBadgeLabel.alignment = .center
                    shortcutBadgeLabel.font = .systemFont(ofSize: 10, weight: .semibold)
                    shortcutBadge.addSubview(shortcutBadgeLabel)
                    shortcutBadge.setAccessibilityElement(false)
                }
                shortcutBadge.layer?.backgroundColor = NSColor.labelColor.withAlphaComponent(0.75).cgColor
                shortcutBadgeLabel.textColor = .windowBackgroundColor
                shortcutBadgeLabel.stringValue = "\(shortcutNumber)"
                addSubview(shortcutBadge, positioned: .above, relativeTo: nil)
            } else {
                shortcutBadge.removeFromSuperview()
            }
            needsLayout = true
        }
    }

    private let peekBadgeIcon = BrowserFaviconNSView()

    private let unreadDot = NSView()
    private let joinButton = BrowserSidebarJoinButton()

    private let shortcutBadge = NSView()
    private let shortcutBadgeLabel = NSTextField(labelWithString: "")

    // MARK: Private

    private let selectionSurface = BrowserNativeSidebarSelectionSurface()
    private var folderIconSymbol: String?
    private var folderIconID: String?
    private let favicon: BrowserFaviconNSView = {
        let view = BrowserFaviconNSView()
        view.fallback = .square
        return view
    }()

    private var splitChips = [BrowserNativeSidebarSplitChipView]()
    private let symbol = BrowserSidebarSymbolView()
    private var selected = false
    private var multiSelected = false
    private var dropTargeted = false
    /// A folder's own state; its icon also opens while something is held over it.
    private var isFolderExpanded = false
    private var splitDropSide: BrowserSidebarDragState.SplitDropTarget.Side?
    private var indent: CGFloat = 0
    private var pinnedURLRow = false
    private var splitPinnedControls = false
    private var pinnedIconHovered = false { didSet { if pinnedIconHovered != oldValue { watchSeparateKey() } } }
    /// Command held over the icon: a click then separates the page instead.
    private var separateKeyHeld = false
    private var separateKeyMonitor: Any?
    /// Change Icon: a symbol in place of the favicon.
    private var tabIcon: String?
    private var accessoryHovered = false
    private var hasPinnedTabs = false
    private var appearanceProgress: CGFloat = 1
    private let captionAnimation = BrowserNativeAnimation()
    private let disclosureAnimation = BrowserNativeAnimation()
    private var captionProgress = 0.0
    private var captionTarget = false
    private var developerHost: String?
    /// Tidy Tab Titles just renamed the tab: the caption says how to rename it.
    private var showsRenameHint = false
    private let developerBorder = BrowserDeveloperRowBorder()
    private var disclosureProgress = 1.0

    private var baseSymbol = ""
    private lazy var spaceHoverAnimation = BrowserNativeAnimation()
    private var revealingSpaceChevron = false
    private var spaceChevronProgress = 0.0
    private var title = ""
    private var initialRenameTitle = ""
    private var suppressNextBlur = false
    private var resetID = 0
    private var isResizing = false

    private var collapsed = false {
        didSet {
            guard oldValue != collapsed else { return }
            let from = disclosureProgress
            let to = collapsed ? 0.0 : 1.0
            disclosureAnimation.start(.disclosure) { [weak self] progress in
                self?.disclosureProgress = from + (to - from) * progress
                self?.updateDisclosureTransform()
            }
        }
    }

    var contentIndent: CGFloat { indent }

    var showsSelected: Bool { selected }

    private var iconlessSpace: Bool { kind == .space && baseSymbol == BrowserChromeModel.defaultSpaceIconName }
    private var spaceChevronOpacity: CGFloat {
        max(0, (spaceChevronProgress - 0.35) / 0.65)
    }

    private var showsSpaceChevron: Bool {
        iconlessSpace ? spaceChevronProgress > 0 : hasPinnedTabs && isHovered && !isRenaming
    }

    private var hasRenameChanged: Bool {
        renameField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            != initialRenameTitle.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var showsPinnedSlash: Bool { kind == .tab && splitPinnedControls && !isRenaming }

    /// The title's line: 17 pt, or the font's own line where a theme's type makes it taller, so no descender is cut.
    private var titleLineHeight: CGFloat {
        guard let font = titleLabel.font else { return 17 }
        return max(17, ceil(NSLayoutManager().defaultLineHeight(for: font)))
    }

    /// The meeting's title on a calendar's row, else the row's own.
    private var displayedTitle: String {
        kind == .tab ? calendarMeeting?.title ?? title : title
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        pressCurve = .rowPress
        for view in [
            selectionSurface,
            pinnedSlash,
            folderIcon,
            favicon,
            symbol,
            titleLabel,
            captionLabel,
            developerBorder,
            renameField,
            muteButton,
            recordingDot,
            peekBadge,
            shareTabButton,
            joinButton,
            closeButton,
        ] {
            addSubview(view)
        }
        muteButton.onAction = { [weak self] in self?.onToggleMute() }
        shareTabButton.onAction = { [weak self] in self?.onShareTabInstead() }
        shareTabButton.isHidden = true
        joinButton.isHidden = true
        joinButton.onClick = { [weak self] _ in self?.onJoinMeeting() }
        peekBadge.cornerRadius = 10
        peekBadge.fillColor = BrowserChromeColors.rowHover
        peekBadge.isHidden = true
        peekBadge.setAccessibilityElement(false)
        peekBadge.addSubview(peekBadgeIcon)
        peekBadgeIcon.frame = NSRect(x: 3, y: 3, width: 14, height: 14)
        symbol.imageScaling = .scaleProportionallyUpOrDown
        symbol.setAccessibilityElement(false)
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.maximumNumberOfLines = 1
        titleLabel.cell?.wraps = false
        titleLabel.cell?.isScrollable = false
        renameField.delegate = self
        renameField.isHidden = true
        renameField.focusPermission = { [weak self] in self?.isRenaming == true }
        captionLabel.isHidden = true
        closeButton.onAction = { [weak self] in
            guard let self else { return }
            if kind == .space, let menu = menuProvider?() {
                menu.popUp(
                    positioning: nil,
                    at: NSPoint(x: closeButton.frame.minX, y: closeButton.frame.maxY),
                    in: self,
                )
            } else {
                onClose()
            }
        }
        onClick = { [weak self] event in self?.primaryClick(event) }
        onPress = { [weak self] event in self?.selectOnPress(event) ?? false }
        onDoubleClick = { [weak self] event in
            guard let self else { return }
            if kind == .tab, let event, !event.modifierFlags.intersection([.command, .shift]).isEmpty {
                primaryClick(event)
                return
            }
            if kind == .tab {
                if !selected {
                    onSelect()
                }
                onBeginRename()
            } else if kind == .split {
                selectSplitMember(at: event)
            } else {
                primaryClick(event)
            }
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    isolated deinit {
        if let separateKeyMonitor {
            NSEvent.removeMonitor(separateKeyMonitor)
        }
    }

    override func accessibilityPerformShowAlternateUI() -> Bool {
        guard kind == .tab, isInteractionEnabled, !isRenaming, !isResizing else { return false }
        setHovered(true)
        return true
    }

    override func accessibilityPerformShowDefaultUI() -> Bool {
        guard kind == .tab else { return false }
        setHovered(false)
        return true
    }

    override func pointerMoved(_ event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        for chip in splitChips {
            chip.isHovered = isHovered && !isResizing && chip.frame.contains(point)
        }
        pinnedIconHovered = isHovered && !isRenaming && splitPinnedControls
            && point.x >= indent && point.x < indent + BrowserChromeLayout.sidebarPinnedURLIconButtonSize
        accessoryHovered = isHovered
            && (!closeButton.isHidden && closeButton.frame.contains(point)
                || !shareTabButton.isHidden && shareTabButton.frame.contains(point))
        refreshAppearance()
    }

    override func interactionChanged() {
        super.interactionChanged()
        if !isHovered {
            pinnedIconHovered = false
            accessoryHovered = false
            for chip in splitChips {
                chip.isHovered = false
            }
        }
        refreshAppearance()
    }

    override func layout() {
        super.layout()
        unreadDot.frame = NSRect(x: max(bounds.width - 12, 0), y: 4, width: 8, height: 8)
        developerBorder.frame = NSRect(x: indent, y: 0, width: max(bounds.width - indent, 0), height: bounds.height)
        selectionSurface.frame = NSRect(x: indent, y: 0, width: max(bounds.width - indent, 0), height: bounds.height)
        let height = bounds.height
        let closeSize = BrowserChromeLayout.sidebarCloseButtonSize
        closeButton.frame = NSRect(
            x: max(bounds.width - BrowserChromeLayout.sidebarCloseButtonTrailingPadding - closeSize, 0),
            y: (height - closeSize) / 2,
            width: closeSize,
            height: closeSize,
        )
        peekBadge.frame = NSRect(x: closeButton.frame.midX - 10, y: (height - 20) / 2, width: 20, height: 20)
        let joinSize = joinButton.fittingSize
        // Keep the call target still. Close appears on its leading side on hover.
        if !joinButton.isHidden {
            closeButton.frame.origin.x = max(
                bounds.width - BrowserChromeLayout.sidebarTabTrailingPadding - joinSize.width - 4 - closeSize,
                0,
            )
        }
        joinButton.frame = NSRect(
            x: max(bounds.width - BrowserChromeLayout.sidebarTabTrailingPadding - joinSize.width, 0),
            y: ((height - joinSize.height) / 2).rounded(),
            width: joinSize.width,
            height: joinSize.height,
        )
        // Share This Tab Instead sits where the close button goes, and before it while the row is hovered.
        shareTabButton.frame = closeButton.isHidden
            ? closeButton.frame
            : closeButton.frame.offsetBy(dx: -(closeSize + 2), dy: 0)
        if kind == .appTab {
            let size = BrowserChromeLayout.appTabIconSize
            // The caption sits above Join, or above the icon before the call can be joined.
            let captionSize: CGFloat = bounds.width < 56 && joinButton.isHidden ? 9 : 10.5
            if captionLabel.font?.pointSize != captionSize {
                captionLabel.font = .systemFont(ofSize: captionSize, weight: .medium)
            }
            let itemHeight = joinButton.isHidden ? size : joinSize.height
            let captionHeight = captionLabel.isHidden ? 0 : ceil(captionLabel.intrinsicContentSize.height) + 2
            let y = (height - itemHeight + captionHeight) / 2
            favicon.frame = NSRect(x: (bounds.width - size) / 2, y: y, width: size, height: size)
            // The number sits on the icon's trailing bottom corner.
            shortcutBadge.frame = NSRect(x: favicon.frame.maxX - 8, y: favicon.frame.maxY - 8, width: 14, height: 14)
            shortcutBadgeLabel.frame = NSRect(x: 0, y: 0.5, width: 14, height: 13)
            symbol.frame = favicon.frame
            joinButton.frame.origin = NSPoint(x: (bounds.width - joinSize.width) / 2, y: y)
            captionLabel.frame = NSRect(
                x: 0,
                y: y - captionHeight,
                width: bounds.width,
                height: max(0, captionHeight - 2),
            )
            // Favorites lead with the dot.
            let dot = BrowserRecordingDotView.diameter
            let inset: CGFloat = captionLabel.isHidden ? 7 : 0
            recordingDot.frame = NSRect(x: inset, y: inset, width: dot, height: dot)
            return
        }
        if kind == .split {
            layoutSplitChips()
            return
        }
        let iconWidth: CGFloat = kind == .folder
            ? BrowserChromeLayout.sidebarPinnedFolderIconSize
            : kind == .space
                ? BrowserChromeLayout.sidebarSpaceSymbolSize + 4
                : kind == .newTab
                    ? (symbol.image?.size.width ?? BrowserChromeLayout.sidebarNewTabSymbolSize)
                    : BrowserChromeLayout.sidebarFaviconSize
        var titleX = indent + BrowserChromeLayout.sidebarRowTitleX
        if iconlessSpace {
            let start = BrowserChromeLayout.sidebarSpaceTitleXWithoutIcon
            titleX = start + (titleX - start) * spaceChevronProgress
        }
        let centeredX = indent + (BrowserChromeLayout.sidebarRowLeadingColumnWidth - iconWidth) / 2
        // The chevron follows the moving label without crossing its first letter.
        let iconX = iconlessSpace ? min(centeredX, titleX - iconWidth - 1) : centeredX
        let iconHeight = kind == .newTab
            ? (symbol.image?.size.height ?? BrowserChromeLayout.sidebarNewTabSymbolSize)
            : iconWidth
        let iconFrame = NSRect(x: iconX, y: (height - iconHeight) / 2, width: iconWidth, height: iconHeight)
        favicon.frame = iconFrame
        symbol.frame = iconFrame
        folderIcon.frame = iconFrame
        let slashSize = BrowserNativeSidebarPinnedSlashView.size
        pinnedSlash.frame = NSRect(
            x: iconFrame.maxX + Self.pinnedSlashOffset - slashSize.width / 2,
            y: (height - slashSize.height) / 2,
            width: slashSize.width,
            height: slashSize.height,
        )
        if showsPinnedSlash {
            titleX = iconFrame.maxX + Self.pinnedSlashTitleOffset
        }
        if !recordingDot.isHidden {
            // The recording dot leads the title, before the speaker.
            let dot = BrowserRecordingDotView.diameter
            recordingDot.frame = NSRect(x: titleX + 1, y: (height - dot) / 2, width: dot, height: dot)
            titleX = recordingDot.frame.maxX + 7
        }
        if !muteButton.isHidden {
            // The speaker sits between the icon and the title.
            let muteSize: CGFloat = 26
            muteButton.frame = NSRect(x: titleX - 1, y: (height - muteSize) / 2, width: muteSize, height: muteSize)
            titleX = muteButton.frame.maxX
        }
        let trailing = !shareTabButton.isHidden
            ? shareTabButton.frame.minX
            : !closeButton.isHidden
                ? closeButton.frame.minX
                : !peekBadge.isHidden
                    ? peekBadge.frame.minX - 4
                    : !joinButton.isHidden
                        ? joinButton.frame.minX - 6
                        : bounds.width - BrowserChromeLayout.sidebarTabTrailingPadding
        let titleWidth = max(trailing - titleX, 0)
        // Share the rename field's frame so the title glyphs stay centered and do not jump on rename.
        // The pinned URL caption lifts the title to keep the two-line stack centered.
        let titleHeight = titleLineHeight
        let titleY = backingPixelY((height - titleHeight) / 2 - 7.5 * captionProgress)
        titleLabel.frame = NSRect(
            x: titleX,
            y: titleY,
            width: titleWidth,
            height: titleHeight,
        )
        captionLabel.frame = NSRect(
            x: titleX,
            y: titleLabel.frame.maxY + 13 * (1 - captionProgress),
            width: titleWidth,
            height: 13,
        )
        updateDisclosureTransform()
        renameField.frame = NSRect(
            x: titleX,
            y: backingPixelY((height - 17) / 2) + BrowserSidebarRenameNSTextField.editorLineLift,
            width: titleWidth,
            height: 17,
        )
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        needsLayout = true
    }

    override func draw(_: NSRect) {
        if let side = splitDropSide {
            let gap: CGFloat = 4
            let surface = NSRect(x: indent, y: 0, width: max(bounds.width - indent, 0), height: bounds.height)
            let half = (surface.width - gap) / 2
            let leading = NSRect(x: surface.minX, y: 0, width: half, height: surface.height)
            let trailing = NSRect(x: leading.maxX + gap, y: 0, width: half, height: surface.height)
            for (rect, active) in [(leading, side == .leading), (trailing, side == .trailing)] {
                (active ? BrowserChromeColors.rowSelected : BrowserChromeColors.rowHover).setFill()
                NSBezierPath(
                    roundedRect: rect,
                    xRadius: BrowserChromeLayout.sidebarRowCornerRadius,
                    yRadius: BrowserChromeLayout.sidebarRowCornerRadius,
                ).fill()
            }
            return
        }
        if kind == .appTab {
            (isHovered ? BrowserChromeColors.currentURLRowHover : BrowserChromeColors.currentURLRow).setFill()
            NSBezierPath(
                roundedRect: bounds,
                xRadius: BrowserChromeLayout.sidebarRowCornerRadius,
                yRadius: BrowserChromeLayout.sidebarRowCornerRadius,
            ).fill()
            return
        }
        if kind == .tab, splitPinnedControls, isHovered, !pinnedIconHovered, !selected, !multiSelected {
            let leading = indent + BrowserChromeLayout.sidebarPinnedURLIconButtonSize
                - BrowserChromeLayout.sidebarPinnedURLTextHoverOverlap
            BrowserChromeColors.rowHover.setFill()
            NSBezierPath(
                roundedRect: NSRect(x: leading, y: 0, width: max(bounds.width - leading, 0), height: bounds.height),
                xRadius: BrowserChromeLayout.sidebarRowCornerRadius,
                yRadius: BrowserChromeLayout.sidebarRowCornerRadius,
            ).fill()
        }
        if pinnedIconHovered, splitPinnedControls {
            BrowserChromeColors.rowHover.setFill()
            let rect = NSRect(
                x: indent,
                y: 0,
                width: BrowserChromeLayout.sidebarPinnedURLIconButtonSize,
                height: bounds.height,
            )
            let path = NSBezierPath(
                roundedRect: rect,
                xRadius: BrowserChromeLayout.sidebarRowCornerRadius,
                yRadius: BrowserChromeLayout.sidebarRowCornerRadius,
            )
            if selected {
                path.appendRect(NSRect(x: rect.midX, y: rect.minY, width: rect.width / 2, height: rect.height))
            }
            path.fill()
        }
    }

    private static func symbol(_ name: String, size: CGFloat, weight: NSFont.Weight = .semibold) -> NSImage? {
        BrowserIconImage.image(named: BrowserChromeTheme.symbol(name), pointSize: size, weight: weight)
    }

    /// Split drop preview: the row splits into two halves and the half
    /// the dragged tab will take is filled.
    func setSplitDropSide(_ side: BrowserSidebarDragState.SplitDropTarget.Side?) {
        guard splitDropSide != side else { return }
        splitDropSide = side
        needsDisplay = true
    }

    func setDropHighlighted(_ value: Bool) {
        guard dropTargeted != value else { return }
        dropTargeted = value
        if kind == .folder {
            folderIcon.setTilted(isFolderExpanded || value, animated: window != nil)
        }
        updateSurface()
        needsDisplay = true
    }

    /// Fades the row in on the render server, so a busy main thread, as when a
    /// folder opens, cannot hold its frames.
    func animateInsertion() {
        guard window != nil else { return }
        appearanceProgress = 1
        wantsLayer = true
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        alphaValue = dragOpacity
        if let layer, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            let fade = BrowserNativeAnimation.Curve.rowFade.layerAnimation(keyPath: "opacity")
            fade.fromValue = 0
            fade.toValue = Float(dragOpacity)
            layer.add(fade, forKey: "insertion")
        }
        CATransaction.commit()
    }

    /// Fades the row out. With `rising`, it also moves up that far, its title gone at
    /// once, as a collapsing Space folds its pinned rows under the header.
    func removeAnimated(rising: CGFloat = 0) {
        guard window != nil else { removeFromSuperview()
            return
        }
        isInteractionEnabled = false
        closeButton.isEnabled = false
        if rising > 0, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            titleLabel.isHidden = true
            captionLabel.isHidden = true
            wantsLayer = true
            let animation = BrowserNativeAnimation.Curve.rowFade.layerAnimation(keyPath: "position")
            animation.isAdditive = true
            animation.fromValue = NSValue(point: .zero)
            animation.toValue = NSValue(point: CGPoint(x: 0, y: -rising))
            animation.fillMode = .forwards
            animation.isRemovedOnCompletion = false
            layer?.add(animation, forKey: "fold")
        }
        if rising > 0 {
            fadeOutAndRemove(curve: .rowFade)
            return
        }
        fadeOutAndRemove()
    }

    func update(
        tab: BrowserChromeModel.Tab,
        appTile: Bool = false,
        selected: Bool,
        multiSelected: Bool = false,
        renaming: Bool = false,
        indentLevel: Int = 0,
        isResizing: Bool,
        resetID: Int = 0,
        closeDescriptor: BrowserCommandDescriptor,
        closeAction: BrowserSidebarCloseAction? = nil,
        muted: Bool = false,
        audible: Bool = false,
        recording: Bool = false,
        shareTabInstead: Bool = false,
        peekPage: String? = nil,
        icon: String? = nil,
        developerHost: String? = nil,
        renameHint: Bool = false,
    ) {
        kind = appTile ? .appTab : .tab
        offersShareTabInstead = shareTabInstead && !appTile
        shareTabButton.setAccessibilityIdentifier("browser.sidebar.share-tab-instead.\(tab.id)")
        self.developerHost = appTile ? nil : developerHost
        if renameHint, !showsRenameHint, window != nil {
            sweepTitle()
        }
        showsRenameHint = renameHint && !appTile
        tabIcon = icon
        if let icon {
            symbol.image = Self.symbol(
                icon,
                size: appTile ? BrowserChromeLayout.appTabIconSize * 0.8 : BrowserChromeLayout.sidebarFaviconSize,
            )
            symbol.contentTintColor = BrowserChromeColors.primaryText
        }
        isMuted = muted && !appTile
        isAudible = audible && !appTile
        isRecording = recording
        if peekPageURLString != peekPage {
            peekPageURLString = peekPage
            let origin = peekPage.flatMap { URLComponents(string: $0) }.flatMap { components -> URL? in
                guard let scheme = components.scheme, let host = components.host else { return nil }
                return URL(string: "\(scheme)://\(host)/favicon.ico")
            }
            peekBadgeIcon.update(url: origin, pageURLString: peekPage)
        }
        muteButton.configureSymbol(
            isMuted ? "speaker.slash.fill" : "speaker.wave.2.fill",
            title: isMuted ? BrowserStrings.tabUnmuteAction : BrowserStrings.tabMuteAction,
        )
        muteButton.setAccessibilityIdentifier(
            isMuted ? "browser.sidebar.unmute-tab.\(tab.id)" : "browser.sidebar.mute-tab.\(tab.id)",
        )
        self.selected = selected
        self.multiSelected = multiSelected
        pinnedURLRow = !appTile && tab.placement == .spacePinned && tab.pinnedURLString != nil
        splitPinnedControls = pinnedURLRow && tab.canResetToPinnedURL
        indent = CGFloat(max(indentLevel, 0)) * BrowserChromeLayout.sidebarPinnedFolderTabIndent
        title = tab.displayTitle
        favicon.update(url: tab.faviconURL, pageURLString: tab.urlString)
        tooltipTitle = tab.displayTitle
        tooltipCaption = !appTile && selected ? BrowserStrings.tabRenameTooltipCaption : nil
        tooltipAnchorXFraction = BrowserChromeLayout.sidebarRowTooltipAnchorXFraction
        tooltipShortcut = nil
        let action = closeAction ?? BrowserSidebarCloseAction(tab: tab, current: selected)
        let closeTitle = tab.placement == .spacePinned ? BrowserStrings.tabCloseAction : closeDescriptor.helpTitle
        closeButton.configureSymbol(action.symbol, title: closeTitle)
        closeButton.tooltipShortcut = selected ? closeDescriptor.shortcut : nil
        setAccessibilityIdentifier("browser.sidebar.tab.\(tab.id)")
        joinButton.setAccessibilityIdentifier("browser.sidebar.calendar-join.\(tab.id)")
        closeButton.setAccessibilityIdentifier("browser.sidebar.close-tab.\(tab.id)")
        renameField.setAccessibilityIdentifier("browser.sidebar.rename-tab.\(tab.id)")
        updateCommon(
            renaming: renaming,
            renameTitle: tab.userTitleOverride ?? tab.displayTitle,
            isResizing: isResizing,
            resetID: resetID,
        )
    }

    func update(
        folder: BrowserChromeModel.PinnedTabFolder,
        showsOpenTabs: Bool = false,
        renaming: Bool,
        indentLevel: Int,
        dropTargeted: Bool,
        isResizing: Bool,
        resetID: Int,
    ) {
        kind = .folder
        title = folder.title
        indent = CGFloat(max(indentLevel, 0)) * BrowserChromeLayout.sidebarPinnedFolderTabIndent
        self.dropTargeted = dropTargeted
        baseSymbol = "folder"
        folderIcon.setColors(
            stroke: BrowserChromeColors.sidebarFolderStroke,
            backFill: BrowserChromeColors.sidebarFolderBack,
            frontFill: BrowserChromeColors.sidebarFolderFill,
        )
        isFolderExpanded = folder.isExpanded
        folderIcon.setTilted(
            folder.isExpanded || dropTargeted,
            animated: window != nil && folderIconID == folder.id,
        )
        if folderIconSymbol != folder.systemImageName {
            folderIconSymbol = folder.systemImageName
            // Drawn large and scaled into the front panel, so it stays sharp.
            folderIcon.setIcon(
                folder.systemImageName.flatMap { Self.symbol($0, size: 24, weight: .bold) },
                color: BrowserChromeColors.sidebarFolderStroke,
            )
        }
        folderIcon.setShowsDots(showsOpenTabs && !folder.isExpanded)
        folderIconID = folder.id
        tooltipTitle = nil
        setAccessibilityIdentifier("browser.sidebar.folder.\(folder.id)")
        renameField.setAccessibilityIdentifier("browser.sidebar.rename-folder.\(folder.id)")
        updateCommon(renaming: renaming, renameTitle: title, isResizing: isResizing, resetID: resetID)
    }

    func update(
        space: BrowserChromeModel.Space,
        renaming: Bool,
        collapsed: Bool,
        hasPinnedTabs: Bool,
        dropTargeted: Bool,
        isResizing: Bool,
        resetID: Int,
    ) {
        kind = .space
        title = space.title
        indent = 0
        self.dropTargeted = dropTargeted
        self.collapsed = collapsed
        self.hasPinnedTabs = hasPinnedTabs
        baseSymbol = space.systemImageName
        tooltipTitle = nil
        closeButton.configureSymbol("ellipsis", title: BrowserStrings.spaceChangeIconAction)
        closeButton.tooltipTitle = nil
        setAccessibilityIdentifier("browser.sidebar.space-header.\(space.id)")
        renameField.setAccessibilityIdentifier("browser.sidebar.rename-space.\(space.id)")
        updateCommon(renaming: renaming, renameTitle: title, isResizing: isResizing, resetID: resetID)
    }

    /// A Split View shows as one row with a chip per pane, in pane order,
    /// at the position of its first member.
    func update(
        split members: [BrowserChromeModel.Tab],
        focusedTabID: String?,
        selected: Bool,
        multiSelected: Bool = false,
        indentLevel: Int = 0,
        name: BrowserSidebarSplitName? = nil,
        icons: [String: String] = [:],
        recordingTabIDs: Set<String> = [],
        isResizing: Bool,
        resetID: Int = 0,
    ) {
        kind = .split
        self.selected = selected
        self.multiSelected = multiSelected
        pinnedURLRow = false
        splitPinnedControls = false
        indent = CGFloat(max(indentLevel, 0)) * BrowserChromeLayout.sidebarPinnedFolderTabIndent
        splitMemberIDs = members.map(\.id)
        splitName = name
        title = name?.title ?? members.map(\.displayTitle).joined(separator: ", ")
        baseSymbol = name?.systemImageName ?? "rectangle.split.2x1"
        symbol.image = Self.symbol(baseSymbol, size: BrowserChromeLayout.sidebarFaviconSize)
        symbol.contentTintColor = BrowserChromeColors.secondaryText
        tooltipTitle = nil
        tooltipCaption = nil
        tooltipShortcut = nil
        while splitChips.count < members.count {
            let chip = BrowserNativeSidebarSplitChipView()
            chip.closeButton.onAction = { [weak self, weak chip] in
                guard let self, let id = chip?.tabID else { return }
                onCloseSplitMember(id)
            }
            chip.onPress = { [weak self, weak chip] in
                guard let self, let id = chip?.tabID else { return }
                onSelectSplitMember(id)
            }
            addSubview(chip)
            splitChips.append(chip)
        }
        while splitChips.count > members.count {
            splitChips.removeLast().removeFromSuperview()
        }
        for (chip, tab) in zip(splitChips, members) {
            chip.update(
                tab: tab,
                focused: selected && tab.id == focusedTabID,
                icon: icons[tab.id],
                recording: recordingTabIDs.contains(tab.id),
            )
            let action = BrowserSidebarCloseAction(tab: tab, current: tab.id == focusedTabID)
            chip.closeButton.configureSymbol(action.symbol, title: BrowserStrings.tabCloseAction)
            chip.isCompact = name != nil
        }
        setAccessibilityIdentifier("browser.sidebar.split.\(members.first?.id ?? "")")
        updateCommon(
            renaming: false,
            renameTitle: title,
            isResizing: isResizing,
            resetID: resetID,
        )
        setAccessibilityLabel("\(BrowserStrings.splitViewButtonTitle): \(title)")
    }

    func updateNewTab(isPresented: Bool, isResizing: Bool, descriptor _: BrowserCommandDescriptor) {
        let wasSelected = selected
        kind = .newTab
        title = BrowserStrings.sidebarNewTab
        indent = 0
        selected = isPresented
        tooltipTitle = nil
        tooltipShortcut = nil
        symbol.image = Self.symbol("plus", size: BrowserChromeLayout.sidebarNewTabSymbolSize, weight: .regular)
        symbol.contentTintColor = BrowserChromeColors.secondaryText
        setAccessibilityIdentifier("browser.sidebar.new-tab")
        updateCommon(renaming: false, renameTitle: title, isResizing: isResizing, resetID: 0)
        if wasSelected, !isPresented {
            synchronizeHoverWithPointer()
        }
    }

    func controlTextDidEndEditing(_: Notification) {
        if suppressNextBlur {
            suppressNextBlur = false
            return
        }
        guard isRenaming else { return }
        if kind == .space || hasRenameChanged {
            onCommitRename(renameField.stringValue)
        }
    }

    func control(_: NSControl, textView _: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)),
             #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)):
            suppressNextBlur = true
            renameField.pendingFocus = false
            if kind == .space || hasRenameChanged {
                onCommitRename(renameField.stringValue)
            } else {
                onCancelRename()
            }
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            suppressNextBlur = true
            renameField.pendingFocus = false
            renameField.stringValue = initialRenameTitle
            onCancelRename()
            return true
        default: return false
        }
    }

    /// The selection look alone; the next update brings the model's state.
    func showSelected(_ value: Bool) {
        guard selected != value else { return }
        selected = value
        refreshAppearance()
    }

    /// A light band crosses the title once, as Tidy Tab Titles gives it a new name.
    private func sweepTitle() {
        guard let host = layer else { return }
        let frame = titleLabel.frame.insetBy(dx: -4, dy: -2)
        let band = CAGradientLayer()
        band.frame = frame
        band.startPoint = CGPoint(x: 0, y: 0.5)
        band.endPoint = CGPoint(x: 1, y: 0.5)
        let clear = NSColor.white.withAlphaComponent(0).cgColor
        let light = NSColor.white.withAlphaComponent(0.55).cgColor
        band.colors = [clear, light, clear]
        band.locations = [-0.3, -0.15, 0]
        host.addSublayer(band)
        let move = CABasicAnimation(keyPath: "locations")
        move.fromValue = [-0.3, -0.15, 0]
        move.toValue = [1, 1.15, 1.3]
        move.duration = 0.5
        move.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        move.isRemovedOnCompletion = false
        move.fillMode = .forwards
        CATransaction.begin()
        CATransaction.setCompletionBlock { band.removeFromSuperlayer() }
        band.add(move, forKey: "sweep")
        CATransaction.commit()
    }

    /// A closed row is gone within a few frames, before the rows below arrive in its
    /// place, and sits under them meanwhile. The fade runs in the render server, so the
    /// work the close starts on the main thread does not hold it.
    /// Without a curve, the quick ease-out of a closed row.
    private func fadeOutAndRemove(curve: BrowserNativeAnimation.Curve? = nil) {
        wantsLayer = true
        superview?.addSubview(self, positioned: .below, relativeTo: nil)
        guard let layer, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            removeFromSuperview()
            return
        }
        let from = layer.presentation()?.opacity ?? Float(alphaValue)
        appearanceProgress = 0
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        CATransaction.setCompletionBlock { [weak self] in self?.removeFromSuperview() }
        alphaValue = 0
        let fade: CABasicAnimation
        if let curve {
            fade = curve.layerAnimation(keyPath: "opacity")
        } else {
            fade = CABasicAnimation(keyPath: "opacity")
            fade.duration = Self.removalFadeDuration
            fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
        }
        fade.fromValue = from
        fade.toValue = 0
        layer.add(fade, forKey: "removal")
        CATransaction.commit()
    }

    /// Follows Command while the pointer is on the pinned icon, for its caption.
    private func watchSeparateKey() {
        if pinnedIconHovered, separateKeyMonitor == nil {
            separateKeyHeld = NSEvent.modifierFlags.contains(.command)
            separateKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { [weak self] event in
                guard let self else { return event }
                let held = event.modifierFlags.contains(.command)
                if held != separateKeyHeld {
                    separateKeyHeld = held
                    refreshAppearance()
                }
                return event
            }
        } else if !pinnedIconHovered, let monitor = separateKeyMonitor {
            NSEvent.removeMonitor(monitor)
            separateKeyMonitor = nil
            separateKeyHeld = false
        }
    }

    private func updateSurface() {
        let selectedFill = enclosingSpaceThemePalette?.selection ?? BrowserChromeColors.rowSelected
        selectionSurface.alphaScale = selected || !multiSelected ? 1 : 0.82
        selectionSurface.fill =
            switch kind {
            case .split,
                 .tab:
                selected || multiSelected
                    ? selectedFill
                    : isHovered && !splitPinnedControls ? BrowserChromeColors.rowHover : nil
            case .newTab:
                isResizing
                    ? nil
                    : selected
                        ? selectedFill
                        : isHovered ? BrowserChromeColors.rowHover : nil
            case .folder:
                // The sidebar draws a band behind a folder that takes the drop.
                isHovered && !dropTargeted ? BrowserChromeColors.rowHover : nil
            case .space:
                dropTargeted ? selectedFill : isHovered ? BrowserChromeColors.rowHover : nil
            case .appTab: nil
            }
    }

    /// Only a Space without an icon needs to make room for the chevron.
    private func updateSpaceChevron() {
        let canSlide = iconlessSpace && hasPinnedTabs && !isRenaming && !isResizing
        let reveal = canSlide && isHovered
        if !canSlide || window == nil {
            spaceHoverAnimation.cancel()
            revealingSpaceChevron = reveal
            spaceChevronProgress = reveal ? 1 : 0
        } else if reveal != revealingSpaceChevron {
            revealingSpaceChevron = reveal
            let from = spaceChevronProgress
            let to = reveal ? 1.0 : 0.0
            spaceHoverAnimation.start(.easeInOut(0.1)) { [weak self] progress in
                guard let self else { return }
                spaceChevronProgress = from + (to - from) * progress
                symbol.alphaValue = spaceChevronOpacity
                symbol.isHidden = spaceChevronOpacity == 0
                needsLayout = true
            }
        }
        let disclosure = iconlessSpace || showsSpaceChevron
        symbol.image = Self.symbol(
            disclosure ? "chevron.right" : baseSymbol,
            size: BrowserChromeLayout.sidebarSpaceSymbolSize,
        )
        symbol.alphaValue = iconlessSpace ? spaceChevronOpacity : 1
        symbol.isHidden = iconlessSpace && !showsSpaceChevron
        symbol.contentTintColor = disclosure ? BrowserChromeColors.secondaryText : BrowserChromeColors.primaryText
        updateDisclosureTransform()
    }

    private func updateDisclosureTransform() {
        let angle = kind == .space && showsSpaceChevron ? .pi / 2 * disclosureProgress : 0
        symbol.wantsLayer = true
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        symbol.layer?.setAffineTransform(CGAffineTransform(translationX: symbol.bounds.midX, y: symbol.bounds.midY)
            .rotated(by: angle)
            .translatedBy(x: -symbol.bounds.midX, y: -symbol.bounds.midY))
        CATransaction.commit()
    }

    /// Chips: 28 pt tall, equal widths, 4 pt apart and 4 pt inside the
    /// row's own rounded surface.
    /// `y` moved up onto a whole pixel of the window's display. Between two pixels, a 1x
    /// display draws the title's text a pixel lower than its rename editor's, so the text
    /// jumped as renaming began; a 2x display keeps half points as they are.
    private func backingPixelY(_ y: CGFloat) -> CGFloat {
        guard let window else { return y }
        let scale = window.backingScaleFactor
        let windowY = convert(NSPoint(x: 0, y: y), to: nil).y
        let aligned = (windowY * scale).rounded(.up) / scale
        return convert(NSPoint(x: 0, y: aligned), from: nil).y
    }

    private func layoutSplitChips() {
        let inset: CGFloat = 4
        let spacing: CGFloat = 4
        let height = min(BrowserNativeSidebarSplitChipView.height, max(bounds.height - inset * 2, 0))
        let count = CGFloat(splitChips.count)
        guard count > 0 else { return }
        if splitName != nil {
            let side = height
            var x = bounds.width - inset - side * count - spacing * (count - 1)
            let chipsMinX = x
            for chip in splitChips {
                chip.frame = NSRect(x: x, y: ((bounds.height - side) / 2).rounded(), width: side, height: side)
                x += side + spacing
            }
            let icon = BrowserChromeLayout.sidebarFaviconSize
            symbol.frame = NSRect(
                x: indent + (BrowserChromeLayout.sidebarRowLeadingColumnWidth - icon) / 2,
                y: (bounds.height - icon) / 2,
                width: icon,
                height: icon,
            )
            let titleX = indent + BrowserChromeLayout.sidebarRowTitleX
            titleLabel.frame = NSRect(
                x: titleX,
                y: (bounds.height - titleLineHeight) / 2,
                width: max(chipsMinX - 6 - titleX, 0),
                height: titleLineHeight,
            )
            return
        }
        let available = max(bounds.width - indent - inset * 2 - spacing * (count - 1), 0)
        let width = (available / count).rounded(.down)
        var x = indent + inset
        for chip in splitChips {
            chip.frame = NSRect(x: x, y: ((bounds.height - height) / 2).rounded(), width: width, height: height)
            x += width + spacing
        }
    }

    private func selectSplitMember(at event: NSEvent?) {
        let point = event.map { convert($0.locationInWindow, from: nil) }
        let chip = point.flatMap { point in splitChips.first { $0.frame.contains(point) } }
        if let id = chip?.tabID ?? splitChips.first(where: \.isFocused)?.tabID ?? splitMemberIDs.first {
            onSelectSplitMember(id)
        }
    }

    /// A plain press shows its page at once instead of on release; a press on
    /// the shown tab still renames it on release.
    private func selectOnPress(_ event: NSEvent) -> Bool {
        guard !isRenaming, event.clickCount == 1,
              event.modifierFlags.intersection([.command, .shift, .control, .option]).isEmpty
        else { return false }
        switch kind {
        case .tab:
            // A picked row waits for the release: a drag from it carries every picked tab.
            if selected || multiSelected {
                return false
            }
            if splitPinnedControls {
                let point = convert(event.locationInWindow, from: nil)
                if point.x >= indent, point.x < indent + BrowserChromeLayout.sidebarPinnedURLIconButtonSize {
                    return false
                }
            }
            onShowSelectionAtOnce?(self)
            onSelect()
            return true
        case .appTab:
            onSelect()
            return true
        case .split:
            selectSplitMember(at: event)
            return true
        case .folder, .newTab, .space:
            return false
        }
    }

    private func primaryClick(_ event: NSEvent?) {
        guard !isRenaming else { return }
        switch kind {
        case .tab:
            if splitPinnedControls, let event, event.modifierFlags.contains(.command),
               !event.modifierFlags.contains(.shift)
            {
                let point = convert(event.locationInWindow, from: nil)
                if point.x >= indent, point.x < indent + BrowserChromeLayout.sidebarPinnedURLIconButtonSize {
                    onSeparateFromPinnedTab()
                    return
                }
            }
            if let event, !event.modifierFlags.intersection([.command, .shift]).isEmpty {
                onModifiedSelect(event.modifierFlags.intersection(.deviceIndependentFlagsMask))
                return
            }
            if splitPinnedControls, let event {
                let point = convert(event.locationInWindow, from: nil)
                if point.x >= indent, point.x < indent + BrowserChromeLayout.sidebarPinnedURLIconButtonSize {
                    onBackToPinnedURL()
                    return
                }
            }
            if selected {
                onBeginRename()
            } else {
                onSelect()
            }
        case .folder: onToggle()
        case .space: if hasPinnedTabs {
                onToggle()
            } else {
                onBeginRename()
            }
        case .appTab,
             .newTab: onSelect()
        case .split: selectSplitMember(at: event)
        }
    }

    private func updateCommon(renaming: Bool, renameTitle: String, isResizing: Bool, resetID: Int) {
        titleLabel.stringValue = displayedTitle
        titleLabel.font = BrowserChromeTheme.font(
            ofSize: kind == .space ? BrowserChromeLayout.sidebarSpaceFontSize : BrowserChromeLayout.sidebarRowFontSize,
            weight: kind == .folder || kind == .space ? .semibold : .regular,
        )
        // The editor keeps the title's font, so a folder's name stays semibold.
        renameField.font = titleLabel.font
        if kind != .newTab {
            titleLabel.textColor = kind == .space
                ? BrowserChromeColors.sidebarDimText
                : enclosingSpaceThemePalette?.title.nsColor ?? BrowserChromeColors.sidebarRowText
        }
        setAccessibilityLabel(title)
        if self.resetID != resetID || isResizing && !self.isResizing {
            resetInteraction()
        }
        self.resetID = resetID
        self.isResizing = isResizing
        if isRenaming != renaming {
            isRenaming = renaming
            if renaming {
                initialRenameTitle = renameTitle
                renameField.stringValue = renameTitle
                suppressNextBlur = false
            } else {
                suppressNextBlur = true
            }
            renameField.syncFocus(renaming)
        }
        isInteractionEnabled = !isResizing && !renaming
        refreshAppearance()
    }

    private func refreshAppearance() {
        if kind == .newTab {
            titleLabel.textColor = selected
                ? BrowserChromeColors.sidebarPrompt(
                    BrowserChromeColors.sidebarDimText,
                    hasSpaceTheme: enclosingSpaceThemePalette != nil,
                )
                : BrowserChromeColors.sidebarDimText
        }
        titleLabel.isHidden = kind == .appTab || (kind == .split && splitName == nil) || isRenaming
        renameField.isHidden = !isRenaming
        folderIcon.isHidden = kind != .folder
        // VoiceOver hears which tab is shown or selected.
        setAccessibilitySelected((kind == .tab || kind == .appTab || kind == .split) && (selected || multiSelected))
        // Hover splits a background row into the icon and title areas, and the slash
        // between them goes; the shown tab loses it only over its icon.
        let slashVisible = showsPinnedSlash && !(isHovered && (!selected || pinnedIconHovered))
        if pinnedSlash.isHidden == slashVisible {
            pinnedSlash.isHidden = !slashVisible
            needsLayout = true
        }
        updateSurface()
        let isTab = kind == .tab || kind == .appTab
        let showsJoin = isTab && calendarMeeting?.joinable == true && !isRenaming && !isResizing
        let replacesIcon = kind == .appTab && showsJoin
        favicon.isHidden = !isTab || tabIcon != nil || replacesIcon
        let hidesSymbol = isTab
            ? tabIcon == nil || replacesIcon
            : kind == .folder || (kind == .split && splitName == nil)
        symbol.isHidden = hidesSymbol
        for chip in splitChips {
            chip.isHidden = kind != .split
            chip.isInteractionEnabled = !isResizing
        }
        let showCaption = !isRenaming && ((isTab && calendarMeeting != nil)
            || (kind == .tab && (pinnedIconHovered || developerHost != nil || showsRenameHint)))
        captionLabel.alignment = kind == .appTab ? .center : .natural
        if kind == .appTab {
            tooltipCaption = calendarMeeting?.title
            setAccessibilityLabel([title, calendarMeeting?.title, calendarMeeting?.caption]
                .compactMap(\.self)
                .joined(separator: ", "))
        }
        developerBorder.isHidden = kind != .tab || developerHost == nil || !selected
        if showCaption != captionTarget {
            captionTarget = showCaption
            let from = captionProgress
            let to = showCaption ? 1.0 : 0.0
            if showCaption {
                captionLabel.isHidden = false
            }
            if window == nil || kind == .appTab {
                captionProgress = to
                captionLabel.isHidden = !showCaption
                captionLabel.alphaValue = to
            } else {
                captionAnimation.start(.caption) { [weak self] progress in
                    guard let self else { return }
                    captionProgress = from + (to - from) * progress
                    captionLabel.alphaValue = captionProgress
                    needsLayout = true
                } completion: { [weak self] in self?.captionLabel.isHidden = !showCaption }
            }
        }
        captionLabel.stringValue = pinnedIconHovered
            ? separateKeyHeld
                ? BrowserStrings.pinnedTabSeparate
                : BrowserStrings.pinnedTabBackToPinnedURL
            : developerHost ?? (showsRenameHint ? BrowserStrings.maxRenameHint : calendarMeeting?.caption ?? "")
        closeButton.isHidden = !(kind == .space || kind == .tab) || !isHovered || isRenaming || isResizing
        let showsShareTab = kind == .tab && offersShareTabInstead && !isRenaming && !isResizing
        if shareTabButton.isHidden == showsShareTab {
            shareTabButton.isHidden = !showsShareTab
            needsLayout = true
        }
        if joinButton.isHidden == showsJoin {
            joinButton.isHidden = !showsJoin
            needsLayout = true
        }
        let showsPeekBadge = kind == .tab && peekPageURLString != nil && closeButton.isHidden && !isRenaming
            && !showsJoin && !showsShareTab
        if peekBadge.isHidden == showsPeekBadge {
            peekBadge.isHidden = !showsPeekBadge
            needsLayout = true
        }
        muteButton.isHidden = kind != .tab || !(isMuted || isAudible) || isRenaming || isResizing
        let showsRecording = (kind == .tab || kind == .appTab) && isRecording && !isRenaming
        if recordingDot.isHidden == showsRecording {
            recordingDot.isHidden = !showsRecording
            needsLayout = true
        }
        if kind == .space {
            updateSpaceChevron()
        }
        permitsTooltip = !isRenaming && !isResizing && !pinnedIconHovered && !accessoryHovered &&
            !(kind == .newTab && selected)
        refreshTooltip()
        needsLayout = true
        needsDisplay = true
    }
}

// MARK: - BrowserSidebarJoinButton

/// A calendar row's Join: a small accent pill with its word, which joins the meeting's call.
final class BrowserSidebarJoinButton: BrowserNativePressableView {
    // MARK: Internal

    override var fittingSize: NSSize {
        let text = label.intrinsicContentSize
        return NSSize(width: ceil(text.width) + 16, height: 20)
    }

    override var isFlipped: Bool { true }

    // MARK: Private

    private let label = BrowserNativeControls.label(
        BrowserStrings.calendarJoin,
        size: 11.5,
        weight: .semibold,
        color: .white,
    )

    init() {
        super.init(frame: .zero)
        cornerRadius = 6
        fillColor = .controlAccentColor
        addSubview(label)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(BrowserStrings.calendarJoin)
        tooltipTitle = BrowserStrings.calendarJoinMeeting
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let text = label.intrinsicContentSize
        label.frame = NSRect(
            x: (bounds.width - text.width) / 2,
            y: (bounds.height - text.height) / 2,
            width: ceil(text.width),
            height: ceil(text.height),
        )
    }

    override func accessibilityPerformPress() -> Bool {
        onClick(nil)
        return true
    }
}

// MARK: - BrowserNativeSidebarPinnedSlashView

/// A line corner to corner, 1 pt in from each, 2 pt wide with round caps,
/// leaning forward: 15 pt tall and 2 pt across.
final class BrowserNativeSidebarPinnedSlashView: NSView {
    // MARK: Internal

    static let size = NSSize(width: 4, height: 15)

    override var isFlipped: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        isHidden = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func hitTest(_: NSPoint) -> NSView? { nil }

    override func draw(_: NSRect) {
        let path = NSBezierPath()
        path.move(to: NSPoint(x: 1, y: bounds.height - 1))
        path.line(to: NSPoint(x: bounds.width - 1, y: 1))
        path.lineWidth = 2
        path.lineCapStyle = .round
        BrowserChromeColors.sidebarPinnedSlash.setStroke()
        path.stroke()
    }
}

// MARK: - BrowserNativeSidebarSelectionSurface

/// A row's hover or selection pill, with a continuous curve and a short fade.
private final class BrowserNativeSidebarSelectionSurface: NSView {
    // MARK: Internal

    override var wantsUpdateLayer: Bool { true }

    var fill: NSColor? { didSet { if fill != oldValue { needsDisplay = true } } }
    var alphaScale: CGFloat = 1 { didSet { if alphaScale != oldValue { needsDisplay = true } } }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = BrowserChromeLayout.sidebarRowCornerRadius
        layer?.cornerCurve = .continuous
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func hitTest(_: NSPoint) -> NSView? { nil }

    override func updateLayer() {
        guard let layer else { return }
        let color = fill.map { $0.withAlphaComponent($0.alphaComponent * alphaScale).cgColor } ?? NSColor.clear.cgColor
        guard color != layer.backgroundColor else { return }
        layer.backgroundColor = color
    }
}

// MARK: - BrowserNativeSidebarSplitChipView

/// One pane of a Split View row: favicon, title and a close button on hover.
final class BrowserNativeSidebarSplitChipView: NSView {
    // MARK: Internal

    static let height: CGFloat = 28

    override var isFlipped: Bool { true }

    let closeButton = BrowserNativeChromeButton(symbol: "xmark", title: "", style: .sidebarClose, action: {})
    private(set) var tabID: String?
    private(set) var isFocused = false
    var onPress: () -> Void = {}

    var isHovered = false {
        didSet {
            guard oldValue != isHovered else { return }
            closeButton.isHidden = !isHovered || !isInteractionEnabled || isCompact
            needsLayout = true
            needsDisplay = true
        }
    }

    var isInteractionEnabled = true {
        didSet { closeButton.isHidden = !isHovered || !isInteractionEnabled || isCompact }
    }

    /// A favicon-only chip in a renamed split row; its pane closes from the row menu.
    var isCompact = false {
        didSet {
            guard oldValue != isCompact else { return }
            titleLabel.isHidden = isCompact
            closeButton.isHidden = !isHovered || !isInteractionEnabled || isCompact
            needsLayout = true
        }
    }

    /// Split cells lead with the recording dot.
    let recordingDot = BrowserRecordingDotView()

    // MARK: Private

    private let selectionSurface = BrowserNativeSidebarSelectionSurface()
    private let favicon: BrowserFaviconNSView = {
        let view = BrowserFaviconNSView()
        view.fallback = .square
        return view
    }()

    private let symbol = NSImageView()
    private let titleLabel = BrowserNativeControls.label("", size: 12.5, weight: .medium)

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        for view in [favicon, symbol, recordingDot, titleLabel, closeButton] {
            addSubview(view)
        }
        symbol.isHidden = true
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.maximumNumberOfLines = 1
        titleLabel.cell?.wraps = false
        closeButton.isHidden = true
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        let icon = BrowserChromeLayout.sidebarFaviconSize
        if isCompact {
            favicon.frame = NSRect(
                x: (bounds.width - icon) / 2,
                y: (bounds.height - icon) / 2,
                width: icon,
                height: icon,
            )
            symbol.frame = favicon.frame
            let dot = BrowserRecordingDotView.diameter
            recordingDot.frame = NSRect(x: 3, y: 3, width: dot, height: dot)
            return
        }
        let padding: CGFloat = 7
        var iconX = padding
        if !recordingDot.isHidden {
            let dot = BrowserRecordingDotView.diameter
            recordingDot.frame = NSRect(x: padding, y: (bounds.height - dot) / 2, width: dot, height: dot)
            iconX = recordingDot.frame.maxX + 5
        }
        favicon.frame = NSRect(x: iconX, y: (bounds.height - icon) / 2, width: icon, height: icon)
        symbol.frame = favicon.frame
        let closeSize: CGFloat = 20
        closeButton.frame = NSRect(
            x: bounds.width - closeSize - 4,
            y: (bounds.height - closeSize) / 2,
            width: closeSize,
            height: closeSize,
        )
        let titleX = favicon.frame.maxX + 6
        let trailing = closeButton.isHidden ? bounds.width - padding : closeButton.frame.minX - 2
        titleLabel.frame = NSRect(x: titleX, y: (bounds.height - 17) / 2, width: max(trailing - titleX, 0), height: 17)
    }

    override func draw(_: NSRect) {
        (isFocused ? BrowserChromeColors.splitChipFocused : BrowserChromeColors.splitChip).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill()
        if isHovered, !isFocused {
            BrowserChromeColors.rowHover.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill()
        }
    }

    override func accessibilityPerformPress() -> Bool {
        onPress()
        return true
    }

    /// `icon` is the tab's chosen symbol, shown instead of its favicon.
    func update(tab: BrowserChromeModel.Tab, focused: Bool, icon: String? = nil, recording: Bool = false) {
        tabID = tab.id
        if recordingDot.isHidden == recording {
            recordingDot.isHidden = !recording
            needsLayout = true
        }
        if isFocused != focused {
            isFocused = focused
            needsDisplay = true
        }
        favicon.update(url: tab.faviconURL, pageURLString: tab.urlString)
        favicon.isHidden = icon != nil
        symbol.isHidden = icon == nil
        symbol.image = icon.flatMap {
            BrowserIconImage.image(named: $0, pointSize: 12)
        }
        symbol.contentTintColor = BrowserChromeColors.primaryText
        titleLabel.stringValue = tab.displayTitle
        titleLabel.textColor = BrowserChromeColors.primaryText
        closeButton.setAccessibilityLabel(BrowserStrings.tabCloseAction)
        closeButton.setAccessibilityIdentifier("browser.sidebar.split-member.close.\(tab.id)")
        setAccessibilityLabel(tab.displayTitle)
        setAccessibilityIdentifier("browser.sidebar.split-member.\(tab.id)")
    }
}

// MARK: - BrowserDeveloperRowBorder

/// The hazard-tape edge of a selected row whose site is in Developer Mode.
private final class BrowserDeveloperRowBorder: NSView {
    private let base = CAShapeLayer()
    private let dashes = CAShapeLayer()

    /// The bounds the dashes were laid out for; every row has a border, mostly hidden.
    private var shapedBounds: CGRect?

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        for shape in [base, dashes] {
            shape.fillColor = nil
            shape.lineWidth = 2
            layer?.addSublayer(shape)
        }
        base.strokeColor = NSColor(srgbRed: 49 / 255, green: 41 / 255, blue: 14 / 255, alpha: 1).cgColor
        dashes.strokeColor = NSColor(srgbRed: 247 / 255, green: 206 / 255, blue: 70 / 255, alpha: 1).cgColor
        dashes.lineDashPattern = [6, 6]
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    override func hitTest(_: NSPoint) -> NSView? { nil }

    override func viewDidUnhide() {
        super.viewDidUnhide()
        needsLayout = true
    }

    override func layout() {
        super.layout()
        guard !isHidden, shapedBounds != bounds else { return }
        shapedBounds = bounds
        let radius = BrowserChromeLayout.sidebarRowCornerRadius
        let path = CGPath(
            roundedRect: bounds.insetBy(dx: 1, dy: 1),
            cornerWidth: radius,
            cornerHeight: radius,
            transform: nil,
        )
        for shape in [base, dashes] {
            shape.frame = bounds
            shape.path = path
        }
    }
}

// MARK: - BrowserSidebarSymbolView

/// Rows set their symbol on every refresh; handing it the image it already shows
/// leaves the view alone instead of redrawing it.
final class BrowserSidebarSymbolView: NSImageView {
    override var image: NSImage? {
        get { super.image }
        set {
            guard newValue !== super.image else { return }
            super.image = newValue
        }
    }
}
