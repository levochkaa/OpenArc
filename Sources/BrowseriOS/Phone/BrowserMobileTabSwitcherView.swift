// BrowserMobileTabSwitcherView.swift

import CoreImage
import UIKit

// MARK: - BrowserMobileTabSwitcherView

/// The tab switcher shows a scrolling grid or an overlapping row, the newest on
/// the right and on top, the pinned tabs before all others. Swiping sideways moves through them, a tap opens one,
/// flicking one up closes it, and a tap between them goes back to the tab
/// that was open. The bar's Spaces, New Tab and Settings sit over it.
final class BrowserMobileTabSwitcherView: UIView, UIScrollViewDelegate, UIGestureRecognizerDelegate {
    // MARK: Internal

    struct Entry: Equatable {
        let id: String
        let title: String
        let urlString: String
        /// A private tab, which shows eyes before its title.
        var isPrivate = false
        /// Pinned to the start of the switcher, which shows a pin on the card.
        var isPinned = false
    }

    /// Room between neighbors to the right of the focused card, as a share of the width.
    static let forwardStep: CGFloat = 0.495
    /// The finger's travel that moves the row one card, as a share of the
    /// width: shorter than the room between cards, so a dragged card moves
    /// about 1.4 times as far as the finger.
    static let scrollStep: CGFloat = 0.345
    /// How far the card left of the focused one sits, as a share of the width.
    static let backwardStep: CGFloat = 0.18
    static let newestExtraStep: CGFloat = 0.062
    static let cardHeightShare: CGFloat = 0.65
    static let cornerRadius: CGFloat = 26
    /// A flicked card's flight off the top and the row closing the gap behind
    /// it: one critically damped spring.
    static let closeDuration: TimeInterval = 0.3
    /// How long a flick's speed carries the row on before it settles on a card.
    static let flickReach: CGFloat = 0.14
    /// How fast the row closes on its card once let go, per second.
    static let settleRate: CGFloat = 10.7

    var menuForTab: ((String, UIView) -> UIMenu?)?
    /// The last picture taken of a tab's page.
    var pictureForTab: ((String) -> UIImage?)?
    var onOpen: ((String) -> Void)?
    var onClose: ((String) -> Void)?
    /// A tab took its place before another one, or last, among the pinned tabs or among the others.
    var onMove: ((_ id: String, _ before: String?, _ isPinned: Bool) -> Void)?
    /// The finger let go of a tile it moved: what changed in the tabs meanwhile may show.
    var onMoveEnd: (() -> Void)?
    /// A tap outside the cards.
    var onDismiss: (() -> Void)?
    /// A finger drags the cards, which may still be on their way in.
    var onTake: (() -> Void)?
    /// Asked as a finger comes down, with whether the last one came down there too: the page under the cards gets it.
    var passesTouch: ((_ isSamePlace: Bool) -> Bool)?
    /// The app's backdrop behind the cards.
    let backdrop = BrowserMobileAppBackdrop()

    private(set) var entries = [Entry]()
    /// The last tab of the grid, let go and still open: it closes once its card is gone, as search comes up then.
    private(set) var closingID: String?
    /// Index of the card in the middle, fractional while scrolling.
    private(set) var position: CGFloat = 0
    /// The grid is laid out before it has a window. Use the page's complete
    /// safe area for both the first layout and the landing, even while UIKit
    /// hides the status column.
    var pageInsets = UIEdgeInsets.zero {
        didSet {
            guard oldValue != pageInsets else { return }
            setNeedsLayout()
        }
    }

    /// An animation moves the cards: a layout pass meanwhile, such as the one
    /// the safe area brings as the status bar hides on iPhone Duo, leaves
    /// them where it puts them instead of snapping them to their places.
    var holdsCards = false {
        didSet {
            if oldValue, !holdsCards { setNeedsLayout() }
        }
    }

    // MARK: Private

    private(set) var isGrid = false

    private(set) var zoomIndex = 0

    private var lastTouch: (time: TimeInterval, point: CGPoint, isSamePlace: Bool)?

    /// Laying out for a new size: the scroll view's offset moves with it and
    /// no longer tells the card in the middle.
    private var isResizing = false

    private var revealFocus = false
    private let cardsLayer = UIView()
    private let scroller = UIScrollView()
    private lazy var gridMenu = UIContextMenuInteraction(delegate: self)
    /// The finger on the grid, also once a menu has taken it from every gesture.
    private let finger = Finger()
    /// The held tile, where the finger took it, and from there to the tile's middle.
    private var heldTile: (id: String, point: CGPoint, grip: CGSize)?
    private var tileMove: TileMove?
    private var tileLink: BrowserFrameLink?
    /// What the open menu shows of its tile.
    private weak var menuPreview: Card?
    private var cards = [String: Card]()
    /// The grid's context menu is open or still closing.
    private var isMenuOpen = false
    /// The finger took the tile out of the menu, which has nothing to close onto.
    private var isMenuLeft = false
    private var menuFollowUp: (() -> Void)?
    private weak var liftGesture: UIPanGestureRecognizer?
    private var liftedCard: Card?
    private var liftedID: String?
    /// The card of the row under the finger and how far down it is: the older ones go back and forth behind it.
    private var pulled: (id: String, offset: CGFloat)?
    /// Brings the row to rest on a card after a flick, faster than the
    /// scroll view's own deceleration.
    private var settleLink: CADisplayLink?
    private var settle: (start: CGFloat, target: CGFloat, began: CFTimeInterval)?

    private var pinchFocus: Int?
    private var pinchAnchor = CGPoint.zero
    private var gridFocusY: CGFloat?

    /// During a page pinch, the page and its immediate neighbors travel above
    /// the stationary selector. Only three previews ever need a second view.
    private let zoomLayer = UIView()
    private var zoomBlur = UIVisualEffectView()
    private var blurAnimator: UIViewPropertyAnimator?
    private var settlingZoom = false
    private var zoomCards = [Int: (source: Card, copy: Card)]()
    private var zoomStart: BrowserFrameLink?
    private var zoomTracking: BrowserFrameLink?
    private var zoomTarget: BrowserMobileTabPinch?
    private var zoomMotion = BrowserMobilePageZoom()

    /// A tile is under the finger: the order of `entries` is the finger's.
    var isMovingTile: Bool { tileMove != nil }

    var cardSize: CGSize {
        // A card is the page below the status bar, as wide as that is for
        // its height. The width stays unrounded: a rounded one would leave the
        // page's picture a fraction of a point short of the card's bottom.
        let height = (bounds.height * Self.cardHeightShare).rounded()
        let pageHeight = max(bounds.height - pageInsets.top, 1)
        return CGSize(width: height * bounds.width / pageHeight, height: height)
    }

    private var grid: BrowserMobileTabGrid {
        BrowserMobileTabGrid(size: bounds.size, insets: pageInsets, count: entries.count)
    }

    /// Whether the pages beside the one under the fingers came in.
    private var showsNeighbors: Bool { zoomMotion.neighbors > 0 }

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.tabSwitcher"
        backgroundColor = UIColor(red: 0.1, green: 0.1, blue: 0.13, alpha: 1)
        addSubview(backdrop)
        addSubview(cardsLayer)
        scroller.delegate = self
        scroller.showsHorizontalScrollIndicator = false
        scroller.decelerationRate = .fast
        // The row pages by its own offset: a safe-area inset (the camera's
        // side in landscape) would shift every card off its place.
        scroller.contentInsetAdjustmentBehavior = .never
        scroller.panGestureRecognizer.maximumNumberOfTouches = 1
        scroller.alwaysBounceHorizontal = true
        scroller.backgroundColor = .clear
        scroller.isAccessibilityElement = false
        addSubview(scroller)
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped(_:)))
        scroller.addGestureRecognizer(tap)
        let lift = UIPanGestureRecognizer(target: self, action: #selector(lifted(_:)))
        lift.delegate = self
        lift.maximumNumberOfTouches = 1
        scroller.addGestureRecognizer(lift)
        scroller.panGestureRecognizer.require(toFail: lift)
        self.liftGesture = lift
        scroller.addGestureRecognizer(finger)
        finger.onHold = { [weak self] point in
            guard let self, isGrid, !isMenuOpen, !scroller.isDragging, let index = entryIndex(at: point),
                  cardFrame(index: index, position: position).contains(point) else { return }
            hold(entries[index].id)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        // Turning keeps the same card in the middle.
        isResizing = true
        defer { isResizing = false }
        backdrop.frame = bounds
        // Assigning the same frame or content size mid-drag cancels UIKit’s rubber band.
        if scroller.frame != bounds { scroller.frame = bounds }
        cardsLayer.bounds.size = bounds.size
        cardsLayer.center = CGPoint(x: bounds.midX, y: bounds.midY)
        cards.values.forEach(applyCrop)
        if isGrid {
            let grid = grid
            let size = CGSize(width: bounds.width, height: grid.contentHeight)
            if scroller.contentSize != size {
                scroller.contentSize = size
                // Fewer cards may leave the grid scrolled past its end.
                let end = max(0, size.height - bounds.height)
                if !scroller.isTracking, scroller.contentOffset.y > end { scroller.contentOffset.y = end }
            }
            if revealFocus, !entries.isEmpty {
                scroller.contentOffset = CGPoint(x: 0, y: gridOffset(revealing: Int(position.rounded())))
                revealFocus = false
            }
            if !holdsCards { layoutCards() }
            return
        }
        let step = bounds.width * Self.scrollStep
        scroller.contentSize = CGSize(width: bounds.width + step * CGFloat(max(entries.count - 1, 0)), height: 1)
        guard !holdsCards else { return }
        if !scroller.isDragging, !scroller.isDecelerating, settle == nil {
            scroller.contentOffset = CGPoint(x: position * step, y: 0)
        }
        layoutCards()
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        if let event, event.type == .touches, passesTouch?(isSamePlace(point, event.timestamp)) == true { return nil }
        return super.hitTest(point, with: event)
    }

    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if newWindow == nil {
            stopSettle()
            zoomStart?.isEnabled = false
            zoomStart = nil
            stopTrackingPageZoom()
            endTileMove(isDropped: false)
        }
    }

    override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        guard gesture === liftGesture, let pan = gesture as? UIPanGestureRecognizer else { return true }
        let velocity = pan.velocity(in: self)
        onTake?()
        guard !holdsCards, pinchFocus == nil else { return false }
        if isGrid {
            guard abs(velocity.x) > abs(velocity.y) * 1.2 else { return false }
        } else if abs(velocity.y) <= abs(velocity.x) * 1.2 {
            return false
        }
        return entryIndex(at: dragOrigin(pan)) != nil
    }

    /// How much smaller an older card is than the one in the middle, `back`
    /// steps behind it: a little one back, much more two back.
    static func olderCardScale(back: CGFloat) -> CGFloat {
        1 - 0.0065 * back - 0.0125 * back * back
    }

    /// How deep an older card looks, `back` steps behind the one in the middle:
    /// no deeper than two steps, unless it recedes behind a card pulled down.
    nonisolated static func depth(back: CGFloat, recession: CGFloat) -> CGFloat {
        max(min(back + min(recession, 0), 2), 0) + max(recession, 0)
    }

    /// How many steps the older cards go back behind a card pulled `offset`
    /// points down, or forward, below zero, behind one on its way up: a whole
    /// step, to close the gap, by the time it is off the top.
    nonisolated static func recession(offset: CGFloat, way: CGFloat) -> CGFloat {
        max(offset / max(way, 1), -1)
    }

    /// A card follows the finger up; pulled down it gives easily at first, even
    /// ahead of the finger, and harder and harder further.
    nonisolated static func liftedOffset(translation: CGFloat) -> CGFloat {
        translation < 0 ? translation : 10 * sqrt(translation)
    }

    /// Pulling right starts at finger speed, then meets progressively more resistance.
    nonisolated static func gridSwipeOffset(translation: CGFloat) -> CGFloat {
        translation <= 0 ? translation : translation / (1 + translation / 165)
    }

    static func commitsGridSwipe(translation: CGFloat, velocity: CGFloat, width: CGFloat) -> Bool {
        guard translation < 0, velocity < 300 else { return false }
        return -translation > width * 0.35 || velocity < -500
    }

    func beginLayoutPinch(at point: CGPoint) {
        guard !entries.isEmpty else { return }
        stopSettle()
        // Capture the visible card before cancelling a pan or momentum.
        // In the stack the exposed edge of a neighbor is not the focus.
        pinchFocus = isGrid ? nearestIndex(to: point) : Int(clampedPosition(position).rounded())
        pinchAnchor = point
        if #available(iOS 17.4,*) { scroller.stopScrollingAndZooming() } else { scroller.setContentOffset(
            scroller.contentOffset,
            animated: false,
        ) }
        scroller.isScrollEnabled = false
    }

    func updateLayoutPinch(_ progress: CGFloat) {
        guard pinchFocus != nil else { return }
        // The layout stays intact under the fingers. Resistance increases
        // smoothly past the switching threshold, even on a very wide pinch.
        let delta = (isGrid ? 0.36 : -0.32) * tanh(progress)
        let scale = 1 + delta
        cardsLayer.transform = CGAffineTransform(
            a: scale, b: 0, c: 0, d: scale,
            tx: (bounds.midX - pinchAnchor.x) * delta,
            ty: (bounds.midY - pinchAnchor.y) * delta,
        )
    }

    func endLayoutPinch(commit: Bool) {
        guard let focus = pinchFocus else { return }
        pinchFocus = nil
        if commit, isGrid {
            gridFocusY = cardFrame(index: focus, position: position).midY
        }
        UIView.browserSpring(
            springDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.32,
            bounce: 0.13, initialSpringVelocity: 0, delay: 0,
            options: [.beginFromCurrentState, .allowUserInteraction],
        ) {
            self.cardsLayer.transform = .identity
            if commit { self.setGrid(!self.isGrid, animated: false, focus: focus) }
            self.layoutCards()
            self.cards.values.forEach { $0.layoutIfNeeded() }
        }
        scroller.isScrollEnabled = true
    }

    /// `followsFinger`: the page goes where fingers take it, over the tabs' blur in either layout. Its neighbors come
    /// along: the row's next card lies over the page at rest and has to get there on the way.
    func beginPageZoom(at index: Int, followsFinger: Bool = false) {
        settlingZoom = false
        zoomIndex = index
        zoomLayer.frame = bounds
        zoomLayer.isUserInteractionEnabled = false
        if followsFinger || isGrid, !UIAccessibility.isReduceMotionEnabled,
           !UIAccessibility.isReduceTransparencyEnabled
        {
            zoomBlur.frame = bounds
            zoomLayer.addSubview(zoomBlur)
            // Scrub the material itself. Cross-fading a fully blurred image
            // leaves a sharp copy visible through it.
            let blur = UIViewPropertyAnimator(duration: 0.32, curve: .linear) { [zoomBlur] in
                zoomBlur.effect = UIBlurEffect(style: .systemUltraThinMaterialDark)
            }
            blur.pausesOnCompletion = true
            blur.fractionComplete = 0
            blurAnimator = blur
        }
        addSubview(zoomLayer)
        for i in entries.indices where i == index || (followsFinger && abs(i - index) == 1) {
            let entry = entries[i]
            guard let source = cards[entry.id] else { continue }
            let copy = source.previewCopy(movingLivePicture: true)
            // In the grid the caption belongs to the slot. Only the page travels.
            if i == index {
                if isGrid { source.setPreviewHidden(true) }
                else { source.isHidden = true }
            }
            zoomCards[i] = (source, copy)
            zoomLayer.addSubview(copy)
        }
    }

    /// Commit the grid and full-size page before starting the animation
    /// clock. Decoding the tiles in that first commit can take several frames.
    func afterFirstGridFrame(_ start: @escaping @MainActor () -> Void) {
        let link = BrowserFrameLink(view: self, afterCommit: true) { [weak self] link in
            link.isEnabled = false
            self?.zoomStart = nil
            start()
        }
        zoomStart = link
        link.isEnabled = true
    }

    func trackPageZoom(_ motion: BrowserMobileTabPinch) {
        zoomTarget = motion
        guard zoomTracking == nil else { return }
        zoomMotion = BrowserMobilePageZoom()
        zoomMotion.follow(motion, at: CACurrentMediaTime())
        // A held pinch sends no more gesture events. Keep following its
        // position and timing the pause until the fingers lift.
        let link = BrowserFrameLink(view: self) { [weak self] _ in
            guard let self, let zoomTarget else { return }
            zoomMotion.follow(zoomTarget, at: CACurrentMediaTime())
            updatePageZoom(
                zoomMotion.progress, shift: zoomMotion.shift, neighbors: zoomMotion.neighbors,
                verticalOffset: zoomMotion.verticalOffset,
            )
        }
        zoomTracking = link
        link.isEnabled = true
    }

    func settleBackground(showingGrid: Bool) {
        settlingZoom = true
        if showingGrid, let source = zoomCards[zoomIndex]?.source,
           let firstPage = zoomLayer.subviews.first(where: { $0 is Card })
        {
            // Keep the destination caption crisp even while the other tiles are blurred.
            source.isDetached = true
            zoomLayer.insertSubview(source, belowSubview: firstPage)
            source.frame = cardFrame(index: zoomIndex, position: position)
            if !isGrid {
                // The row's title comes in as the page reaches its card.
                source.setPreviewHidden(true)
                source.isHidden = false
                source.titleAlpha = 0
                bringNextCardForward()
            }
        }
        guard let blurAnimator else { return }
        // Still on its way the other direction, if the page turns back.
        if blurAnimator.isRunning { blurAnimator.pauseAnimation() }
        blurAnimator.isReversed = showingGrid
        let timing = UICubicTimingParameters(animationCurve: showingGrid ? .easeOut : .easeIn)
        blurAnimator.continueAnimation(withTimingParameters: timing, durationFactor: 1)
    }

    func stopTrackingPageZoom() {
        zoomTracking?.isEnabled = false
        zoomTracking = nil
        zoomTarget = nil
    }

    func updatePageZoom(
        _ progress: CGFloat, shift: CGFloat = 0, neighbors: CGFloat = 0, verticalOffset: CGFloat = 0,
    ) {
        let distance = max(0, min(1, 1 - progress))
        if !settlingZoom { blurAnimator?.fractionComplete = 0.58 * distance }
        if isGrid, !UIAccessibility.isReduceMotionEnabled {
            let backgroundScale = 1 + 0.085 * distance
            cardsLayer.transform = CGAffineTransform(scaleX: backgroundScale, y: backgroundScale)
        }
        let scale = 1 - 0.68 * progress
        let stride = BrowserMobileTabPinch.pageStride(scale: scale, width: bounds.width)
        let fullStride = BrowserMobileTabPinch.pageStride(scale: 1, width: bounds.width)
        for (index, pair) in zoomCards {
            let copy = pair.copy
            let side = CGFloat(index - zoomIndex)
            // A neighbor starts full size one screen away and shrinks into the
            // moving row. The active page follows the midpoint throughout.
            let reveal = side == 0 ? 1 : neighbors
            let pageScale = 1 + (scale - 1) * reveal
            let pageStride = fullStride + (stride - fullStride) * reveal
            copy.center = CGPoint(
                x: bounds.midX + side * pageStride + shift * stride * reveal,
                y: bounds.midY + verticalOffset * reveal,
            )
            copy.bounds.size = CGSize(width: bounds.width * pageScale, height: bounds.height * pageScale)
            copy.cornerAlpha = 0
            copy.setZoomCorner(progress: progress, grid: isGrid)
            copy.layoutIfNeeded()
        }
        makeRoom(neighbors: neighbors)
    }

    /// Only a released gesture or a tap has a fixed destination in the selector.
    func placeZoomInSelector() {
        cardsLayer.transform = .identity
        guard let copy = zoomCards[zoomIndex]?.copy else { return }
        // Sized once: a second size within the animation would shift the page's picture inside the card on the way.
        copy.setZoomCorner(progress: 1, grid: isGrid)
        copy.cornerAlpha = isGrid ? 1 : 0
        copy.frame = cardFrame(index: zoomIndex, position: position)
        copy.layoutIfNeeded()
        if !isGrid { zoomCards[zoomIndex]?.source.titleAlpha = 1 }
        for (index, pair) in zoomCards where index != zoomIndex {
            let frame = cardFrame(index: index, position: position)
            pair.source.alpha = 1
            if !isGrid { pair.source.center = CGPoint(x: frame.midX, y: frame.midY) }
            // One that never came in has nowhere to come from.
            guard showsNeighbors || !isGrid && index > zoomIndex else { continue }
            pair.copy.setZoomCorner(progress: 1, grid: isGrid)
            pair.copy.cornerAlpha = isGrid ? 1 : 0
            pair.copy.depthDim = pair.source.depthDim
            pair.copy.frame = frame
            pair.copy.layoutIfNeeded()
        }
    }

    func endPageZoom() {
        blurAnimator?.stopAnimation(true)
        blurAnimator = nil
        zoomBlur.effect = nil
        settlingZoom = false
        zoomLayer.removeFromSuperview()
        zoomBlur.removeFromSuperview()
        cardsLayer.transform = .identity
        if let source = zoomCards[zoomIndex]?.source {
            source.isHidden = false
            if source.clip.isHidden { source.setPreviewHidden(false) }
            if source.superview === zoomLayer {
                source.isDetached = false
                restoreLiftedCards()
            }
        }
        for (source, copy) in zoomCards.values {
            source.alpha = 1
            if let live = copy.livePicture {
                copy.livePicture = nil
                source.livePicture = live
            }
            copy.removeFromSuperview()
        }
        zoomCards.removeAll()
    }

    /// Ends a page's way to its place early: its card, and those of the pages beside it, go on from where the copies
    /// are, now among the others, which a finger may move meanwhile.
    func landPageZoom() {
        let base = cardsLayer.transform
        let title = zoomCards[zoomIndex]?.source.titleAlpha ?? 1
        let moving = zoomCards
            .filter { index, _ in index == zoomIndex || showsNeighbors || !isGrid && index > zoomIndex }
        let places = moving.map { _, pair in
            (
                card: pair.source,
                center: zoomLayer.convert(pair.copy.center, to: cardsLayer),
                size: pair.copy.bounds.size,
            )
        }
        let page = zoomCards[zoomIndex]?.source
        clearBlur()
        endPageZoom()
        UIView.performWithoutAnimation {
            layoutCards()
            cardsLayer.transform = base
            for place in places {
                place.card.center = place.center
                place.card.bounds.size = place.size
                place.card.layoutIfNeeded()
            }
            if !isGrid { page?.titleAlpha = title }
        }
        if isGrid { page?.layer.zPosition = 1 }
        UIView.browserSpring(
            springDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.2, bounce: 0, initialSpringVelocity: 0,
            delay: 0, options: [.allowUserInteraction],
        ) {
            self.cardsLayer.transform = .identity
            self.layoutCards()
            for place in places { place.card.layoutIfNeeded() }
        } completion: { [weak self] _ in
            if self?.liftedCard !== page { page?.layer.zPosition = 0 }
        }
    }

    func setGrid(_ enabled: Bool, animated: Bool, focus: Int? = nil) {
        guard enabled != isGrid else { return }
        stopSettle()
        if let index = focus ?? (isGrid ? entryIndex(at: CGPoint(x: bounds.midX, y: bounds.midY)) : nil) {
            position = CGFloat(index)
        }
        if liftedCard != nil {
            liftGesture?.isEnabled = false
            liftGesture?.isEnabled = true
        }
        isGrid = enabled
        if enabled {
            scroller.addInteraction(gridMenu)
        } else {
            scroller.removeInteraction(gridMenu)
        }
        revealFocus = enabled
        scroller.alwaysBounceHorizontal = !enabled
        scroller.alwaysBounceVertical = enabled
        scroller.contentInsetAdjustmentBehavior = .never
        scroller.showsVerticalScrollIndicator = enabled
        scroller.decelerationRate = enabled ? .normal : .fast
        setNeedsLayout()
        if animated, !UIAccessibility.isReduceMotionEnabled {
            UIView.animate(
                withDuration: 0.28,
                delay: 0,
                options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseInOut],
            ) {
                self.layoutIfNeeded()
            }
        } else {
            layoutIfNeeded()
        }
    }

    /// Replaces the cards, keeping pictures of tabs that stay. Animated, the
    /// cards that stay move to their new places, the others fade in and out.
    func setEntries(_ newEntries: [Entry], focus: CGFloat, animated: Bool = false) {
        let moves = animated && !holdsCards && window != nil && newEntries.map(\.id) != entries.map(\.id)
        let ids = Set(newEntries.map(\.id))
        let added = ids.subtracting(cards.keys)
        for (id, card) in cards where !ids.contains(id) {
            cards.removeValue(forKey: id)
            if moves { fadeOut(card) } else { card.removeFromSuperview() }
        }
        if entries.isEmpty { revealFocus = isGrid }
        entries = newEntries
        for entry in entries {
            let card = cards[entry.id] ?? Card()
            card.show(entry)
            card.openTab = { [weak self] in self?.onOpen?(entry.id) }
            card.closeTab = { [weak self] in self?.requestClose(entry.id) }
            card.canMove = { [weak self] in self?.place(of: entry.id, movedBy: $0) != nil }
            card.moveTab = { [weak self] in self?.move(entry.id, by: $0) }
            applyCrop(card)
            if cards[entry.id] == nil {
                cards[entry.id] = card
                cardsLayer.addSubview(card)
            }
        }
        orderCards()
        guard moves else {
            position = clampedPosition(focus)
            setNeedsLayout()
            layoutIfNeeded()
            return
        }
        stopSettle()
        // New cards appear in their places instead of flying in from a corner.
        UIView.performWithoutAnimation {
            let shown = position
            position = clampedPosition(focus)
            layoutCards(where: added.contains)
            position = shown
            for id in added {
                cards[id]?.alpha = 0
                cards[id]?.layoutIfNeeded()
            }
        }
        UIView.browserSpring(
            springDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.34, bounce: 0, initialSpringVelocity: 0,
            delay: 0, options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            self.position = self.clampedPosition(focus)
            self.setNeedsLayout()
            self.layoutIfNeeded()
        }
        UIView.animate(withDuration: 0.2, delay: 0.08, options: [.allowUserInteraction]) {
            for id in added {
                self.cards[id]?.alpha = 1
            }
        }
    }

    /// Fades every card out before the switcher itself goes.
    func fadeOutAll(completion: @escaping @MainActor () -> Void) {
        isUserInteractionEnabled = false
        cards.values.forEach { fadeOut($0, removes: false) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { completion() }
    }

    /// Runs `action` once the grid's context menu has closed, or at once when
    /// none is open: a menu closes onto its card, which must not move meanwhile.
    func afterMenu(_ action: @escaping () -> Void) {
        guard isMenuOpen else { return action() }
        menuFollowUp = action
    }

    func card(for id: String) -> Card? { cards[id] }

    func setPicture(_ image: UIImage?, for id: String) { cards[id]?.picture = image }

    func setLivePicture(_ view: UIView?, for id: String) { cards[id]?.livePicture = view }

    /// The page that was open shows WebKit's own layer, which comes out black in a copy, such as a menu's preview or a
    /// tile under the finger: before one the card takes the page's picture, as the other cards have.
    func replaceLivePicture(for id: String) {
        guard let card = cards[id], card.livePicture != nil, let picture = pictureForTab?(id) else { return }
        card.picture = picture
        card.livePicture = nil
    }

    func reloadIcons() { cards.values.forEach { $0.reloadIcon() } }

    /// Where a tab's card sits when the row is still at `position`.
    func cardFrame(index: Int, position: CGFloat) -> CGRect {
        if isGrid {
            return grid.frame(at: index).offsetBy(dx: 0, dy: -scroller.contentOffset.y)
        }
        return rowFrame(index: index, position: position)
    }

    /// Moves cards into `host`, a view over the ones above the switcher, so
    /// a flight to or from the tab stack passes over the bar.
    func lift(_ lifted: [Card], into host: UIView) {
        for card in lifted {
            host.addSubview(card)
        }
    }

    /// Brings lifted cards back among the others, in the row's order.
    func restoreLiftedCards() {
        for entry in entries {
            if let card = cards[entry.id] { cardsLayer.addSubview(card) }
        }
        layoutCards()
    }

    func cardFrame(for id: String) -> CGRect? {
        entries.firstIndex { $0.id == id }.map { cardFrame(index: $0, position: position) }
    }

    /// Places the cards of the tabs `includes` picks, all of them by default.
    func layoutCards(where includes: (String) -> Bool = { _ in true }) {
        let tiles = isGrid ? grid : nil
        cardsLayer.bounds.origin.y = isGrid ? scroller.contentOffset.y : 0
        let pull = pullOnOlderCards()
        for (index, entry) in entries.enumerated() where includes(entry.id) {
            guard let card = cards[entry.id], card !== liftedCard, !card.isDetached else { continue }
            let recession = index < pull.index ? pull.recession : 0
            let frame = tiles?.frame(at: index) ?? rowFrame(index: index, position: position, recession: recession)
            card.bounds.size = frame.size
            card.center = CGPoint(x: frame.midX, y: frame.midY)
            card.gridShare = isGrid ? 1 : 0
            let offset = CGFloat(index) - position
            let titleAlpha = (offset < 0 ? 1 + 0.32 * offset : min(1, 2 - offset)) - 0.32 * recession
            card.titleAlpha = isGrid ? 1 : min(1, max(0, titleAlpha))
            card.nameAlpha = isGrid ? 1 : max(0, 1 - abs(offset) * 1.4)
            card.depthDim = isGrid ? 0 : 0.17 * Self.depth(back: -offset, recession: recession)
            card.titleRoom = !isGrid && index + 1 < entries.count
                ? rowFrame(index: index + 1, position: position).minX - frame.minX
                : nil
        }
    }

    /// The cards older than `id` go back as it is pulled `offset` points down
    /// and come forward as it goes up.
    func recede(behind id: String, offset: CGFloat) {
        pulled = UIAccessibility.isReduceMotionEnabled ? nil : (id, offset)
        layoutCards()
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard !isResizing, !holdsCards else { return }
        if isGrid {
            // Grid frames stay in content coordinates throughout a scroll.
            cardsLayer.bounds.origin.y = scrollView.contentOffset.y
            return
        }
        let step = max(bounds.width * Self.scrollStep, 1)
        // UIScrollView rounds the offset to a physical pixel. Keep whole card
        // positions exact when the target is within that rounding error.
        let x = scrollView.contentOffset.x
        let nearest = (x / step).rounded()
        let halfPixel = 0.5 / max(1, scrollView.traitCollection.displayScale)
        position = abs(x - nearest * step) <= halfPixel ? nearest : x / step
        layoutCards()
    }

    func scrollViewWillEndDragging(
        _ scrollView: UIScrollView, withVelocity velocity: CGPoint, targetContentOffset: UnsafeMutablePointer<CGPoint>,
    ) {
        let step = max(bounds.width * Self.scrollStep, 1)
        guard !isGrid else { return }
        // A flick carries the row on for 0.14 s at its speed (`velocity` is in
        // points per millisecond): a quick one moves it two cards.
        let projected = (scrollView.contentOffset.x + velocity.x * 1000 * Self.flickReach) / step
        let current = scrollView.contentOffset.x / step
        // One flick moves one card or more, never back toward where it started;
        // a slow drag settles on the nearest card.
        var target = projected.rounded()
        if velocity.x > 0.35 { target = max(target, current.rounded(.up)) }
        if velocity.x < -0.35 { target = min(target, current.rounded(.down)) }
        let targetX = clampedPosition(target) * step
        let x = scrollView.contentOffset.x
        let maxX = max(scrollView.contentSize.width - scrollView.bounds.width, 0)
        // Past either end the scroll view bounces back on its own.
        guard x >= 0, x <= maxX else {
            targetContentOffset.pointee.x = targetX
            return
        }
        targetContentOffset.pointee.x = x
        startSettle(from: x, to: targetX)
    }

    func scrollViewWillBeginDragging(_: UIScrollView) {
        onTake?()
        stopSettle()
    }

    func requestClose(_ id: String) {
        if isGrid { closeGridTab(id) } else { onClose?(id) }
    }

    /// The cards before `index` move by `recession`.
    private func pullOnOlderCards() -> (index: Int, recession: CGFloat) {
        guard !isGrid, let pulled, let index = entries.firstIndex(where: { $0.id == pulled.id })
        else { return (0, 0) }
        let way = rowFrame(index: index, position: position).maxY
        return (index, Self.recession(offset: pulled.offset, way: way))
    }

    /// UIKit asks more than once about one touch.
    private func isSamePlace(_ point: CGPoint, _ time: TimeInterval) -> Bool {
        if let lastTouch, lastTouch.time == time { return lastTouch.isSamePlace }
        let isSamePlace = lastTouch.map { hypot(point.x - $0.point.x, point.y - $0.point.y) < 44 } ?? false
        lastTouch = (time, point, isSamePlace)
        return isSamePlace
    }

    /// The blur goes on fading over the cards by itself: cut off, they would turn sharp in one frame.
    private func clearBlur() {
        guard let blurAnimator else { return }
        let blur = zoomBlur
        self.blurAnimator = nil
        zoomBlur = UIVisualEffectView()
        blur.isUserInteractionEnabled = false
        insertSubview(blur, aboveSubview: cardsLayer)
        blurAnimator.pausesOnCompletion = false
        blurAnimator.addCompletion { _ in blur.removeFromSuperview() }
        if blurAnimator.isRunning { blurAnimator.pauseAnimation() }
        blurAnimator.continueAnimation(withTimingParameters: nil, durationFactor: 0.5)
    }

    /// Newer cards over older ones. Cards already in that order stay where
    /// they are, so one leaving keeps its place among them.
    private func orderCards() {
        let current = Set(cards.values.map(ObjectIdentifier.init))
        let views = cardsLayer.subviews.filter { current.contains(ObjectIdentifier($0)) }
        guard views.count != entries.count || !zip(views, entries).allSatisfy({ $0 === cards[$1.id] }) else { return }
        for entry in entries {
            if let card = cards[entry.id] { cardsLayer.bringSubviewToFront(card) }
        }
    }

    /// The next card of the row lies over the page's card. It comes to the front while it still stands beside the page,
    /// so nothing changes places at the end.
    private func bringNextCardForward() {
        guard let next = zoomCards[zoomIndex + 1] else { return }
        zoomLayer.bringSubviewToFront(next.copy)
        guard !showsNeighbors else { return }
        UIView.performWithoutAnimation {
            next.copy.frame = next.source.frame
            next.copy.alpha = 0
            next.copy.layoutIfNeeded()
        }
        UIView.animate(withDuration: 0.06, delay: 0, options: [.allowUserInteraction]) { next.copy.alpha = 1 }
    }

    /// A neighbor beside the page is not also among the cards behind it. The page under the fingers is on top of
    /// all, so the row's next card, which lies over it at rest, stands aside.
    private func makeRoom(neighbors: CGFloat) {
        for (index, pair) in zoomCards where index != zoomIndex { pair.source.alpha = 1 - neighbors }
        guard !isGrid, let page = zoomCards[zoomIndex]?.copy,
              let next = zoomCards[zoomIndex + 1]?.source else { return }
        let frame = cardFrame(index: zoomIndex + 1, position: position)
        next.center.x = frame.midX + max(0, page.frame.maxX + 8 - frame.minX)
    }

    private func fadeOut(_ card: Card, removes: Bool = true) {
        card.isAccessibilityElement = false
        UIView.animate(
            withDuration: 0.2,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseOut],
        ) {
            card.alpha = 0
            if !UIAccessibility.isReduceMotionEnabled { card.transform = CGAffineTransform(scaleX: 0.8, y: 0.8) }
        } completion: { _ in
            if removes { card.removeFromSuperview() }
        }
    }

    private func dragOrigin(_ pan: UIPanGestureRecognizer) -> CGPoint {
        let point = pan.location(in: self)
        let delta = pan.translation(in: self)
        return CGPoint(x: point.x - delta.x, y: point.y - delta.y)
    }

    private func gridOffset(revealing index: Int) -> CGFloat {
        let tile = grid.frame(at: index)
        let top = pageInsets.top + 29
        let bottom = bounds.height - 96 - pageInsets.bottom
        let center = min(bottom - tile.height / 2, max(top + tile.height / 2, gridFocusY ?? bottom))
        return min(max(0, tile.midY - center), grid.contentHeight - bounds.height)
    }

    private func rowFrame(index: Int, position: CGFloat, recession: CGFloat = 0) -> CGRect {
        let size = cardSize
        let offset = CGFloat(index) - position
        let width = bounds.width
        // At either end of the row the focused card sits in the middle; between
        // the ends it moves right to show the older card behind it.
        let lastIndex = CGFloat(max(entries.count - 1, 0))
        let between = min(max(position, 0), 1) * min(max(lastIndex - position, 0), 1)
        let centeredX = (width - size.width) / 2
        let focusedX = centeredX + (width * 0.211 - centeredX) * between
        // The older cards bunch up toward the left edge, closer still at the row's end. A card in the middle goes on
        // along the same curve when a newer one on its way up draws it forward.
        let k: CGFloat = 1.16
        let spread = width * Self.backwardStep * (0.76 + 0.24 * between) / (1 - exp(-k))
        var x = focusedX - spread * (1 - exp(k * (min(offset, 0) - recession)))
        if offset > 0 {
            x += offset * width * Self.forwardStep
                // The newest card leaves more of the one before it in view.
                + (index == entries.count - 1 ? min(offset, 1) * between * width * Self.newestExtraStep : 0)
        }
        let y = (bounds.height - size.height) / 2 + bounds.height * 0.0157
        let frame = CGRect(x: x, y: y, width: size.width, height: size.height)
        // Older cards recede a little into the stack: their left edges keep
        // their places in the row, their middles stay level.
        let shrink = Self.olderCardScale(back: Self.depth(back: -offset, recession: recession))
        return CGRect(
            x: frame.minX, y: frame.minY + frame.height * (1 - shrink) / 2,
            width: frame.width * shrink, height: frame.height * shrink,
        )
    }

    private func nearestIndex(to point: CGPoint) -> Int? {
        if let hit = entryIndex(at: point) { return hit }
        func distance(_ index: Int) -> CGFloat {
            let frame = cardFrame(index: index, position: position)
            return hypot(frame.midX - point.x, frame.midY - point.y)
        }
        return entries.indices.min { distance($0) < distance($1) }
    }

    private func applyCrop(_ card: Card) {
        card.crop = Card.Crop(
            left: pageInsets.left, right: pageInsets.right, top: pageInsets.top,
            screenWidth: bounds.width, screenHeight: bounds.height,
            restingWidth: isGrid ? grid.cardSize.width : cardSize.width,
        )
    }

    /// Slides the row to the card's place on an exponential ease-out, the way a
    /// scroll view decelerates onto a page: it leaves at once at a speed set by
    /// the distance, whatever the finger was doing, and covers 30 percent of
    /// what is left every 33 ms.
    private func startSettle(from start: CGFloat, to target: CGFloat) {
        stopSettle()
        settle = (start, target, CACurrentMediaTime())
        let link = CADisplayLink(target: self, selector: #selector(settleStep))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        settleLink = link
    }

    private func stopSettle() {
        settleLink?.invalidate()
        settleLink = nil
        settle = nil
    }

    @objc private func settleStep() {
        guard let settle else { return }
        let t = CGFloat(CACurrentMediaTime() - settle.began)
        let x = settle.target + (settle.start - settle.target) * exp(-Self.settleRate * t)
        if abs(x - settle.target) < 0.5 {
            scroller.contentOffset.x = settle.target
            stopSettle()
        } else {
            scroller.contentOffset.x = x
        }
    }

    private func clampedPosition(_ value: CGFloat) -> CGFloat {
        min(max(value, 0), CGFloat(max(entries.count - 1, 0)))
    }

    /// The topmost card under a point: newer cards cover older ones.
    private func entryIndex(at point: CGPoint) -> Int? {
        for index in entries.indices.reversed() {
            let frame = cardFrame(index: index, position: position)
            let hit = CGRect(
                x: frame.minX,
                y: frame.minY - 36,
                width: frame.width,
                height: frame.height + 36,
            )
            if hit.contains(point) { return index }
        }
        return nil
    }

    @objc private func tapped(_ gesture: UITapGestureRecognizer) {
        guard let index = entryIndex(at: gesture.location(in: self)) else {
            onDismiss?()
            return
        }
        let frame = cardFrame(index: index, position: position)
        if isGrid, CGRect(x: frame.maxX - 44, y: frame.minY, width: 44, height: 44)
            .contains(gesture.location(in: self))
        {
            closeGridTab(entries[index].id)
        } else {
            onOpen?(entries[index].id)
        }
    }

    private func closeGridTab(_ id: String, swipeVelocity: CGFloat? = nil) {
        guard isGrid, !holdsCards, let card = cards.removeValue(forKey: id) else { return }
        // Keep the old view alive while the surviving cards move into their new cells.
        entries.removeAll { $0.id == id }
        let last = entries.isEmpty
        if last { closingID = id }
        let reduce = UIAccessibility.isReduceMotionEnabled
        let duration = reduce ? 0.15 : 0.28
        card.isAccessibilityElement = false
        if !last {
            UIView.browserSpring(
                springDuration: reduce ? 0 : 0.34,
                bounce: 0,
                initialSpringVelocity: 0,
                delay: 0,
                options: [.allowUserInteraction, .beginFromCurrentState],
            ) {
                self.position = self.clampedPosition(self.position)
                self.setNeedsLayout()
                self.layoutIfNeeded()
            }
        }
        let distance = max(0, card.frame.maxX + 32)
        let speed = max(0, -(swipeVelocity ?? 0))
        let flight = swipeVelocity == nil || reduce ? duration : min(duration, max(0.12, distance / max(speed, 1)))
        UIView.animate(withDuration: flight, delay: 0, options: [.allowUserInteraction, .curveEaseOut]) {
            card.alpha = 0
            guard !reduce else { return }
            if swipeVelocity != nil {
                card.center.x -= distance
            } else {
                card.transform = CGAffineTransform(scaleX: 0.8, y: 0.8)
            }
        } completion: { [weak self, onClose] _ in
            card.removeFromSuperview()
            guard last else { return }
            self?.closingID = nil
            // Closing the last tab tears down the whole selector.
            onClose?(id)
        }
        if !last { onClose?(id) }
    }

    private func dragGridCard(_ card: Card, id: String, gesture: UIPanGestureRecognizer, frame: CGRect) {
        let dx = gesture.translation(in: self).x
        let velocity = gesture.velocity(in: self).x
        if gesture.state == .began || gesture.state == .changed {
            if gesture.state == .began, !UIAccessibility.isReduceMotionEnabled {
                UIView.animate(
                    withDuration: 0.13,
                    delay: 0,
                    options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseOut],
                ) {
                    card.transform = CGAffineTransform(scaleX: 1.09, y: 1.09)
                }
            }
            card.center.x = frame.midX + Self.gridSwipeOffset(translation: dx)
            return
        }
        if gesture.state == .ended, Self.commitsGridSwipe(translation: dx, velocity: velocity, width: frame.width) {
            closeGridTab(id, swipeVelocity: velocity)
        } else {
            UIView.browserSpring(
                springDuration: 0.42,
                bounce: 0,
                initialSpringVelocity: 0,
                delay: 0,
                options: [.allowUserInteraction, .beginFromCurrentState],
            ) {
                card.center.x = frame.midX
                card.transform = .identity
            } completion: { [weak self] _ in
                if self?.liftedCard !== card { card.layer.zPosition = 0 }
            }
        }
    }

    @objc private func lifted(_ gesture: UIPanGestureRecognizer) {
        if gesture.state == .began {
            guard let index = entryIndex(at: dragOrigin(gesture)), let card = cards[entries[index].id] else { return }
            liftedCard = card
            liftedID = entries[index].id
            if isGrid { card.layer.zPosition = 1 }
        }
        defer {
            if gesture.state != .began, gesture.state != .changed {
                liftedCard = nil
                liftedID = nil
            }
        }
        guard let card = liftedCard, let id = liftedID, let frame = cardFrame(for: id) else { return }
        if isGrid {
            dragGridCard(card, id: id, gesture: gesture, frame: frame)
            return
        }
        switch gesture.state {
        case .changed:
            let translation = gesture.translation(in: self).y
            let y = Self.liftedOffset(translation: translation)
            card.center = CGPoint(x: frame.midX, y: frame.midY + y)
            recede(behind: id, offset: y)
        case .cancelled, .ended, .failed:
            let translation = gesture.translation(in: self).y
            let velocity = gesture.velocity(in: self).y
            if gesture.state == .ended, velocity < -500 || translation < -frame.height * 0.3 {
                close(card: card, id: id, velocity: velocity)
            } else {
                // It goes back carrying the speed it had under the finger.
                let speed = translation < 0
                    ? velocity
                    : velocity * 5 / sqrt(max(translation, 1))
                let distance = frame.midY - card.center.y
                pulled = nil
                UIView.browserSpring(
                    springDuration: 0.29, bounce: 0.1,
                    initialSpringVelocity: abs(distance) > 0.5 ? speed / distance : 0, delay: 0,
                    options: [.allowUserInteraction, .beginFromCurrentState],
                ) {
                    card.center = CGPoint(x: frame.midX, y: frame.midY)
                    self.layoutCards()
                    self.cardsLayer.layoutIfNeeded()
                }
            }
        default: break
        }
    }

    private func close(card: Card, id: String, velocity: CGFloat) {
        card.isDetached = true
        // It leaves in its place among the cards: under the newer ones, over
        // the older ones closing the gap.
        // The card carries on with the flick's speed, speeds up and slows down
        // again as it goes off the top.
        let target = -card.bounds.height / 2 - 90
        let distance = card.center.y - target
        UIView.browserSpring(
            springDuration: Self.closeDuration, bounce: 0, initialSpringVelocity: distance > 0
                ? -velocity / distance
                : 0,
            delay: 0, options: [.allowUserInteraction],
        ) {
            card.center.y = target
        } completion: { _ in
            card.removeFromSuperview()
        }
        cards.removeValue(forKey: id)
        guard let index = entries.firstIndex(where: { $0.id == id }) else { return }
        entries.remove(at: index)
        // The older cards move right to fill the gap while the card is still
        // leaving, and the one before it takes the middle; with no older card
        // the newer one slides in instead.
        let newPosition = clampedPosition(position > CGFloat(index) - 0.5 ? position - 1 : position)
        let step = bounds.width * Self.scrollStep
        pulled = nil
        UIView.browserSpring(
            springDuration: Self.closeDuration, bounce: 0, initialSpringVelocity: 0, delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            self.position = newPosition
            self.layoutCards()
            self.cardsLayer.layoutIfNeeded()
        }
        scroller.contentSize.width = bounds.width + step * CGFloat(max(entries.count - 1, 0))
        scroller.contentOffset.x = newPosition * step
        // Closing the tab is heavy; it waits for the next pass so the flight
        // above starts on the next frame.
        DispatchQueue.main.async { [weak self] in self?.onClose?(id) }
    }
}

// MARK: BrowserMobileTabSwitcherView.Card

extension BrowserMobileTabSwitcherView {
    /// The site's icon and title sit above each preview.
    final class Card: UIView {
        /// What of the page's width the picture leaves out at each side,
        /// fully once the card is at rest and none while it fills the screen.
        struct Crop: Equatable {
            var left: CGFloat = 0
            var right: CGFloat = 0
            var top: CGFloat = 0
            var screenWidth: CGFloat = 0
            var screenHeight: CGFloat = 0
            var restingWidth: CGFloat = 0
        }

        // MARK: Private

        /// The icon's distance from the card's left edge.
        private static let headerInset: CGFloat = 18
        private static let shadowOpacity: Float = 0.22
        private static let closeGlyph = UIImage(
            systemName: "xmark.circle.fill",
            withConfiguration: UIImage.SymbolConfiguration(
                paletteColors: [.white, UIColor.black.withAlphaComponent(0.66)],
            ),
        )

        private static let pinGlyph = UIImage(
            systemName: "pin.circle.fill",
            withConfiguration: UIImage.SymbolConfiguration(
                paletteColors: [.white, UIColor.black.withAlphaComponent(0.66)],
            ),
        )

        private static let blurredCloseGlyph = blurred(closeGlyph)
        private static let blurredPinGlyph = blurred(pinGlyph)

        /// A screen reader cannot drag a tile, so it moves one by these.
        override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
            get {
                var actions = [UIAccessibilityCustomAction(name: String(mobile: "Close Tab")) { [weak self] _ in
                    self?.closeTab?()
                    return self != nil
                }]
                for (name, step) in [(String(mobile: "Move Left"), -1), (String(mobile: "Move Right"), 1)]
                    where canMove?(step) == true
                {
                    actions.append(UIAccessibilityCustomAction(name: name) { [weak self] _ in
                        self?.moveTab?(step)
                        return self != nil
                    })
                }
                return actions
            }
            set {}
        }

        // MARK: Internal

        var isDetached = false

        var picture: UIImage? {
            didSet { updatePicture() }
        }

        var crop = Crop() {
            didSet {
                if crop != oldValue { setNeedsLayout() }
            }
        }

        var livePicture: UIView? {
            didSet {
                oldValue?.removeFromSuperview()
                if let livePicture {
                    clip.insertSubview(livePicture, aboveSubview: imageView)
                }
                updatePicture()
                setNeedsLayout()
            }
        }

        var titleAlpha: CGFloat = 1 {
            didSet {
                header.alpha = titleAlpha
                cornerAlpha = gridShare * titleAlpha
            }
        }

        /// The title's alpha within the header; the icon stays.
        var nameAlpha: CGFloat = 1 {
            didSet { titleLabel.alpha = nameAlpha }
        }

        /// How far right of this card the next one starts, if there is one.
        var titleRoom: CGFloat? {
            didSet {
                if titleRoom != oldValue {
                    setNeedsLayout()
                }
            }
        }

        /// How much darker an older card is than the one in the middle.
        var depthDim: CGFloat = 0 {
            didSet { dim.alpha = depthDim }
        }

        var openTab: (() -> Void)?
        var closeTab: (() -> Void)?
        /// Whether the tab may go so many places on, and what takes it there.
        var canMove: ((Int) -> Bool)?
        var moveTab: ((Int) -> Void)?

        var gridShare: CGFloat = 0 {
            didSet {
                guard gridShare != oldValue else { return }
                cornerAlpha = gridShare * titleAlpha
                stackPin.alpha = 1 - gridShare
                clip.layer.cornerRadius = BrowserMobileTabSwitcherView.cornerRadius * (1 - gridShare) + 16 * gridShare
                setNeedsLayout()
            }
        }

        /// The alpha of the close cross and the pin in the picture's corners.
        fileprivate var cornerAlpha: CGFloat = 0 {
            didSet {
                closeIcon.alpha = cornerAlpha
                pinIcon.alpha = entry?.isPinned == true ? cornerAlpha : 0
            }
        }

        fileprivate let clip = UIView()

        private let closeIcon = UIImageView(image: Card.closeGlyph)
        private let pinIcon = UIImageView(image: Card.pinGlyph)

        /// White for a card without a picture. The clip itself stays clear: a
        /// white clip shows as a hairline along the picture's edge when it
        /// sits between pixels.
        private let blank = UIView()
        private let dim = UIView()
        private let imageView = UIImageView()
        private let placeholderIcon = UIImageView()
        private let header = UIView()
        private let icon = UIImageView()
        private let privateGlyph = UIImageView(image: UIImage(
            systemName: "eyes", withConfiguration: UIImage.SymbolConfiguration(pointSize: 13, weight: .medium),
        ))

        /// The pin beside the title in the card stack, which has no corner symbols.
        private let stackPin = UIImageView(image: UIImage(
            systemName: "pin.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: 11, weight: .medium),
        ))

        private let titleLabel = UILabel()
        private var entry: Entry?

        var showsClose: Bool { gridShare == 1 }

        override init(frame: CGRect) {
            super.init(frame: frame)
            // A faint, tight shadow: a few levels darker than the backdrop
            // close to the card, gone 10 points out.
            layer.shadowColor = UIColor.black.cgColor
            layer.shadowOpacity = Self.shadowOpacity
            layer.shadowRadius = 7
            layer.shadowOffset = CGSize(width: 0, height: 1)
            clip.layer.cornerRadius = BrowserMobileTabSwitcherView.cornerRadius
            clip.layer.cornerCurve = .continuous
            clip.clipsToBounds = true
            addSubview(clip)
            blank.backgroundColor = .white
            blank.isUserInteractionEnabled = false
            clip.addSubview(blank)
            imageView.contentMode = .scaleToFill
            clip.addSubview(imageView)
            placeholderIcon.contentMode = .scaleAspectFit
            placeholderIcon.tintColor = .secondaryLabel
            clip.addSubview(placeholderIcon)
            dim.backgroundColor = .black
            dim.alpha = 0
            dim.isUserInteractionEnabled = false
            clip.addSubview(dim)
            icon.contentMode = .scaleAspectFit
            icon.layer.cornerRadius = 4
            icon.layer.cornerCurve = .continuous
            icon.clipsToBounds = true
            titleLabel.font = .systemFont(ofSize: 12, weight: .medium)
            titleLabel.textColor = .white
            privateGlyph.tintColor = UIColor(white: 1, alpha: 0.75)
            privateGlyph.contentMode = .center
            privateGlyph.isHidden = true
            stackPin.tintColor = UIColor(white: 1, alpha: 0.75)
            stackPin.contentMode = .center
            stackPin.isHidden = true
            for corner in [closeIcon, pinIcon] {
                corner.alpha = 0
                corner.contentMode = .scaleAspectFit
                clip.addSubview(corner)
            }
            header.addSubview(icon)
            header.addSubview(privateGlyph)
            header.addSubview(stackPin)
            header.addSubview(titleLabel)
            addSubview(header)
            isAccessibilityElement = true
            accessibilityTraits = .button
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        override func accessibilityActivate() -> Bool {
            guard let openTab else { return false }
            openTab()
            return true
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            clip.frame = bounds
            dim.frame = clip.bounds
            layer.shadowPath = UIBezierPath(
                roundedRect: bounds, cornerRadius: clip.layer.cornerRadius,
            ).cgPath
            layoutPicture()
            let textWidth = titleLabel.intrinsicContentSize.width + (privateGlyph.isHidden ? 26 : 50)
            let inset = Self.headerInset * (1 - gridShare) + max(4, (bounds.width - textWidth) / 2) * gridShare
            header.frame = CGRect(
                x: inset,
                y: -29,
                width: max(0, bounds.width - inset),
                height: 20,
            )
            closeIcon.frame = CGRect(x: bounds.width - 34, y: 7, width: 27, height: 27)
            // Its frame means nothing while it grows or shrinks.
            pinIcon.bounds.size = CGSize(width: 27, height: 27)
            pinIcon.center = CGPoint(x: 20.5, y: 20.5)
            icon.frame = CGRect(x: 0, y: 0, width: 20, height: 20)
            // A private tab's eyes and, in the stack, a pinned tab's pin sit
            // between the icon and the title.
            let pinX: CGFloat = privateGlyph.isHidden ? 26 : 26 + 24
            let titleX = pinX + (stackPin.isHidden ? 0 : 17 * (1 - gridShare))
            privateGlyph.frame = CGRect(x: 26, y: 0, width: 20, height: 20)
            stackPin.frame = CGRect(x: pinX - 2, y: 0, width: 16, height: 20)
            var titleWidth = header.bounds.width - titleX - (10 - 6 * gridShare)
            if let titleRoom {
                // 4 points short of the next card's icon.
                titleWidth = min(titleWidth, titleRoom - titleX - 4)
            }
            titleLabel.frame = CGRect(x: titleX, y: -2, width: max(titleWidth, 0), height: 24)
            placeholderIcon.frame = CGRect(x: bounds.midX - 24, y: bounds.height * 0.32, width: 48, height: 48)
        }

        /// Blur just the symbol, leaving the page sharp. Render once with room
        /// for the blur to extend past the circle.
        private static func blurred(_ glyph: UIImage?) -> UIImage? {
            let format = UIGraphicsImageRendererFormat()
            format.scale = 2
            let size = CGSize(width: 55, height: 55)
            let image = UIGraphicsImageRenderer(size: size, format: format).image { _ in
                glyph?.draw(in: CGRect(x: 14, y: 14, width: 27, height: 27))
            }
            guard let source = CIImage(image: image) else { return glyph }
            let blurred = source.applyingGaussianBlur(sigma: 5 * image.scale).cropped(to: source.extent)
            return UIImage(ciImage: blurred, scale: image.scale, orientation: .up)
        }

        /// Shows or hides the card's shadow; inside an animation, it fades
        /// over the animation's duration. The stack's pictures have none, so
        /// a card flying to or from the stack loses or gains it on the way.
        func setShadowShown(_ shown: Bool) {
            let opacity: Float = shown ? Self.shadowOpacity : 0
            let duration = UIView.inheritedAnimationDuration
            if duration > 0 {
                let fade = CABasicAnimation(keyPath: "shadowOpacity")
                fade.fromValue = layer.presentation()?.shadowOpacity ?? layer.shadowOpacity
                fade.toValue = opacity
                fade.duration = duration
                fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
                layer.add(fade, forKey: "shadowFade")
            }
            layer.shadowOpacity = opacity
        }

        func show(_ entry: Entry) {
            let isPinChanged = self.entry.map { $0.id == entry.id && $0.isPinned != entry.isPinned } ?? false
            self.entry = entry
            let title = entry.title.isEmpty
                ? BrowserMobileFavicons.host(forPage: entry.urlString) ?? String(mobile: "New Tab")
                : entry.title
            titleLabel.text = title
            privateGlyph.isHidden = !entry.isPrivate
            accessibilityLabel = entry.isPrivate
                ? String(mobile: "\(title), Incognito")
                : title
            showPin(entry.isPinned, animated: isPinChanged)
            stackPin.isHidden = !entry.isPinned
            accessibilityValue = entry.isPinned ? String(mobile: "Pinned") : nil
            accessibilityIdentifier = "browser.tabCard." + entry.id
            setNeedsLayout()
            reloadIcon()
        }

        func previewCopy(movingLivePicture: Bool = false, blursCorners: Bool = true) -> Card {
            let copy = Card()
            if let entry { copy.show(entry) }
            // The caption stays in the grid. The close glyph travels with the
            // preview, except during a page zoom which animates it separately.
            copy.header.isHidden = true
            if !movingLivePicture {
                copy.gridShare = gridShare
            }
            if !movingLivePicture, blursCorners {
                copy.closeIcon.image = Self.blurredCloseGlyph
                copy.pinIcon.image = Self.blurredPinGlyph
                copy.closeIcon.contentMode = .center
                copy.pinIcon.contentMode = .center
            }
            copy.crop = crop
            copy.picture = picture
            if let livePicture {
                // A fresh page snapshot may not have rendered yet. The zoom
                // borrows it directly, while the context menu needs a copy.
                if movingLivePicture {
                    self.livePicture = nil
                    copy.livePicture = livePicture
                } else {
                    copy.livePicture = livePicture.snapshotView(afterScreenUpdates: false)
                }
            }
            return copy
        }

        func setZoomCorner(progress: CGFloat, grid: Bool) {
            clip.layer.cornerRadius = min(1, progress * 6) * (grid ? 16 : BrowserMobileTabSwitcherView.cornerRadius)
        }

        func reloadIcon() {
            let image = BrowserMobileChatThread.id(in: entry?.urlString ?? "") == nil
                ? BrowserMobileFavicons.shared.iconOnDark(forPage: entry?.urlString)
                : UIImage(systemName: "bubble.left.and.bubble.right.fill")?.withTintColor(
                    .white,
                    renderingMode: .alwaysOriginal,
                )
            // A site without an icon gets a faint square in its place.
            icon.image = image
            icon.backgroundColor = image == nil ? UIColor(white: 1, alpha: 0.15) : .clear
            placeholderIcon.image = image
                ?? UIImage(systemName: BrowserMobileOpenedFiles.name(of: entry?.urlString) == nil ? "globe" : "doc")
        }

        fileprivate func setPreviewHidden(_ hidden: Bool) {
            clip.isHidden = hidden
            setShadowShown(!hidden)
        }

        /// The pin grows in and shrinks away.
        private func showPin(_ isPinned: Bool, animated: Bool) {
            let small = CGAffineTransform(scaleX: 0.3, y: 0.3)
            guard animated, !UIAccessibility.isReduceMotionEnabled else {
                pinIcon.transform = isPinned ? .identity : small
                pinIcon.alpha = isPinned ? cornerAlpha : 0
                return
            }
            UIView.browserSpring(
                springDuration: 0.3, options: [.allowUserInteraction, .beginFromCurrentState],
            ) {
                self.pinIcon.transform = isPinned ? .identity : small
                self.pinIcon.alpha = isPinned ? self.cornerAlpha : 0
            }
        }

        private func updatePicture() {
            imageView.image = picture
            imageView.isHidden = livePicture != nil || picture == nil
            placeholderIcon.isHidden = livePicture != nil || picture != nil
            layoutPicture()
        }

        /// Pictures fill the card's width from the top. A card taller than the
        /// page, such as one in the tab stack's shape over a landscape page,
        /// shows the page's top at the card's height and loses its sides
        /// evenly, so no white shows below the picture. A picture taken before
        /// the screen turned shows the page's start instead: its middle may be bare.
        private func layoutPicture() {
            // The share of the side insets cut off grows as the card shrinks
            // from the screen's width to its resting width.
            let range = crop.screenWidth - crop.restingWidth
            let cut = range > 0 ? min(max((crop.screenWidth - bounds.width) / range, 0), 1) : 1
            let left = crop.left * cut
            let right = crop.right * cut
            let top = crop.top * cut
            blank.frame = bounds
            blank.isHidden = livePicture != nil || picture != nil
            if let livePicture {
                let page = livePicture.bounds.size
                let (scale, x) = fill(visibleWidth: page.width - left - right, height: page.height - top)
                livePicture.transform = CGAffineTransform(scaleX: scale, y: scale)
                livePicture.center = CGPoint(
                    x: x + (page.width / 2 - left) * scale, y: (page.height / 2 - top) * scale,
                )
            } else if let picture, picture.size.width > 0 {
                let pageWidth = crop.screenWidth > 0 ? crop.screenWidth : bounds.width
                let pageHeight = pageWidth * picture.size.height / picture.size.width
                let isTurned = (picture.size.width > picture.size.height) != (crop.screenWidth > crop.screenHeight)
                // The bars were elsewhere when it was taken: nothing is cut off.
                let (left, right, top) = isTurned ? (0, 0, 0) : (left, right, top)
                let (scale, middle) = fill(visibleWidth: pageWidth - left - right, height: pageHeight - top)
                let x = isTurned ? 0 : middle
                imageView.frame = CGRect(
                    x: x - left * scale, y: -top * scale, width: pageWidth * scale, height: pageHeight * scale,
                )
            }
        }

        /// The scale that covers the card with a page part `visibleWidth` by
        /// `height` points, and how far left of the card's edge that part
        /// starts when its sides are cut off.
        private func fill(visibleWidth: CGFloat, height: CGFloat) -> (scale: CGFloat, x: CGFloat) {
            let width = max(visibleWidth, 1)
            let scale = max(bounds.width / width, bounds.height / max(height, 1))
            return (scale, (bounds.width - width * scale) / 2)
        }
    }
}

// MARK: A tile under the finger

/// A held tile opens its menu; the finger that goes on from there takes the
/// tile along, and the others make room for it. The system's own drag will not
/// do: out of an open menu it hangs the tile by the middle of its top, and a
/// finger that goes down only closes the menu.
extension BrowserMobileTabSwitcherView {
    fileprivate struct TileMove {
        let id: String
        let order: [Entry]
        let wasPinned: Bool
        /// What the finger carries.
        let picture: Card
        /// Where the picture started: in the menu, or in the tile's own place.
        var start = CGRect.zero
        let began = CACurrentMediaTime()
        /// The view of the menu the finger came out of.
        var menu: UIView?
        var center: CGPoint
    }

    /// Keeps the finger's touch and recognizes nothing. An open menu cancels every gesture of the view and the window,
    /// while the touch itself goes on telling where the finger is and when it leaves.
    fileprivate final class Finger: UIGestureRecognizer {
        private(set) var touch: UITouch?
        /// The finger has stayed where it went down, in the view's own points.
        var onHold: ((CGPoint) -> Void)?

        private var wait: DispatchWorkItem?

        init() {
            super.init(target: nil, action: nil)
            cancelsTouchesInView = false
            delaysTouchesEnded = false
        }

        override func touchesBegan(_ touches: Set<UITouch>, with _: UIEvent) {
            wait?.cancel()
            touch = touch?.isDown == true || touches.count > 1 ? nil : touches.first
            guard let touch, let view = view?.superview else { return }
            let start = touch.location(in: view)
            let wait = DispatchWorkItem { [weak self] in
                guard let self, self.touch === touch, touch.isDown else { return }
                let point = touch.location(in: view)
                if hypot(point.x - start.x, point.y - start.y) <= 10 { onHold?(point) }
            }
            self.wait = wait
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5, execute: wait)
        }

        override func touchesEnded(_: Set<UITouch>, with _: UIEvent) { state = .failed }

        override func touchesCancelled(_: Set<UITouch>, with _: UIEvent) { state = .failed }
    }

    /// How much larger the tile is under the finger.
    private static let carriedScale: CGFloat = 1.05

    /// Whether a moved tab is pinned at a place, with so many other pinned tabs before the rest. Right after them it
    /// may be either: pinned if it was, or came there from among them.
    static func isPinned(at place: Int, pins: Int, wasPinned: Bool, isPinned: Bool) -> Bool {
        place == pins ? wasPinned || isPinned : place < pins
    }

    /// The places among the tabs of its kind, pinned or not, which a screen reader takes it through.
    private func places(of id: String) -> Range<Int> {
        guard let entry = entries.first(where: { $0.id == id }),
              let first = entries.firstIndex(where: { $0.isPinned == entry.isPinned }),
              let last = entries.lastIndex(where: { $0.isPinned == entry.isPinned }) else { return 0..<0 }
        return first..<last + 1
    }

    private func place(of id: String, movedBy step: Int) -> Int? {
        guard isGrid, !holdsCards, !isMovingTile, let index = entries.firstIndex(where: { $0.id == id }),
              places(of: id).contains(index + step) else { return nil }
        return index + step
    }

    private func move(_ id: String, by step: Int) {
        guard let index = place(of: id, movedBy: step) else { return }
        var moved = entries
        moved.insert(moved.remove(at: moved.firstIndex { $0.id == id } ?? index), at: index)
        onMove?(id, next(after: index, in: moved), moved[index].isPinned)
    }

    /// The tab that comes after the one at `index`, if it is of its kind, pinned or not.
    private func next(after index: Int, in entries: [Entry]) -> String? {
        guard entries.indices.contains(index + 1), entries[index + 1].isPinned == entries[index].isPinned
        else { return nil }
        return entries[index + 1].id
    }

    /// The finger has stayed on a tile, whose menu is open or about to, and may go on with the tile.
    private func hold(_ id: String) {
        guard isGrid, !holdsCards, heldTile == nil, entries.count > 1, let touch = finger.touch, touch.isDown,
              let frame = cardFrame(for: id) else { return }
        let point = touch.location(in: self)
        heldTile = (id, point, CGSize(width: frame.midX - point.x, height: frame.midY - point.y))
        var last = CACurrentMediaTime()
        let link = BrowserFrameLink(view: self) { [weak self] _ in
            let now = CACurrentMediaTime()
            self?.followFinger(seconds: min(now - last, 0.05))
            last = now
        }
        tileLink = link
        link.isEnabled = true
    }

    private func followFinger(seconds: CFTimeInterval) {
        guard let heldTile, let touch = finger.touch, touch.isDown else {
            return endTileMove(isDropped: finger.touch?.phase == .ended)
        }
        // The touch is over when its view leaves the window, and never says so.
        if tileMove?.menu != nil, touch.window == nil { return endTileMove(isDropped: true) }
        let point = touch.location(in: self)
        if !isMovingTile {
            guard hypot(point.x - heldTile.point.x, point.y - heldTile.point.y) > 10 else { return }
            // A menu that opens takes the finger a moment later.
            if isMenuOpen, touch.view?.isDescendant(of: self) != false { return }
            takeUp(heldTile.id)
        }
        follow(point)
        makeRoomForTile()
        scrollUnderTile(seconds: seconds)
    }

    private func takeUp(_ id: String) {
        guard let card = cards[id], let entry = entries.first(where: { $0.id == id }), let frame = cardFrame(for: id)
        else { return }
        onTake?()
        stopSettle()
        replaceLivePicture(for: id)
        let center = CGPoint(x: frame.midX, y: frame.midY)
        let picture = card.previewCopy(blursCorners: false)
        picture.isUserInteractionEnabled = false
        picture.isAccessibilityElement = false
        picture.bounds.size = card.bounds.size
        tileMove = TileMove(
            id: id, order: entries, wasPinned: entry.isPinned, picture: picture, center: center,
        )
        var start = frame
        if isMenuOpen, let menu = finger.touch?.view, !isDescendant(of: menu) {
            // The menu shows an image of its preview, and the preview itself is off the screen.
            if let size = menuPreview?.bounds.size, let shown = menu.descendant(sizedAbout: size) {
                start = shown.convert(shown.bounds, to: self)
            }
            // The finger is the menu's, and closed, the menu would take it along. It goes out of sight and closes when
            // the finger lets go.
            tileMove?.menu = menu
            isMenuLeft = true
            menu.disableGestures()
            UIView.animate(withDuration: 0.16) { menu.alpha = 0 }
        } else {
            // The menu that was about to open and the scroll lose the finger.
            scroller.removeInteraction(gridMenu)
            scroller.addInteraction(gridMenu)
            for pan in [scroller.panGestureRecognizer, liftGesture] {
                pan?.isEnabled = false
                pan?.isEnabled = true
            }
        }
        tileMove?.start = start
        // Over the menu as it fades, and over the bar, which covers the last row: a tile goes there too.
        (window ?? self).addSubview(picture)
        card.alpha = 0
    }

    /// The tile comes under the finger on a critically damped 0.34 s spring. There it stays by the point it was taken
    /// at.
    private func follow(_ point: CGPoint) {
        guard let heldTile, let move = tileMove, let card = cards[move.id] else { return }
        let center = CGPoint(x: point.x + heldTile.grip.width, y: point.y + heldTile.grip.height)
        tileMove?.center = center
        let time = (CACurrentMediaTime() - move.began) * 2 * .pi / 0.34
        let rest = UIAccessibility.isReduceMotionEnabled ? 0 : (1 + time) * exp(-time)
        let scale = 1 + (Self.carriedScale - 1) * (1 - rest)
        let picture = move.picture
        picture.transform = CGAffineTransform(scaleX: scale, y: scale)
        picture.bounds.size = CGSize(
            width: card.bounds.width + (move.start.width - card.bounds.width) * rest,
            height: card.bounds.height + (move.start.height - card.bounds.height) * rest,
        )
        picture.center = convert(
            CGPoint(
                x: center.x + (move.start.midX - center.x) * rest, y: center.y + (move.start.midY - center.y) * rest,
            ),
            to: picture.superview,
        )
    }

    private func endTileMove(isDropped: Bool) {
        tileLink?.isEnabled = false
        tileLink = nil
        heldTile = nil
        guard let move = tileMove else { return }
        if !isDropped { putTileBack() }
        tileMove = nil
        if let menu = move.menu {
            menu.isHidden = true
            gridMenu.dismissMenu()
        }
        orderCards()
        land(move)
        if isDropped, let index = entries.firstIndex(where: { $0.id == move.id }) {
            onMove?(move.id, next(after: index, in: entries), entries[index].isPinned)
        }
        onMoveEnd?()
    }

    /// The carried tile goes to its place, over the others, and the card shows there again.
    private func land(_ move: TileMove) {
        let picture = move.picture
        let arrive = { [weak self] in
            guard let self else { return picture.removeFromSuperview() }
            // Until the menu has closed the card in its place is empty.
            afterMenu { [weak self] in
                picture.removeFromSuperview()
                guard let self, tileMove?.id != move.id else { return }
                cards[move.id]?.setPreviewHidden(false)
            }
        }
        guard window != nil, let index = entries.firstIndex(where: { $0.id == move.id }) else {
            cards[move.id]?.alpha = 1
            return arrive()
        }
        let frame = grid.frame(at: index)
        // The title shows as the tile comes down, the page once it is there.
        let card = cards[move.id]
        card?.setPreviewHidden(true)
        picture.center = cardsLayer.convert(picture.center, from: picture.superview)
        cardsLayer.addSubview(picture)
        UIView.browserSpring(
            springDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.34, options: [.allowUserInteraction],
        ) {
            card?.alpha = 1
            picture.transform = .identity
            picture.bounds.size = frame.size
            picture.layoutIfNeeded()
            picture.center = CGPoint(x: frame.midX, y: frame.midY)
        } completion: { _ in arrive() }
    }

    /// A tile that was not dropped goes back where it was.
    private func putTileBack() {
        guard let move = tileMove, entries != move.order else { return }
        showPin(move.wasPinned)
        arrange(move.order)
    }

    /// The tile under the finger and the card that waits in its place get the pin or lose it.
    private func showPin(_ isPinned: Bool) {
        guard let move = tileMove, var entry = entries.first(where: { $0.id == move.id }), entry.isPinned != isPinned
        else { return }
        entry.isPinned = isPinned
        cards[move.id]?.show(entry)
        move.picture.show(entry)
        move.picture.layoutIfNeeded()
    }

    private func makeRoomForTile() {
        guard let move = tileMove, let from = entries.firstIndex(where: { $0.id == move.id }) else { return }
        let grid = grid
        let point = CGPoint(x: move.center.x, y: move.center.y + scroller.contentOffset.y)
        func distance(_ index: Int) -> CGFloat {
            let frame = grid.frame(at: index)
            return hypot(frame.midX - point.x, frame.midY - point.y)
        }
        guard let to = entries.indices.min(by: { distance($0) < distance($1) }), to != from else { return }
        var moved = entries
        var entry = moved.remove(at: from)
        let isPinned = Self.isPinned(
            at: to, pins: moved.count(where: \.isPinned), wasPinned: move.wasPinned, isPinned: entry.isPinned,
        )
        showPin(isPinned)
        entry.isPinned = isPinned
        moved.insert(entry, at: to)
        arrange(moved)
        UISelectionFeedbackGenerator().selectionChanged()
    }

    private func arrange(_ moved: [Entry]) {
        entries = moved
        UIView.browserSpring(
            springDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.34, bounce: 0, initialSpringVelocity: 0,
            delay: 0, options: [.allowUserInteraction, .beginFromCurrentState],
        ) { self.layoutCards() }
    }

    /// With the finger near the top or the bottom, where it has moved to, the grid goes on under the tile.
    private func scrollUnderTile(seconds: CFTimeInterval) {
        guard let move = tileMove, let heldTile else { return }
        let zone: CGFloat = 100
        let start = heldTile.point.y
        let finger = move.center.y - heldTile.grip.height
        let top = min(pageInsets.top + zone, start)
        let bottom = max(bounds.height - 80 - pageInsets.bottom - zone, start)
        let past = finger < top ? finger - top : max(finger - bottom, 0)
        guard past != 0 else { return }
        let by = min(max(past / zone, -1), 1) * 1100 * seconds
        let end = max(0, scroller.contentSize.height - bounds.height)
        let offset = min(max(scroller.contentOffset.y + by, 0), end)
        guard offset != scroller.contentOffset.y else { return }
        scroller.contentOffset.y = offset
        makeRoomForTile()
    }
}

private extension UIView {
    func disableGestures() {
        gestureRecognizers?.forEach { $0.isEnabled = false }
        subviews.forEach { $0.disableGestures() }
    }

    func descendant(sizedAbout size: CGSize) -> UIView? {
        for view in subviews {
            let shown = view.convert(view.bounds, to: nil).size
            if abs(shown.width - size.width) < size.width * 0.15, abs(shown.height - size.height) < size.height * 0.15 {
                return view
            }
            if let found = view.descendant(sizedAbout: size) { return found }
        }
        return nil
    }
}

private extension UITouch {
    var isDown: Bool { phase != .ended && phase != .cancelled }
}

// MARK: - BrowserMobileTabSwitcherView + UIContextMenuInteractionDelegate

extension BrowserMobileTabSwitcherView: UIContextMenuInteractionDelegate {
    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint,
    ) -> UIContextMenuConfiguration? {
        guard isGrid, !holdsCards, !isMovingTile, let point = interaction.view?.convert(location, to: self),
              let index = entryIndex(at: point),
              cardFrame(index: index, position: position).contains(point) else { return nil }
        stopSettle()
        let entry = entries[index]
        guard let card = cards[entry.id], let menu = menuForTab?(entry.id, card) else { return nil }
        replaceLivePicture(for: entry.id)
        return UIContextMenuConfiguration(identifier: entry.id as NSString, previewProvider: { [weak self, weak card] in
            guard let card else { return nil }
            let controller = UIViewController()
            let preview = card.previewCopy()
            self?.menuPreview = preview
            // When the menu fits alongside the preview, keep the preview
            // within its tile so the title above it stays readable.
            let availableWidth = card.window?.safeAreaLayoutGuide.layoutFrame.width ?? 0
            let sideBySide = availableWidth > card.bounds.width + 340
            let width = min(390, card.bounds.width * (sideBySide ? 1 : 1.3))
            let available = card.window?.safeAreaLayoutGuide.layoutFrame.height ?? 785
            // Leaves room under the preview for every item on two lines, as in Russian.
            let menuHeight = CGFloat(menu.itemCount) * 58 + 16
            let height = min(
                440,
                max(140, available - (sideBySide ? 64 : menuHeight)),
                width * card.bounds.height / max(1, card.bounds.width),
            )
            controller.preferredContentSize = CGSize(width: width, height: height)
            controller.view = preview
            return controller
        }) { _ in menu }
    }

    func contextMenuInteraction(
        _: UIContextMenuInteraction, willDisplayMenuFor configuration: UIContextMenuConfiguration,
        animator _: (any UIContextMenuInteractionAnimating)?,
    ) {
        isMenuOpen = true
        if let id = configuration.identifier as? String { hold(id) }
    }

    func contextMenuInteraction(
        _: UIContextMenuInteraction, willEndFor _: UIContextMenuConfiguration,
        animator: (any UIContextMenuInteractionAnimating)?,
    ) {
        guard animator != nil else { return menuClosed() }
        // The menu is back on its card by then; its spring reports the end much later.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in self?.menuClosed() }
    }

    func contextMenuInteraction(
        _: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
        highlightPreviewForItemWithIdentifier _: any NSCopying,
    ) -> UITargetedPreview? {
        menuTarget(configuration)
    }

    func contextMenuInteraction(
        _: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
        dismissalPreviewForItemWithIdentifier _: any NSCopying,
    ) -> UITargetedPreview? {
        menuTarget(configuration)
    }

    func contextMenuInteraction(
        _: UIContextMenuInteraction,
        previewForHighlightingMenuWithConfiguration configuration: UIContextMenuConfiguration,
    ) -> UITargetedPreview? {
        menuTarget(configuration)
    }

    func contextMenuInteraction(
        _: UIContextMenuInteraction,
        previewForDismissingMenuWithConfiguration configuration: UIContextMenuConfiguration,
    ) -> UITargetedPreview? {
        menuTarget(configuration)
    }

    private func menuClosed() {
        isMenuOpen = false
        isMenuLeft = false
        let followUp = menuFollowUp
        menuFollowUp = nil
        followUp?()
    }

    private func menuTarget(_ configuration: UIContextMenuConfiguration) -> UITargetedPreview? {
        guard isGrid, !isMenuLeft, let id = configuration.identifier as? String, let card = cards[id]
        else { return nil }
        let parameters = UIPreviewParameters()
        parameters.visiblePath = UIBezierPath(
            roundedRect: card.clip.bounds, cornerRadius: card.clip.layer.cornerRadius,
        )
        return UITargetedPreview(view: card.clip, parameters: parameters)
    }

    func contextMenuInteraction(
        _: UIContextMenuInteraction, willPerformPreviewActionForMenuWith configuration: UIContextMenuConfiguration,
        animator _: any UIContextMenuInteractionCommitAnimating,
    ) {
        guard let id = configuration.identifier as? String else { return }
        afterMenu { [weak self] in self?.onOpen?(id) }
    }
}

private extension UIMenu {
    /// Its items, those of its groups included.
    var itemCount: Int {
        children.reduce(0) { $0 + (($1 as? UIMenu)?.itemCount ?? 1) }
    }
}

// MARK: - BrowserFrameLink

/// Use the frame following the first display tick on systems without commit callbacks.
@MainActor private final class BrowserFrameLink: NSObject {
    var isEnabled = false { didSet { setEnabled?(isEnabled) } }

    private var setEnabled: ((Bool) -> Void)?
    private var callback: ((BrowserFrameLink) -> Void)?
    private var waitForCommit = false

    init(view: UIView, afterCommit: Bool = false, action: @escaping (BrowserFrameLink) -> Void) {
        super.init()
        if #available(iOS 18,*) {
            let link = UIUpdateLink(view: view)
            link.addAction(to: afterCommit ? .afterCATransactionCommit : .afterUpdateScheduled) { [weak self] _, _ in
                if let self { action(self) }
            }
            link.requiresContinuousUpdates = true
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
            self.setEnabled = { link.isEnabled = $0 }
        } else {
            self.callback = action
            self.waitForCommit = afterCommit
            let link = CADisplayLink(target: self, selector: #selector(tick))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
            self.setEnabled = { [weak self] enabled in
                if enabled { link.add(to: .main, forMode: .common) }
                else { link.invalidate()
                    self?.setEnabled = nil
                }
            }
        }
    }

    @objc private func tick() {
        if waitForCommit { waitForCommit = false
            return
        }
        callback?(self)
    }
}
