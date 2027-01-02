package com.levochkaa.openarc.ui.switcher

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.Shader
import android.os.Build
import android.os.SystemClock
import android.util.TypedValue
import android.view.Choreographer
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.core.graphics.withSave
import androidx.core.view.ViewCompat
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.WorkspaceState
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.SmallPicture
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.WindowEdges
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.isFoldable
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.shell.SwitcherStage
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.tanh
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * The tab switcher: a row of overlapping cards, the newest on top, or a grid. The shell puts it under the bar for as long
 * as it is open and lends it a [stage] for what flies over the bar. One view draws every card, so nothing is laid out
 * while they move.
 */
@SuppressLint("ViewConstructor")
class TabSwitcher(context: Context, private val shell: Shell, private val thumbnails: Thumbnails) : View(context) {
    private enum class Phase { CLOSED, OPENING, PINCHING, OPEN, LEAVING }

    var stage: SwitcherStage? = null

    /** Cards are on their way in or out, or under two fingers. */
    val isAnimating: Boolean get() = phase != Phase.CLOSED && phase != Phase.OPEN

    private val workspace = shell.workspace
    private val settings = shell.services.settings
    private val favicons = shell.services.favicons
    private val density = resources.displayMetrics.density
    private val painter = CardPainter(context)
    private val isFoldable = context.isFoldable

    private val prefersGrid: Boolean get() = settings.tabLayout.value == "grid"

    private var phase = Phase.CLOSED
    private var leavingSince = 0L

    /** What to do once the view has its size. */
    private var pending: (() -> Unit)? = null

    /** Every card, the topmost last, with the ones flying off; [tabs] has only the tabs, oldest first. */
    private val cards = ArrayList<TabCard>()
    internal val tabs = ArrayList<TabCard>()
    private var cardCount = 0

    /** The last tabs, let go and still open: they close once every card is gone, as search comes up then, or with the switcher. */
    private val closingLast = ArrayList<String>()

    internal var isGrid = false
        private set
    private var row = TabRow(1f, 1f, 0f, 0, 1f)
    internal var grid = TabGrid(1f, 1f, androidx.core.graphics.Insets.NONE, 0, 1f, false)
        private set
    private var edges = WindowEdges()
    private val scroll = Scroll(::scrolled)

    /** The row's card in the middle, fractional while it moves. */
    private var position = 0f

    /** The view's height at which a tile shows when the cards turn back into the grid it left. */
    private var gridFocusY = Float.NaN
    private var arePosesOld = true

    private val layer = FlightLayer(context)
    private var page: TabCard? = null
    private val flightHole = Path()
    private val flightAbove = Path()

    /** The way in or out that ends with [opened] or [finish]; a touch may cut it short. */
    private var flight: Glide? = null

    /** Counts those ways. One that a touch cut short must not end the next. */
    private var flightCount = 0

    /** The last of the blur, when a touch took the cards before it was gone. */
    private var clearing: Glide? = null

    private var bar: Glide? = null
    private var barShare = 0f

    /** The cards as one picture, for the blur and the growth behind a page. */
    private val base = RenderNode("tabs")
    private val blurred = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) SmallPicture() else null
    private var isBaseOld = true
    private val topShade = Paint()
    private var topShadeHeight = 0f
    private var blur = 0f
    private var baseScale = 1f
    private var baseX = 0f
    private var baseY = 0f

    private var zoom: Zoom? = null
    private var preview: Preview? = null
    private var move: Move? = null
    private var back = 0f
    private val backReturn = SpringValue {
        back = it
        changed()
    }

    private val touch = TabTouch(this)
    internal val access = TabAccess(this)
    private var watching: List<Job> = emptyList()
    private val shown = RectF()
    private val scratch = Pose()
    private val scratch2 = Pose()

    init {
        background = AppBackdrop()
        isFocusable = true
        // The page under the cards gives its focus up at once, also after a tap.
        isFocusableInTouchMode = true
        defaultFocusHighlightEnabled = false
        ViewCompat.setAccessibilityDelegate(this, access)
        themed { ViewCompat.setAccessibilityPaneTitle(this, context.getString(R.string.oa_tabs)) }
    }

    // Opening and closing

    /** The page shrinks into its card and the other tabs fly out of the bar's stack. */
    fun open() = start {
        val state = begin() ?: return@start
        val current = currentIndex(state)
        lookAt(if (isGrid) current else max(current - 1, 0))
        page = tabs[current].also { it.live = stage?.pagePicture }
        phase = Phase.OPENING
        if (isGrid) {
            beginZoom(current, withNeighbors = false)
            // The first frame draws every tile; the page moves from the next one on.
            postOnAnimation { if (phase == Phase.OPENING) settleZoom(null) }
        } else {
            flyOutOfStack(current)
        }
        changed()
    }

    /**
     * Something wants the cards while they still fly in. The switcher is open from here on, and the cards go on to their
     * places meanwhile, wherever those move.
     */
    internal fun take() {
        if (phase != Phase.OPENING) return
        val zoom = zoom
        if (zoom != null) {
            // The page has not set off yet.
            if (zoom.settling == null) return
            land(zoom)
        }
        phase = Phase.OPEN
        page = null
        for (card in cards) card.isFlying = false
        hideLayer()
        stage?.hideStackCards(front = false, back = false)
        requestFocus()
        refresh(workspace.state.value)
        access.invalidateRoot()
        changed()
    }

    /** Ends a page's way to its place early: its card and those beside it go on from where they are, among the others. */
    private fun land(zoom: Zoom) {
        zoom.update()
        arePosesOld = true
        updatePoses()
        val glide = Glide.spring(Spring(0.2f), onChange = ::changed, onEnd = ::restoreOrder)
        for (side in -1..1) {
            val card = tabs.getOrNull(zoom.index + side) ?: continue
            if (zoom.card(side) != null) {
                val title = if (isGrid) card.pose.caption else zoom.poses[side + 1].caption
                card.pose.set(zoom.poses[side + 1])
                card.pose.caption = title
                // The cards around it are still drawn larger.
                card.pose.x = baseX + (card.pose.x - baseX) / baseScale
                card.pose.y = baseY + (card.pose.y - baseY) / baseScale
                card.pose.width /= baseScale
                card.pose.height /= baseScale
            }
            card.start(glide)
        }
        if (isGrid) raise(tabs[zoom.index])
        zoom.end()
        this.zoom = null
        clearBlur()
        showBar(1f, 0.1f)
    }

    private fun clearBlur() {
        val fromBlur = blur
        val fromScale = baseScale
        // Without motion the way is over before it is returned.
        var way = { 1f }
        val clearing = Glide.curve(0.12f, Curves.easeOut, onChange = {
            blur = fromBlur * (1 - way())
            baseScale = lerp(fromScale, 1f, way())
            changed()
        })
        way = { clearing.share }
        this.clearing = clearing
    }

    /**
     * The tabs were asked for again while a card still grows into its page: everything turns back from where it is.
     * False when the switcher is on no way out.
     */
    fun reopen(): Boolean {
        if (phase != Phase.LEAVING) return false
        flight?.cancel()
        phase = Phase.OPENING
        stage?.willLand(null)
        if (zoom != null) {
            settleZoom(null)
            return true
        }
        val state = workspace.state.value
        // The chosen tab has moved to the row's end meanwhile: the cards turn back into the order they would open in.
        val known = tabs.associateBy { it.id }
        cards.clear()
        tabs.clear()
        for (entry in entries(state)) {
            known[entry.id]?.let {
                it.entry = entry
                cards += it
                tabs += it
            } ?: addCard(entry)
        }
        if (tabs.isEmpty()) {
            finish()
            return false
        }
        measureCards()
        clearBlur()
        val current = currentIndex(state)
        // The page's card takes its place under the next one again, unless the others come back over the bar.
        page = tabs[current].takeIf { tabs.any(TabCard::isFlying) }
        val flight = Glide.spring(Spring(0.26f), onChange = ::changed, onEnd = arrival())
        this.flight = flight
        for (card in tabs) {
            card.vanish?.cancel()
            card.vanish = null
            if (card.id in known) card.start(flight) else card.appear = flight
        }
        lookAtRow(max(current - 1, 0).toFloat())
        showBar(1f, 0.2f)
        changed()
        return true
    }

    /** Goes to the page of [tabId]; null goes back to the open tab, as a tap beside the cards does. */
    fun close(tabId: String?) {
        take()
        // With the last card on its way out there is no page to go to: search comes up in a moment.
        if (phase != Phase.OPEN || closingLast.isNotEmpty() && tabs.isEmpty()) return
        val state = workspace.state.value
        val card = tabs.firstOrNull { it.id == (tabId ?: state.selectedTabId) } ?: tabs.lastOrNull() ?: return closeInstantly()
        // A tab opened from its menu grows on from where the menu holds it.
        val lifted = preview?.takeIf { it.card === card }?.pose()
        endPreview()
        touch.cancel()
        phase = Phase.LEAVING
        leavingSince = SystemClock.uptimeMillis()
        clearing?.cancel()
        page = card
        if (isGrid) {
            beginZoom(tabs.indexOf(card), withNeighbors = false, progress = 1f)
            lifted?.let { zoom?.poses?.get(1)?.set(it) }
            settleZoom(tabs.indexOf(card))
            return
        }
        val wasOpen = card.id == state.selectedTabId
        if (!wasOpen) workspace.selectTab(card.id)
        stage?.willLand(card.id)
        back = 0f
        val fromBlur = blur
        // Without motion the flight is over before it is returned.
        var way = { 1f }
        val flight = Glide.spring(Spring(0.26f), onChange = {
            blur = fromBlur * (1 - way().coerceIn(0f, 1f))
            changed()
        }, onEnd = ::finish)
        way = { flight.share }
        this.flight = flight
        // Choosing the open tab sends the others back into the bar's stack; choosing another moves in on its card.
        if (wasOpen || tabId == null) flyIntoStack(card, flight) else moveInOn(card, flight)
        lifted?.let(card.pose::set)
        card.start(flight, fullPage(Pose()))
        showBar(0f, if (wasOpen && tabId == null) 0.15f else 0.1f)
        changed()
    }

    fun closeInstantly() {
        if (phase == Phase.CLOSED && pending == null) return
        finish()
    }

    /** 0 to 1 as the person pulls Back, null when they let go without going back. The open tab's card grows a little. */
    fun setBackProgress(progress: Float?) {
        if (phase != Phase.OPEN) return
        if (progress == null) {
            backReturn.snapTo(back)
            backReturn.animateTo(0f, Spring(0.3f), threshold = 0.001f)
        } else {
            backReturn.stop()
            back = progress
            changed()
        }
    }

    private fun start(action: () -> Unit) {
        if (phase != Phase.CLOSED) return
        if (isLaidOut && width > 0) action() else pending = action
    }

    /** Reads the tabs. Without any, the switcher gives way to search. */
    private fun begin(): WorkspaceState? {
        val state = workspace.state.value
        isGrid = prefersGrid
        cards.clear()
        tabs.clear()
        for (entry in entries(state)) addCard(entry)
        if (tabs.isEmpty()) {
            finish()
            shell.show(ShellScreen.Search(isNewTab = true))
            return null
        }
        measureCards()
        return state
    }

    private fun currentIndex(state: WorkspaceState): Int {
        val index = tabs.indexOfFirst { it.id == state.selectedTabId }
        return if (index < 0) tabs.lastIndex else index
    }

    private fun flyOutOfStack(current: Int) {
        val rank = { index: Int -> tabs.size - 1 - index - if (index < current) 1 else 0 }
        val flight = Glide.spring(Spring(0.26f), onChange = ::changed, onEnd = arrival())
        this.flight = flight
        val appear = Glide.curve(0.15f, onChange = ::changed)
        for ((index, card) in tabs.withIndex()) {
            if (index == current) continue
            val slot = rank(index)
            if (!flies(index, slot)) continue
            card.pose.set(stackPose(min(slot, HIDDEN_SLOT - 1)))
            card.start(flight)
            // The stack shows two; the rest come from behind them.
            if (slot >= HIDDEN_SLOT) card.appear = appear
            card.isFlying = true
        }
        fullPage(tabs[current].pose)
        tabs[current].start(Glide.spring(Spring(0.18f), onChange = ::changed))
        stage?.hideStackCards(front = tabs.size > 1, back = tabs.size > 2)
        showLayer()
        showBar(1f, 0.2f)
    }

    /**
     * Whether the card moves between the bar's stack and the row: one that shows at either end. The others stay in their
     * places out of sight. With many tabs, their pictures would push the shown ones out of memory over and over.
     */
    private fun flies(index: Int, slot: Int): Boolean = slot < HIDDEN_SLOT || row.isNear(index, position)

    private fun flyIntoStack(kept: TabCard, flight: Glide) {
        var slot = tabs.size - 2
        val vanish = Glide.curve(0.12f, delay = 0.1f, onChange = ::changed)
        for ((index, card) in tabs.withIndex()) {
            if (card === kept) continue
            val place = slot--
            if (!flies(index, place)) continue
            card.start(flight, Pose().apply { set(stackPose(min(place, HIDDEN_SLOT - 1))) })
            if (place >= HIDDEN_SLOT) card.vanish = vanish
            card.isFlying = true
        }
        stage?.hideStackCards(front = tabs.size > 1, back = tabs.size > 2)
        showLayer()
    }

    /** The row grows around the card as if the camera moved in, so the others slide out past the sides. */
    private fun moveInOn(card: TabCard, flight: Glide) {
        // Of the places and not of the cards, which may still be on their way there.
        val center = Pose().also { place(tabs.indexOf(card), it) }
        val scale = width / max(center.width, 1f)
        for ((index, other) in tabs.withIndex()) {
            if (other === card) continue
            other.start(flight, Pose().apply {
                place(index, this)
                x = this@TabSwitcher.width / 2f + (x - center.x) * scale
                y = this@TabSwitcher.height / 2f + (y - center.y) * scale
                width *= scale
                height *= scale
                radius *= scale
                this.scale = scale
                caption = 0f
            })
        }
    }

    /** One of the bar's stack cards, 0 in front. */
    private fun stackPose(slot: Int): Pose {
        val stack = stage?.stackCard(slot)
        return scratch2.apply {
            row.place(0, 0f, this)
            caption = 0f
            shadow = 0f
            dim = 0f
            titleRoom = Float.MAX_VALUE
            if (stack == null) return@apply
            x = stack.x
            y = stack.y
            scale = stack.width / max(row.cardWidth, 1f)
            width = stack.width
            height = stack.height
            angle = stack.angle
            radius = stack.radius
        }
    }

    private fun fullPage(pose: Pose): Pose = pose.apply {
        zoomPose(0, 0f, 0f, 0f, 0f, this)
        shadow = 0f
    }

    /** Opens the switcher once the cards that flew out of the stack are in their places, unless a touch took them first. */
    private fun arrival(): () -> Unit {
        val count = ++flightCount
        return {
            if (count == flightCount && phase == Phase.OPENING) {
                page = null
                opened()
            }
        }
    }

    private fun opened() {
        requestFocus()
        phase = Phase.OPEN
        settled()
        hideLayer()
        stage?.hideStackCards(front = false, back = false)
        for (card in cards) card.live = null
        refresh(workspace.state.value)
        access.invalidateRoot()
    }

    private fun finish() {
        pending = null
        phase = Phase.CLOSED
        // Before the page under the cards shows.
        closeLast()
        touch.cancel()
        scroll.stop()
        backReturn.stop()
        back = 0f
        for (card in cards) {
            card.motion?.cancel()
            card.appear?.cancel()
            card.vanish?.cancel()
        }
        cards.clear()
        tabs.clear()
        page = null
        bar?.cancel()
        flight?.cancel()
        clearing?.cancel()
        zoom?.end()
        zoom = null
        move?.stop()
        move = null
        endPreview()
        blur = 0f
        baseScale = 1f
        hideLayer()
        stage?.run {
            hideStackCards(front = false, back = false)
            setBarShare(0f, keepsMaterial = true)
            didClose()
        }
        barShare = 0f
    }

    private fun showBar(target: Float, seconds: Float) {
        bar?.cancel()
        val from = barShare
        val keepsMaterial = isGrid
        lateinit var glide: Glide
        glide = Glide.curve(seconds, Curves.easeOut, onChange = {
            // The first call can come before the assignment, when animations are off.
            setBar(lerp(from, target, bar?.share ?: 1f), keepsMaterial)
        })
        bar = glide
        if (!Motion.isOn) setBar(target, keepsMaterial)
    }

    private fun setBar(share: Float, keepsMaterial: Boolean) {
        barShare = share
        stage?.setBarShare(share, keepsMaterial)
    }

    // Tabs

    private fun entries(state: WorkspaceState): List<TabEntry> = state.switcherTabs.map { tab ->
        val name = tab.chatId?.let(shell.services.ai.chats::title) ?: tab.title
        val title = tab.name ?: if (tab.page.error == null) name else context.getString(R.string.oa_cannot_load_page)
        TabEntry(
            tab.id, title.ifBlank { Favicons.host(tab.url) ?: context.getString(R.string.oa_new_tab) }, tab.url, tab.isPrivate,
            tab.chatId != null, tab.isPinned,
        )
    }

    private fun addCard(entry: TabEntry): TabCard = TabCard(entry, cardCount++).also {
        cards += it
        tabs += it
    }

    /** Brings the cards up to date with the workspace; the tab in the middle stays there. */
    private fun refresh(state: WorkspaceState) {
        // A tile under the finger has the order until it is put down.
        if (phase != Phase.OPEN || move != null) return
        // A tab is open until its card is gone, or nearly.
        val gone = cards.mapNotNullTo(HashSet()) { card -> card.id.takeIf { card.isLeaving } }
        val entries = entries(state).filter { it.id !in gone }
        if (entries.size == tabs.size && entries.indices.all { entries[it] == tabs[it].entry }) return
        val focused = focusedIndex()
        val focusId = tabs.getOrNull(focused)?.id
        val shift = position - focused
        val known = tabs.associateBy { it.id }
        updatePoses()
        val order = entries.map { it.id }
        val isMoved = tabs.map { it.id }.filter(order::contains) != order.filter(known::contains)
        val isBack = tabs.isNotEmpty() && order.any { it !in known }
        val leaving = cards.withIndex().filter { it.value.isLeaving }
        tabs.clear()
        cards.clear()
        for (entry in entries) {
            known[entry.id]?.let {
                it.update(entry)
                cards += it
                tabs += it
            } ?: addCard(entry)
        }
        // A tab that was pinned, let go or opened again takes its place while the others make room.
        if ((isMoved || isBack) && Motion.isOn) {
            val moving = Glide.spring(Spring(0.34f), onChange = ::changed)
            val appearing = Glide.curve(0.2f, onChange = ::changed)
            for (card in tabs) if (card.id in known) card.start(moving) else card.appear = appearing
        }
        for ((index, card) in leaving) cards.add(min(index, cards.size), card)
        if (tabs.isEmpty()) {
            if (leaving.isEmpty()) lastClosed()
            return
        }
        measureCards()
        if (!isGrid) {
            val index = tabs.indexOfFirst { it.id == focusId }.takeIf { it >= 0 }?.plus(shift) ?: position
            if (!touch.isDragging) lookAtRow(index)
        }
        access.invalidateRoot()
        changed()
    }

    private fun lastClosed() {
        closeInstantly()
        shell.show(ShellScreen.Search(isNewTab = true))
    }

    /** The card in the middle of the row, or the tile nearest the middle of the window. */
    internal fun focusedIndex(): Int =
        if (isGrid) nearest(width / 2f, height / 2f) else position.roundToInt().coerceIn(0, max(0, tabs.lastIndex))

    // Geometry

    private fun measureCards() {
        if (width == 0) return
        val insets = switcherInsets(edges.bars, width, height, density)
        row = TabRow(width.toFloat(), height.toFloat(), insets.top.toFloat(), tabs.size, density)
        grid = TabGrid(width.toFloat(), height.toFloat(), insets, tabs.size, density, isFoldable, painter.extraCaption, edges.spine)
        painter.pageWidth = width.toFloat()
        painter.pageHeight = height.toFloat()
        painter.cropLeft = insets.left.toFloat()
        painter.cropTop = insets.top.toFloat()
        painter.cropRight = insets.right.toFloat()
        painter.restingWidth = if (isGrid) grid.cardWidth else row.cardWidth
        painter.isRtl = isRtl
        fitPictures()
        scroll.viewport = (if (isGrid) height else width).toFloat()
        scroll.max = if (isGrid) grid.contentHeight - height else row.step * max(tabs.size - 1, 0)
        if (scroll.offset > scroll.max && !touch.isDragging && !scroll.isMoving) scroll.jumpTo(scroll.max)
        if (!isGrid) position = scroll.offset / row.step
        changed()
    }

    private fun fitPictures() {
        val cardWidth = painter.restingWidth
        val shown = if (isGrid) (ceil(height * (1 + 2 * AHEAD) / (grid.cardHeight + 50 * density)).toInt() + 1) * grid.columns else TabRow.NEAR + HIDDEN_SLOT
        thumbnails.fit(min(shown, tabs.size), cardWidth.toInt(), (cardWidth * height / width).toInt())
    }

    private fun lookAt(index: Int) = if (isGrid) lookAtTile(index) else lookAtRow(index.toFloat())

    private fun lookAtRow(position: Float) {
        this.position = position.coerceIn(0f, max(0, tabs.lastIndex).toFloat())
        scroll.jumpTo(this.position * row.step)
        changed()
    }

    private fun lookAtTile(index: Int) {
        grid.place(index, 0f, scratch)
        val top = edges.bars.top + 29 * density + painter.extraCaption
        val bottom = height - 96 * density - edges.bars.bottom
        val half = scratch.height / 2
        val wanted = if (gridFocusY.isNaN()) bottom else gridFocusY
        val middle = min(bottom - half, max(top + half, wanted))
        scroll.jumpTo((scratch.y - middle).coerceIn(0f, max(0f, scroll.max)))
        position = index.toFloat()
        changed()
    }

    /** Scrolls the least that shows the whole card. */
    internal fun reveal(index: Int) {
        if (!isGrid) return scroll.settle(index * row.step)
        grid.place(index, scroll.offset, scratch)
        val top = edges.bars.top + 41 * density + painter.extraCaption
        val bottom = height - 96 * density - edges.bars.bottom
        val by = if (scratch.top < top) scratch.top - top else if (scratch.bottom > bottom) scratch.bottom - bottom else return
        scroll.settle((scroll.offset + by).coerceIn(0f, scroll.max))
    }

    private fun scrolled() {
        if (!isGrid) {
            // Whole positions are exact, so a card at rest is not a hair off its place.
            val at = scroll.offset / row.step
            position = if (abs(at - at.roundToInt()) * row.step < 0.5f) at.roundToInt().toFloat() else at
        }
        changed()
        if (!scroll.isMoving) access.scrolled()
    }

    internal fun changed() {
        arePosesOld = true
        isBaseOld = true
        invalidate()
        if (layer.isShown) layer.invalidate()
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        relayout(oldHeight)
    }

    /** The same card stays in the middle, in either layout. */
    private fun relayout(oldHeight: Int = height) {
        if (tabs.isEmpty() || width == 0) return
        val old = position
        if (!isGrid) {
            measureCards()
            if (!touch.isDragging) lookAtRow(old)
            return
        }
        val isAtStart = scroll.offset <= 0
        val isAtEnd = scroll.offset >= scroll.max - 1
        val middle = oldHeight / 2f
        val index = (tabs.indices).minBy {
            grid.place(it, scroll.offset, scratch)
            abs(scratch.y - middle)
        }
        grid.place(index, scroll.offset, scratch)
        val away = (scratch.y - middle) / max(scratch.height, 1f)
        scroll.stop()
        measureCards()
        grid.place(index, 0f, scratch)
        val offset = scratch.y - height / 2f - away * scratch.height
        scroll.jumpTo(if (isAtStart) 0f else if (isAtEnd) scroll.max else offset.coerceIn(0f, max(0f, scroll.max)))
        changed()
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val action = pending ?: return
        if (width == 0) return
        pending = null
        action()
    }

    override fun onRtlPropertiesChanged(layoutDirection: Int) {
        super.onRtlPropertiesChanged(layoutDirection)
        relayout()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        painter.refreshFont()
        for (card in cards) card.forgetTitle()
        relayout()
    }

    /** Where the card belongs when nothing moves it. */
    private fun place(index: Int, pose: Pose) {
        if (isGrid) grid.place(index, scroll.offset, pose) else row.place(index, position, pose, recession(index))
        if (painter.isRtl) pose.x = width - pose.x
    }

    /** The cards behind one under the finger go back as it is pulled down and come forward as it goes up. */
    private fun recession(index: Int): Float {
        if (!Motion.isOn) return 0f
        var pulled = 0f
        // The cards further back are buried. Behind one to the right of the middle none moves.
        for (newer in index + 1..min(index + TabRow.NEAR, tabs.lastIndex)) {
            if (newer - position < 0.5f && abs(tabs[newer].dragY) > abs(pulled)) pulled = tabs[newer].dragY
        }
        return row.recession(pulled)
    }

    private fun updatePoses() {
        if (!arePosesOld) return
        arePosesOld = false
        for (index in tabs.indices) {
            val card = tabs[index]
            place(index, scratch)
            move?.takeIf { it.card === card }?.let {
                scratch.x = it.x
                scratch.y = it.y
            }
            if (back > 0f && card.id == workspace.state.value.selectedTabId) {
                scratch2.set(scratch)
                scratch.mix(scratch2, fullPage(Pose()), back * 0.12f)
                scratch.caption *= 1 - back
            }
            pose(card, scratch)
            card.pose.x += card.dragX
            card.pose.y += card.dragY
            zoom?.makeRoom(index, card.pose)
            if (card.lift != 1f) {
                card.pose.width *= card.lift
                card.pose.height *= card.lift
                card.pose.scale *= card.lift
            }
        }
        for (index in cards.indices) if (cards[index].isLeaving) pose(cards[index], cards[index].pose)
    }

    private fun pose(card: TabCard, place: Pose) {
        val motion = card.motion
        if (motion == null) card.pose.set(place) else card.pose.mix(card.from, card.to ?: place, motion.share)
        card.appear?.let { card.pose.alpha *= it.share }
        card.vanish?.let { card.pose.alpha *= 1 - it.share }
    }

    /** Cards that arrived follow the scroll by themselves again. */
    private fun settled() {
        for (card in tabs) {
            card.motion?.cancel()
            card.motion = null
            card.to = null
            card.appear = null
            card.vanish = null
            card.isFlying = false
        }
        changed()
    }

    // Touches

    internal val direction: Int get() = if (painter.isRtl) -1 else 1

    /** The topmost card under a point, its title included. */
    internal fun cardAt(x: Float, y: Float): TabCard? {
        for (index in tabs.indices.reversed()) {
            // A tap means the card's place, also while the card is on its way there.
            val pose = scratch.also { place(index, it) }
            if (x in pose.left..pose.right && y in pose.top - 36 * density - painter.extraCaption..pose.bottom) return tabs[index]
        }
        return null
    }

    private fun nearest(x: Float, y: Float): Int {
        updatePoses()
        return tabs.indices.minByOrNull { hypot(tabs[it].pose.x - x, tabs[it].pose.y - y) } ?: 0
    }

    internal fun tap(x: Float, y: Float) {
        val card = cardAt(x, y) ?: return close(null)
        val side = 48 * density
        val pose = scratch.also { place(tabs.indexOf(card), it) }
        val fromEdge = if (painter.isRtl) x - pose.left else pose.right - x
        if (isGrid && y >= pose.top && y - pose.top < side && fromEdge < side) closeCard(card) else close(card.id)
    }

    internal fun beginScroll() = scroll.beginDrag()

    internal fun scrollBy(dx: Float, dy: Float) = scroll.drag(if (isGrid) -dy else -dx * direction)

    /** The finger's speed, in pixels a second. */
    internal fun endScroll(vx: Float, vy: Float) {
        if (isGrid) return scroll.fling(-vy)
        val velocity = -vx * direction
        if (scroll.bounceIfPast(velocity)) return
        val landing = TabRow.landing(scroll.offset / row.step, velocity / row.step, abs(velocity) > 350 * density)
        scroll.settle(landing.coerceIn(0, max(0, tabs.lastIndex)) * row.step)
    }

    /** Stops a coasting grid under a finger; true when it was too fast for the finger to mean a tile. */
    internal fun catchScroll(): Boolean {
        if (!isGrid || !scroll.isMoving) return false
        val isFast = abs(scroll.velocity) > 60 * density
        scroll.stop()
        return isFast
    }

    internal fun wheel(by: Float) {
        scroll.stop()
        scroll.jumpTo((scroll.offset + by).coerceIn(0f, max(0f, scroll.max)))
        scrolled()
    }

    /** After a wheel the row comes to rest on a card. */
    internal fun settleRow() {
        if (!isGrid && phase == Phase.OPEN) scroll.settle(focusedIndex() * row.step)
    }

    internal fun lift(card: TabCard) {
        if (isGrid) raise(card)
        if (!isGrid || !Motion.isOn) return
        card.lifting?.cancel()
        card.lifting = Glide.curve(0.13f, Curves.easeOut, onChange = {
            card.lift = lerp(1f, 1.09f, card.lifting?.share ?: 0f)
            changed()
        })
    }

    private fun raise(card: TabCard) {
        cards.remove(card)
        cards.add(card)
    }

    /** The finger's travel since it took the card. */
    internal fun drag(card: TabCard, dx: Float, dy: Float) {
        if (isGrid) {
            // Toward the closing side it follows; the other way it gives less and less.
            val along = dx * direction
            card.dragX = (if (along <= 0) along else along / (1 + along / (165 * density))) * direction
        } else {
            val limit = 175 * density
            card.dragY = if (dy < 0) dy else limit * tanh(dy / limit)
        }
        changed()
    }

    internal fun drop(card: TabCard, dx: Float, dy: Float, vx: Float, vy: Float, cancelled: Boolean) {
        if (isGrid) {
            val along = dx * direction
            val speed = vx * direction
            val closes = along < 0 && speed < 300 * density && (-along > grid.cardWidth * 0.35f || speed < -500 * density)
            if (closes && !cancelled) return closeCard(card, vx)
            val from = card.dragX
            val lift = card.lift
            card.lifting?.cancel()
            card.lifting = Glide.spring(Spring(0.42f), onChange = {
                val left = 1 - (card.lifting?.share ?: 1f)
                card.dragX = from * left
                card.lift = 1 + (lift - 1) * left
                changed()
            }, onEnd = ::restoreOrder)
            return
        }
        if (!cancelled && (vy < -500 * density || dy < -card.pose.height * 0.3f)) return closeCard(card, vy)
        val limit = 175 * density
        val speed = if (dy < 0) vy else vy * (1 - tanh(dy / limit).let { it * it })
        SpringValue(card.dragY) {
            card.dragY = it
            changed()
        }.also { card.falling = it }.animateTo(0f, Spring(0.29f, 0.1f), if (cancelled) 0f else speed)
    }

    /** The finger is on it again. */
    internal fun hold(card: TabCard) {
        card.falling?.stop()
        card.lifting?.cancel()
    }

    // Another place for a tile

    /** A tile under the finger, its middle in the view's pixels. It stays where the finger has it while the grid scrolls. */
    private inner class Move(val card: TabCard, private val fingerY: Float) {
        private val fromX = card.pose.x
        private val fromY = card.pose.y
        private val order = tabs.toList()
        private val wasPinned = card.entry.isPinned
        var x = fromX
            private set
        var y = fromY
            private set
        private val scrolling = object : Choreographer.FrameCallback {
            private var last = 0L

            override fun doFrame(now: Long) {
                if (move !== this@Move) return
                val seconds = if (last == 0L) 0f else ((now - last) / 1e9f).coerceAtMost(0.05f)
                last = now
                scrollOn(seconds)
                Choreographer.getInstance().postFrameCallback(this)
            }
        }

        init {
            Choreographer.getInstance().postFrameCallback(scrolling)
        }

        fun stop() = Choreographer.getInstance().removeFrameCallback(scrolling)

        fun to(dx: Float, dy: Float) {
            x = fromX + dx
            y = fromY + dy
            settleIn()
        }

        /** With the finger near the top or the bottom, where it has moved to, the grid goes on under the tile. */
        private fun scrollOn(seconds: Float) {
            val zone = 100 * density
            val finger = fingerY + y - fromY
            val top = min(edges.bars.top + zone, fingerY)
            val bottom = max(height - 80 * density - edges.bars.bottom - zone, fingerY)
            val past = if (finger < top) finger - top else if (finger > bottom) finger - bottom else return
            val by = (past / zone).coerceIn(-1f, 1f) * 1100 * density * seconds
            val offset = (scroll.offset + by).coerceIn(0f, max(0f, scroll.max))
            if (offset == scroll.offset) return
            scroll.jumpTo(offset)
            settleIn()
        }

        /** The others make room at the place nearest to the tile, which is pinned there or not. */
        private fun settleIn() {
            val others = (tabs - card).map { it.entry }
            val nearest = grid.nearest(if (painter.isRtl) width - x else x, y, scroll.offset)
            val spot = TileSpot.at(nearest, others, card.entry, wasPinned)
            val index = spot.place
            if (tabs.indexOf(card) != index || card.entry.isPinned != spot.isPinned) {
                updatePoses()
                card.pin(spot.isPinned)
                tabs.remove(card)
                tabs.add(index, card)
                shiftOthers(card)
                Haptics.selection(this@TabSwitcher)
            }
            changed()
        }

        fun putBack() {
            card.pin(wasPinned)
            tabs.clear()
            tabs.addAll(order)
            shiftOthers(card)
        }
    }

    private fun shiftOthers(card: TabCard) {
        if (!Motion.isOn) return
        val moving = Glide.spring(Spring(0.34f), onChange = ::changed)
        for (other in tabs) if (other !== card) other.start(moving)
    }

    private fun TabCard.pin(isPinned: Boolean) {
        update(entry.copy(isPinned = isPinned))
    }

    /** What the tab has become. Its pin grows in or shrinks away. */
    private fun TabCard.update(to: TabEntry) {
        val share = pinShare
        val isPinChanged = to.isPinned != entry.isPinned
        entry = to
        if (!isPinChanged) return
        pinning?.cancel()
        pinning = null
        if (!Motion.isOn) return
        pinFrom = share
        pinning = Glide.spring(Spring(0.3f), onChange = ::changed, onEnd = { pinning = null })
    }

    /** The places among the tabs of its kind, which a screen reader takes it through. Pinned private tabs come after the other pinned ones. */
    private fun places(card: TabCard): IntRange {
        val isMate = { other: TabCard ->
            other.entry.isPinned == card.entry.isPinned && (!card.entry.isPinned || other.entry.isPrivate == card.entry.isPrivate)
        }
        return tabs.indexOfFirst(isMate)..tabs.indexOfLast(isMate)
    }

    /** The finger goes on from the tile's menu and takes the tile along; false when it has nowhere to go. */
    internal fun takeUp(card: TabCard, fingerY: Float): Boolean {
        if (phase != Phase.OPEN || !isGrid || preview?.card !== card || card !in tabs || tabs.size < 2) return false
        updatePoses()
        scroll.stop()
        preview?.end()
        raise(card)
        move = Move(card, fingerY)
        lift(card)
        return true
    }

    internal fun moveTile(dx: Float, dy: Float) = move?.to(dx, dy) ?: Unit

    internal fun putDown(cancelled: Boolean) {
        val move = move ?: return
        val card = move.card
        updatePoses()
        move.stop()
        if (cancelled) move.putBack()
        this.move = null
        card.lifting?.cancel()
        card.lift = 1f
        if (Motion.isOn) card.start(Glide.spring(Spring(0.34f), onChange = ::changed, onEnd = ::restoreOrder)) else restoreOrder()
        if (!cancelled) save(card)
        refresh(workspace.state.value)
        access.invalidateRoot()
        changed()
    }

    private fun save(card: TabCard) {
        val next = tabs.getOrNull(tabs.indexOf(card) + 1)
        workspace.moveTab(card.id, before = next?.takeIf { it.entry.isPinned == card.entry.isPinned }?.id, card.entry.isPinned)
    }

    /** Whether a screen reader or the keyboard can move the card [by] places. */
    internal fun canMove(card: TabCard, by: Int): Boolean = isGrid && card in tabs && tabs.indexOf(card) + by in places(card)

    internal fun moveBy(card: TabCard, by: Int): Boolean {
        if (!takesTouches || !canMove(card, by)) return false
        val index = tabs.indexOf(card) + by
        val before = (tabs - card).getOrNull(index)?.takeIf { it.entry.isPinned == card.entry.isPinned }
        workspace.moveTab(card.id, before?.id, card.entry.isPinned)
        refresh(workspace.state.value)
        reveal(tabs.indexOf(card))
        return true
    }

    private fun restoreOrder() {
        if (cards.size != tabs.size) return
        for (index in tabs.indices) cards[index] = tabs[index]
        changed()
    }

    // Closing tabs

    internal fun requestClose(tabId: String) {
        if (phase == Phase.OPEN) tabs.firstOrNull { it.id == tabId }?.let { closeCard(it) }
    }

    /** [velocity] is the flick's: up in the row, sideways in the grid; null for the cross and the menu. */
    private fun closeCard(card: TabCard, velocity: Float? = null) {
        if (phase != Phase.OPEN || card.isLeaving) return
        val index = tabs.indexOf(card)
        updatePoses()
        val end = { leave(card) }
        val to = Pose().apply { set(card.pose) }
        val motion = when {
            !Motion.isOn -> null
            !isGrid -> {
                to.y = -card.pose.height / 2 - 90 * density
                val distance = card.pose.y - to.y
                Glide.spring(Spring(0.3f), if (velocity == null || distance <= 0) 0f else -velocity / distance, ::changed, end)
            }
            velocity != null -> {
                val distance = 32 * density + if (painter.isRtl) width - card.pose.left else card.pose.right
                to.x -= distance * direction
                to.alpha = 0f
                Glide.curve(min(0.28f, max(0.12f, distance / max(abs(velocity), 1f))), Curves.easeOut, onChange = ::changed, onEnd = end)
            }
            else -> {
                to.width *= 0.8f
                to.height *= 0.8f
                to.scale *= 0.8f
                to.alpha = 0f
                Glide.curve(0.28f, Curves.easeOut, onChange = ::changed, onEnd = end)
            }
        }
        card.lifting?.cancel()
        card.falling?.stop()
        card.isLeaving = true
        keepPicture(card)
        tabs.remove(card)
        if (tabs.isEmpty()) {
            closingLast += card.id
            if (motion == null) end() else card.start(motion, to)
            return
        }
        // The older cards close the gap and the one before takes the middle; with none older the newer one slides in.
        val next = if (isGrid) 0f else (if (position > index - 0.5f) position - 1 else position).coerceIn(0f, tabs.lastIndex.toFloat())
        val spring = Spring(if (isGrid) 0.34f else 0.3f)
        if (motion != null) {
            val closing = Glide.spring(spring, onChange = ::changed)
            for (other in tabs) other.start(closing)
        }
        measureCards()
        if (!isGrid) lookAtRow(next)
        if (motion == null) end() else card.start(motion, to)
        access.invalidateRoot()
        // Closing the page is heavy; the flight starts first.
        post { closeTabs(listOf(card.id)) }
        changed()
    }

    /** A closed tab's picture goes at once, and its card is still on its way out. */
    private fun keepPicture(card: TabCard) {
        if (card.live == null) card.live = thumbnails.image(card.id)
    }

    /** The card is out of sight. The last of them closes its tab, whichever was let go first, and makes way for search. */
    private fun leave(card: TabCard) {
        cards.remove(card)
        card.motion = null
        if (phase == Phase.OPEN && cards.none { it.isLeaving }) {
            // Asked first: a window without tabs gets a blank one at once.
            val isEmpty = tabs.isEmpty()
            closeLast()
            if (isEmpty) lastClosed()
        }
        changed()
    }

    private fun closeLast() {
        if (closingLast.isEmpty()) return
        val ids = closingLast.toList()
        closingLast.clear()
        closeTabs(ids)
    }

    /** Closes the tabs in the workspace and offers several back; one is in the Archive, private and blank ones are gone. */
    private fun closeTabs(ids: List<String>, showing: String? = null) {
        val open = workspace.state.value.tabs.associateBy { it.id }
        val closed = workspace.closeTabs(ids.filter(open::contains), showing) ?: return
        for (id in ids) {
            val archiveId = closed.archiveIds[id]
            if (archiveId == null || closed.archiveIds.size == 1) thumbnails.remove(id)
            else thumbnails.move(id, archiveId, persists = true)
        }
        stage?.didCloseTab(isArchived = closed.archiveIds.isNotEmpty())
        if (closed.archiveIds.size < 2) return
        var isUndone = false
        shell.toast(
            context.getString(R.string.oa_tabs_closed), "archivebox",
            ToastAction(context.getString(R.string.oa_browser_context_undo), isUndo = true) {
                isUndone = true
                val opened = workspace.reopen(closed)
                for ((id, newId) in opened) thumbnails.move(closed.archiveIds.getValue(id), newId, persists = true)
                val first = opened.values.firstOrNull() ?: return@ToastAction
                if (phase != Phase.OPEN) return@ToastAction shell.showPage()
                refresh(workspace.state.value)
                reveal(tabs.indexOfFirst { it.id == first }.takeIf { it >= 0 } ?: return@ToastAction)
            },
        )
        // Past Undo nothing shows a closed tab's picture.
        postDelayed({ if (!isUndone) closed.archiveIds.values.forEach(thumbnails::remove) }, UNDO_TIME)
    }

    /** The cards shrink away together and the ones that stay close up. */
    private fun closeMany(ids: List<String>, showing: String?) {
        if (phase != Phase.OPEN) return
        val going = tabs.filter { it.id in ids && !it.isLeaving }
        if (going.isEmpty()) return
        updatePoses()
        tabs.removeAll(going.toSet())
        val fade = if (Motion.isOn) Glide.curve(0.24f, Curves.easeOut, onChange = ::changed, onEnd = {
            cards.removeAll(going.toSet())
            leave(going.last())
        }) else null
        for (card in going) {
            keepPicture(card)
            card.isLeaving = true
            if (fade == null) continue
            card.start(fade, Pose().apply {
                set(card.pose)
                width *= 0.8f
                height *= 0.8f
                scale *= 0.8f
                alpha = 0f
            })
        }
        if (tabs.isNotEmpty()) {
            val closing = Glide.spring(Spring(0.34f), onChange = ::changed)
            for (card in tabs) card.start(closing)
            measureCards()
            lookAt(tabs.indexOfFirst { it.id == showing }.takeIf { it >= 0 } ?: tabs.lastIndex)
            access.invalidateRoot()
            post { closeTabs(ids, showing) }
        } else {
            closingLast += ids
        }
        if (fade == null) {
            cards.removeAll(going.toSet())
            leave(going.last())
        }
        changed()
    }

    // The tab's menu

    internal fun showMenu(card: TabCard) {
        val tab = workspace.state.value.tabs.firstOrNull { it.id == card.id } ?: return
        if (phase != Phase.OPEN || preview != null) return
        scroll.stop()
        Haptics.medium(this)
        updatePoses()
        preview = Preview(card, tab)
        changed()
    }

    private fun endPreview() {
        val preview = preview ?: return
        preview.end()
        preview.growth.stop()
        this.preview = null
        hideLayer()
    }

    private fun duplicate(tab: Tab) {
        val before = workspace.state.value.selectedTabId
        workspace.duplicateTab(tab.id)
        val copy = workspace.state.value.selectedTabId
        if (copy == null || copy == before) return
        thumbnails.image(tab.id)?.let { thumbnails.store(copy, it, persists = !tab.isPrivate) }
        refresh(workspace.state.value)
        close(copy)
    }

    /** The tile lifted over everything, larger, with its menu beside or under it. A tap on it opens the tab. */
    private inner class Preview(val card: TabCard, tab: Tab) {
        val to = Pose()
        private val dismissMenu: () -> Unit
        private var isEnding = false
        private var then: (() -> Unit)? = null
        val growth = SpringValue(0f) {
            blur = it.coerceIn(0f, 1f) * 0.6f
            changed()
        }

        init {
            val items = TabMenu.items(context, shell, tab, this@TabSwitcher, { run { duplicate(tab) } }, { run { requestClose(tab.id) } }) { ids, showing ->
                run { closeMany(ids, showing) }
            }
            val room = RectF(
                edges.bars.left + 12 * density, edges.bars.top + 12 * density,
                width - edges.bars.right - 12 * density, height - edges.bars.bottom - 12 * density,
            )
            val isBeside = room.width() > card.pose.width + 340 * density
            // A line of the menu, which grows with the font, and room for the dividers and the gaps.
            val line = max(48 * density, 16 * density + TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 23f, resources.displayMetrics))
            val menuHeight = if (isBeside) 0f else items.count { !it.isDivider } * line + 62 * density
            val shape = card.pose.height / max(card.pose.width, 1f)
            val wide = min(390 * density, card.pose.width * if (isBeside) 1f else 1.3f).coerceAtMost(room.width())
            to.set(card.pose)
            to.height = min(min(440 * density, wide * shape), max(140 * density, room.height() - menuHeight))
            to.width = wide
            to.x = card.pose.x.coerceIn(room.left + wide / 2, room.right - wide / 2)
            to.y = card.pose.y.coerceIn(room.top + to.height / 2, max(room.top + to.height / 2, room.bottom - menuHeight - to.height / 2))
            to.caption = 0f
            to.cross = 0f
            to.dim = 0f
            showLayer()
            growth.animateTo(1f, Spring(0.35f, 0.15f), threshold = 0.001f)
            val at = IntArray(2).also(::getLocationInWindow)
            val area = RectF(to.left + at[0], to.top + at[1], to.right + at[0], to.bottom + at[1])
            dismissMenu = com.levochkaa.openarc.ui.kit.Menus.show(
                context, area, items, isBeside = isBeside,
                onAreaClick = { run { close(card.id) } }, onDismiss = ::end,
            )
        }

        /** Where the tile is now. */
        fun pose() = Pose().apply { mix(card.pose, to, growth.value) }

        /** After the menu is gone and the tile is on its way back. */
        private fun run(action: () -> Unit) {
            then = action
            end()
        }

        fun end() {
            val action = then
            then = null
            if (!isEnding) {
                isEnding = true
                dismissMenu()
                growth.animateTo(0f, Spring(0.25f), threshold = 0.002f) {
                    if (preview !== this) return@animateTo
                    preview = null
                    blur = 0f
                    if (phase == Phase.OPEN) hideLayer()
                }
            }
            action?.invoke()
        }
    }

    // Layouts

    private fun setGrid(isGrid: Boolean, glide: Glide, index: Int = focusedIndex()) {
        if (isGrid == this.isGrid) return
        updatePoses()
        for (card in tabs) card.start(glide)
        scroll.stop()
        this.isGrid = isGrid
        measureCards()
        lookAt(index)
        restoreOrder()
        access.invalidateRoot()
        // With animations off the glide has already ended.
        if (glide.share == 1f) settled()
    }

    /** Two fingers on the page, before anything is open, or on the cards. The numbers are in this view's pixels. */
    fun beginPinch(x: Float, y: Float, isDrag: Boolean = false) {
        if (phase == Phase.OPEN) return beginLayoutPinch(x, y)
        start {
            val state = begin() ?: return@start
            val current = currentIndex(state)
            lookAt(current)
            page = tabs[current].also { it.live = stage?.pagePicture }
            phase = Phase.PINCHING
            stage?.setBarShare(0f, keepsMaterial = true)
            beginZoom(current, withNeighbors = true)
            zoom?.track(PagePinch(current, tabs.size, x, y, isDrag))
        }
    }

    fun pinch(scale: Float, x: Float, y: Float) {
        if (phase != Phase.PINCHING) return
        val pinch = zoom?.pinch ?: return moveLayoutPinch(scale)
        pinch.update(scale, x, y, width.toFloat(), height.toFloat(), density, direction)
    }

    /** One finger takes the page up out of the bar. */
    fun drag(x: Float, y: Float) {
        if (phase == Phase.PINCHING) zoom?.pinch?.drag(x, y, width.toFloat(), height.toFloat(), density, direction)
    }

    fun endDrag(opens: Boolean) {
        if (pending != null) return closeInstantly()
        val zoom = zoom
        if (phase == Phase.PINCHING && zoom != null) letGo(if (opens) null else zoom.index)
    }

    fun endPinch(cancelled: Boolean) {
        // Let go before the first layout.
        if (pending != null) return closeInstantly()
        if (phase != Phase.PINCHING) return
        val pinch = zoom?.pinch ?: return endLayoutPinch(cancelled)
        letGo(pinch.destination(cancelled))
    }

    private fun letGo(target: Int?) {
        phase = if (target == null) Phase.OPENING else Phase.LEAVING
        leavingSince = SystemClock.uptimeMillis()
        settleZoom(target)
    }

    private var pinchIndex = 0
    private var pinchProgress = 0f

    private fun beginLayoutPinch(x: Float, y: Float) {
        if (tabs.isEmpty()) return
        scroll.stop()
        phase = Phase.PINCHING
        pinchIndex = if (isGrid) cardAt(x, y)?.let(tabs::indexOf) ?: nearest(x, y) else focusedIndex()
        pinchProgress = 0f
        baseX = x
        baseY = y
    }

    private fun moveLayoutPinch(scale: Float) {
        pinchProgress = max(0f, if (isGrid) (scale - 1) / 0.72f else (1 - scale) / 0.52f)
        baseScale = 1 + (if (isGrid) 0.36f else -0.32f) * tanh(pinchProgress)
        changed()
    }

    private fun endLayoutPinch(cancelled: Boolean) {
        phase = Phase.OPEN
        val from = baseScale
        val commits = !cancelled && pinchProgress >= 0.5f
        var glide: Glide? = null
        val settle = Glide.spring(Spring(0.32f, 0.13f), onChange = {
            baseScale = lerp(from, 1f, glide?.share ?: 1f)
            changed()
        }, onEnd = ::settled)
        glide = settle
        if (!Motion.isOn) baseScale = 1f
        if (commits) {
            Haptics.light(this)
            if (isGrid) gridFocusY = tabs[pinchIndex].pose.y
            setGrid(!isGrid, settle, pinchIndex)
            showBar(1f, 0.32f)
            settings.tabLayout.value = if (isGrid) "grid" else "cards"
        }
        refresh(workspace.state.value)
        changed()
    }

    // The page over the cards

    /** The page and, while fingers hold it, its neighbors, over the cards. */
    private inner class Zoom(val index: Int, val withNeighbors: Boolean) {
        val motion = PageZoom()
        val poses = Array(3) { Pose() }
        val from = Array(3) { Pose() }
        var pinch: PagePinch? = null
        var settling: Glide? = null
        var blurring: Glide? = null
        var target: Int? = null
        private var frame: Choreographer.FrameCallback? = null

        /** On the way to the switcher, where every card goes to its own place. */
        val isOpening: Boolean get() = settling != null && target == null

        /** How far the next card of the row stands aside, in pixels. */
        private var aside = 0f
        private var asideFrom = 0f

        /**
         * How far the next card of the row has come to the front, 0 to 1. Among the others it loses its title meanwhile:
         * two icons over each other are brighter than the one left at the end.
         */
        private val nextShare: Float
            get() = if (isGrid || !withNeighbors || !isOpening || motion.neighbors > 0f) 0f else (5 * (settling?.share ?: 1f)).coerceIn(0f, 1f)
        private var nextCaption = 1f

        /** The card [side] places from the page, -1 to 1. One that never came in is only among the others. */
        fun card(side: Int): TabCard? = when {
            side == 0 -> tabs.getOrNull(index)
            !withNeighbors || isOpening && motion.neighbors == 0f -> null
            else -> tabs.getOrNull(index + side)
        }

        fun settle(target: Int?) {
            stopTracking()
            // On its way the other direction, if the page turns back.
            settling?.cancel()
            blurring?.cancel()
            this.target = target
            for (side in 0..2) from[side].set(poses[side])
            asideFrom = aside
        }

        /**
         * A neighbor beside the page is not also among the cards behind it. In the row the next card lies over this one,
         * but the page under the fingers is on top of all: the next card stands aside, and slides over it at the end.
         */
        fun makeRoom(index: Int, pose: Pose) {
            if (!withNeighbors || abs(index - this.index) != 1) return
            pose.alpha *= 1 - motion.neighbors
            if (isGrid || index < this.index) return
            aside = if (isOpening) asideFrom * (1 - (settling?.share ?: 1f)) else pose.clearanceFrom(poses[1], 8 * density, painter.isRtl)
            pose.x += aside * direction
            nextCaption = pose.caption
            pose.caption *= 1 - nextShare
        }

        /** The next card of the row comes to the front before it slides over the page, and out of the blur as it does. */
        fun drawNext(canvas: Canvas) {
            if (nextShare == 0f) return
            val next = tabs.getOrNull(index + 1) ?: return
            scratch.set(next.pose)
            scratch.alpha *= nextShare
            scratch.caption = nextCaption
            draw(canvas, next, scratch)
        }

        fun track(pinch: PagePinch) {
            this.pinch = pinch
            // Fingers held still send no events, and the pause itself brings the neighbors in.
            frame = object : Choreographer.FrameCallback {
                override fun doFrame(now: Long) {
                    if (frame !== this) return
                    motion.follow(pinch, (now % 1_000_000_000_000L) / 1e9f)
                    setDistance(1 - motion.progress)
                    changed()
                    Choreographer.getInstance().postFrameCallback(this)
                }
            }
            frame?.let(Choreographer.getInstance()::postFrameCallback)
        }

        fun stopTracking() {
            frame = null
            pinch = null
        }

        fun end() {
            stopTracking()
            settling?.cancel()
            blurring?.cancel()
        }

        fun update() {
            for (side in -1..1) {
                if (card(side) == null) continue
                val pose = poses[side + 1]
                val settling = settling
                if (settling == null) {
                    zoomPose(side, motion.progress, motion.shift, motion.neighbors, motion.verticalOffset, pose)
                    continue
                }
                val target = target
                if (target != null) zoomPose(side, 0f, (index - target).toFloat(), if (target == index) 0f else 1f, 0f, scratch)
                else selectorPose(side, scratch)
                pose.mix(from[side + 1], scratch, settling.share)
            }
        }

        private fun selectorPose(side: Int, pose: Pose) {
            place(index + side, pose)
            // The page's tile keeps its title, which is drawn there.
            if (isGrid && side == 0) pose.caption = 0f
        }
    }

    /** 1 with the page full, 0 with it in its place: the cards behind it are larger and out of focus. */
    private fun setDistance(distance: Float) {
        if (!Motion.isOn) return
        blur = 0.58f * distance
        baseScale = if (isGrid) 1 + 0.085f * distance else 1f
        baseX = width / 2f
        baseY = height / 2f
    }

    private fun beginZoom(index: Int, withNeighbors: Boolean, progress: Float = 0f) {
        clearing?.cancel()
        zoom = Zoom(index, withNeighbors).apply {
            if (progress == 1f) {
                updatePoses()
                poses[1].set(tabs[index].pose)
                poses[1].caption = 0f
            } else {
                zoomPose(0, 0f, 0f, 0f, 0f, poses[1])
            }
        }
        if (progress == 0f) setDistance(1f)
        changed()
    }

    /** To [target]'s page, or to the page's place among the cards. */
    private fun settleZoom(target: Int?) {
        val zoom = zoom ?: return
        val index = zoom.index
        zoom.settle(target)
        if (target != null) {
            val id = tabs[target].id
            if (workspace.state.value.selectedTabId != id) {
                if (target == index) workspace.selectTab(id) else workspace.selectTabInPlace(id)
            }
            stage?.willLand(id)
        }
        val fromBlur = blur
        val fromScale = baseScale
        val toScale = if (target != null && isGrid && Motion.isOn) 1.085f else 1f
        // Out of sight while the page followed the fingers, the bar comes back as the tabs' own.
        val fromBar = if (target == null && stage?.isBarHidden == true) 1f else barShare
        val step = {
            val share = zoom.settling?.share ?: 0f
            baseScale = lerp(fromScale, toScale, share)
            baseX = width / 2f
            baseY = height / 2f
            setBar(lerp(fromBar, if (target == null) 1f else 0f, share.coerceIn(0f, 1f)), target != null || isGrid)
            changed()
        }
        val end = {
            if (target == null) endZoom() else finish()
        }
        zoom.blurring = Glide.curve(0.32f, if (target == null) Curves.easeOut else Curves.easeIn, onChange = {
            blur = lerp(fromBlur, if (target == null || !Motion.isOn) 0f else 1f, zoom.blurring?.share ?: 0f)
            changed()
        })
        if (!Motion.isOn) return end()
        zoom.settling = if (target != null && target != index) {
            Glide.curve(0.54f, Curves.cubic(0.16f, 0.78f, 0.29f, 1f), onChange = step, onEnd = end)
        } else {
            Glide.spring(Spring(0.24f), onChange = step, onEnd = end)
        }
    }

    private fun endZoom() {
        zoom?.end()
        zoom = null
        page = null
        blur = 0f
        baseScale = 1f
        setBar(1f, isGrid)
        opened()
    }

    /** The page [side] places away while it is [progress] of the way to its card. */
    private fun zoomPose(side: Int, progress: Float, shift: Float, neighbors: Float, vertical: Float, pose: Pose) {
        val scale = 1 - PagePinch.SHRINK * progress
        val full = PagePinch.stride(1f, width.toFloat(), density)
        val stride = PagePinch.stride(scale, width.toFloat(), density)
        // A neighbor starts full size a window away and shrinks into the moving row.
        val reveal = if (side == 0) 1f else neighbors
        val size = lerp(1f, scale, reveal)
        pose.x = width / 2f + (side * lerp(full, stride, reveal) + shift * stride * reveal) * direction
        pose.y = height / 2f + vertical * reveal
        pose.width = width * size
        pose.height = height * size
        pose.radius = min(1f, progress * 6) * (if (isGrid) TabGrid.RADIUS else TabRow.RADIUS) * density
        pose.angle = 0f
        pose.scale = 1f
        pose.alpha = 1f
        pose.caption = 0f
        pose.name = 0f
        pose.dim = 0f
        pose.shadow = 1f
        pose.tile = if (isGrid) 1f else 0f
        pose.cross = 0f
        pose.titleRoom = Float.MAX_VALUE
    }

    // Drawing

    override fun onDraw(canvas: Canvas) {
        if (tabs.isEmpty() && cards.isEmpty()) return
        val zoom = zoom
        // First, as the cards make room for the page.
        zoom?.update()
        updatePoses()
        val isBlurred = blur > 0.01f && Motion.isOn && canvas.isHardwareAccelerated && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            GlassLevel.current <= GlassLevel.BLUR
        if (isBlurred) {
            drawBlurred(canvas)
        } else {
            canvas.withSave {
                if (baseScale != 1f) scale(baseScale, baseScale, baseX, baseY)
                drawCards(this)
            }
        }
        if (blur > 0f) canvas.drawColor((0.36f * blur * 255).roundToInt() shl 24)
        if (isGrid) drawTopShade(canvas)
        if (zoom == null) return
        // The title of the page's place is sharp while the other tiles are out of focus.
        if (isGrid && zoom.settling != null && zoom.target == null) draw(canvas, tabs[zoom.index], tabs[zoom.index].pose, showsPage = false)
        for (side in if (zoom.isOpening && !isGrid) ROW_ORDER else PAGE_ON_TOP) zoom.card(side)?.let { draw(canvas, it, zoom.poses[side + 1]) }
        zoom.drawNext(canvas)
    }

    /** Keeps the clock readable over light pictures scrolled under it. */
    private fun drawTopShade(canvas: Canvas) {
        val top = edges.bars.top.toFloat()
        val share = (scroll.offset / (24 * density)).coerceIn(0f, 1f)
        if (top <= 0f || share == 0f) return
        val bottom = top + 24 * density
        if (topShadeHeight != bottom) {
            topShadeHeight = bottom
            topShade.shader = LinearGradient(
                0f, 0f, 0f, bottom, intArrayOf(0xB3000000.toInt(), 0x99000000.toInt(), 0), floatArrayOf(0f, top / bottom, 1f), Shader.TileMode.CLAMP,
            )
        }
        topShade.alpha = (share * 255).roundToInt()
        canvas.drawRect(0f, 0f, width.toFloat(), bottom, topShade)
    }

    @androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
    private fun drawBlurred(canvas: Canvas) {
        if (isBaseOld) {
            isBaseOld = false
            base.setPosition(0, 0, width, height)
            val recording = base.beginRecording(width, height)
            background.draw(recording)
            drawCards(recording)
            base.endRecording()
        }
        // A narrow blur fades in over the sharp cards.
        val blurred = blurred ?: return
        val radius = 24 * density * blur
        blurred.setBlur(max(radius, NARROW)) { RenderEffect.createBlurEffect(it, it, Shader.TileMode.CLAMP) }
        blurred.alpha = min(radius / NARROW, 1f)
        blurred.record(width, height) { it.drawRenderNode(base).let { true } }
        canvas.withSave {
            if (baseScale != 1f) scale(baseScale, baseScale, baseX, baseY)
            if (blurred.alpha < 1) drawRenderNode(base)
            blurred.draw(this)
        }
    }

    private fun drawCards(canvas: Canvas) {
        val zoom = zoom
        val lifted = preview?.card
        for (index in cards.indices) {
            val card = cards[index]
            if (card.isFlying || card === page && zoom == null) continue
            val isPage = zoom != null && card === tabs.getOrNull(zoom.index)
            if (isPage && !isGrid) continue
            // The layer draws the lifted tile whole, and onDraw the title of a page on its way in.
            if (card === lifted || isPage && zoom.settling != null && zoom.target == null) continue
            draw(canvas, card, card.pose, showsPage = !isPage)
        }
        // The page is on top of what does not fly over it.
        page?.takeIf { zoom == null }?.let { draw(canvas, it, it.pose) }
    }

    private fun draw(canvas: Canvas, card: TabCard, pose: Pose, showsPage: Boolean = true) {
        painter.bounds(pose, shown)
        val ahead = if (isGrid) height * AHEAD else width * 0.5f
        if (shown.right < -ahead || shown.left > width + ahead || shown.bottom < -ahead || shown.top > height + ahead) return
        if (!isGrid && !card.isLeaving && !card.isFlying && card !== page && row.isBuried(tabs.indexOf(card), position)) return
        val picture = card.live ?: thumbnails.image(card.id)
        if (shown.right < 0 || shown.left > width || shown.bottom < 0 || shown.top > height) return
        painter.draw(
            canvas, card, pose, picture, favicons.iconOnDark(card.entry.url), thumbnails.isLoading(card.id), showsPage,
            isFocused = access.isFocused(card), hidden = hidden(card, pose),
        )
    }

    /** In the row the next card covers most of this one: drawn whole, the cards under each other filled the screen many times over. */
    private fun hidden(card: TabCard, pose: Pose): Float {
        if (isGrid || isAnimating || pose !== card.pose || access.isFocused(card)) return 0f
        val front = tabs.getOrNull(tabs.indexOf(card) + 1) ?: return 0f
        return if (front.isFlying || front.isLeaving) 0f else pose.hiddenUnder(front.pose, painter.isRtl)
    }

    /** Over the bar: cards on their way to or from its stack, and the tile whose menu is open. */
    private inner class FlightLayer(context: Context) : View(context) {
        init {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }

        override fun onDraw(canvas: Canvas) {
            if (cards.isEmpty()) return
            updatePoses()
            preview?.let {
                scratch.mix(it.card.pose, it.to, it.growth.value)
                draw(canvas, it.card, scratch)
                return
            }
            val page = page ?: return
            val line = stackTop
            val index = tabs.indexOf(page)
            // Older tabs fly under the page, which is itself under the bar, so its shape is cut out of them down to the bar.
            canvas.withSave {
                flightHole.rewind()
                flightHole.addRoundRect(
                    page.pose.left, page.pose.top, page.pose.right, page.pose.bottom, page.pose.radius, page.pose.radius, Path.Direction.CW,
                )
                flightAbove.rewind()
                flightAbove.addRect(0f, -height.toFloat(), width.toFloat(), line, Path.Direction.CW)
                flightHole.op(flightAbove, Path.Op.INTERSECT)
                clipOutPath(flightHole)
                for (i in 0 until index) draw(this, tabs[i], tabs[i].pose)
            }
            for (i in index + 1 until tabs.size) draw(canvas, tabs[i], tabs[i].pose)
        }
    }

    /** Where cards come out over the page's card: the top of the bar's stack. */
    private var stackTop = 0f

    private fun showLayer() {
        val stage = stage ?: return
        stackTop = min(stage.stackCard(0).run { y - height / 2 }, stage.stackCard(1).run { y - height / 2 }) - 4 * density
        if (layer.parent == null) stage.flights.addView(layer, com.levochkaa.openarc.ui.kit.frame())
        layer.invalidate()
    }

    private fun hideLayer() {
        (layer.parent as? android.view.ViewGroup)?.removeView(layer)
    }

    // The window

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        context.window.onEdges(this) {
            if (it.bars == edges.bars && it.fold == edges.fold) return@onEdges
            edges = it
            relayout()
        }
        val scope = context.activity.lifecycleScope
        watching = listOf(
            scope.launch { workspace.state.collect(::refresh) },
            scope.launch {
                settings.tabLayout.flow.collect {
                    if (phase != Phase.OPEN || prefersGrid == isGrid) return@collect
                    setGrid(prefersGrid, Glide.curve(0.28f, onChange = ::changed, onEnd = ::settled))
                    showBar(1f, 0.28f)
                }
            },
            scope.launch { thumbnails.changes.collect { changed() } },
            scope.launch { favicons.changes.collect { changed() } },
        )
    }

    override fun onDetachedFromWindow() {
        watching.forEach(Job::cancel)
        scroll.stop()
        zoom?.end()
        super.onDetachedFromWindow()
    }

    @SuppressLint("ClickableViewAccessibility") // The cards are virtual views, which take clicks in TabAccess.
    override fun onTouchEvent(event: MotionEvent): Boolean = touch.onTouch(event)

    /** The page under the chosen card gets the finger, all but the second tap of a double tap on the card. */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (phase == Phase.LEAVING && event.actionMasked == MotionEvent.ACTION_DOWN &&
            context.window.passesTouch(leavingSince)
        ) {
            post(::closeInstantly)
            return false
        }
        return super.dispatchTouchEvent(event)
    }

    /** Whether a finger may take the cards. */
    internal val takesTouches: Boolean get() = phase == Phase.OPEN && preview == null

    override fun onGenericMotionEvent(event: MotionEvent): Boolean = touch.onWheel(event) || super.onGenericMotionEvent(event)

    override fun dispatchHoverEvent(event: MotionEvent): Boolean = access.dispatchHoverEvent(event) || super.dispatchHoverEvent(event)

    override fun dispatchKeyEvent(event: KeyEvent): Boolean =
        phase == Phase.OPEN && (access.onKey(event) || access.dispatchKeyEvent(event)) || super.dispatchKeyEvent(event)

    override fun onFocusChanged(gainFocus: Boolean, direction: Int, previouslyFocusedRect: Rect?) {
        super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
        // Gaining the focus picks no card: that would scroll to it. The first arrow takes the one in the middle.
        if (!gainFocus) access.onFocusChanged(false, direction, previouslyFocusedRect)
    }

    override fun onInitializeAccessibilityEvent(event: AccessibilityEvent) {
        super.onInitializeAccessibilityEvent(event)
        if (event.eventType != AccessibilityEvent.TYPE_VIEW_SCROLLED) return
        event.itemCount = tabs.size
        event.fromIndex = focusedIndex()
        event.toIndex = event.fromIndex
    }

    override fun performAccessibilityAction(action: Int, arguments: android.os.Bundle?): Boolean {
        val by = when (action) {
            AccessibilityNodeInfo.ACTION_SCROLL_FORWARD -> 1
            AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD -> -1
            else -> return super.performAccessibilityAction(action, arguments)
        }
        if (phase != Phase.OPEN || !canScroll(by)) return false
        val page = if (isGrid) height * 0.6f else row.step
        scroll.settle((scroll.offset + by * page).coerceIn(0f, scroll.max))
        return true
    }

    internal fun canScroll(by: Int) = if (by > 0) scroll.offset < scroll.max - 1 else scroll.offset > 1

    /** Where a screen reader and the keyboard find the card; empty when it cannot be seen. */
    internal fun bounds(card: TabCard, out: Rect) {
        updatePoses()
        painter.bounds(card.pose, shown)
        shown.roundOut(out)
    }

    /** Older cards deep in the row show nothing of themselves. */
    internal fun isInReach(index: Int): Boolean = isGrid || index - position > -3.2f

    private companion object {
        /** Longer than any toast stays. */
        const val UNDO_TIME = 12_000L

        /** The bar's stack shows two cards. */
        const val HIDDEN_SLOT = 2

        /** How far beyond the grid's edges pictures are read, in the window's height. */
        const val AHEAD = 0.75f

        /** The narrowest blur of the cards, in pixels. */
        const val NARROW = 12f

        /** The page and its neighbors, the topmost last. */
        val PAGE_ON_TOP = intArrayOf(-1, 1, 0)
        val ROW_ORDER = intArrayOf(-1, 0, 1)
    }
}
