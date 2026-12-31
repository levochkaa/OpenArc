package com.levochkaa.openarc.ui.shell

import android.animation.Animator
import android.animation.TimeInterpolator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Outline
import android.graphics.Rect
import android.graphics.RectF
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import androidx.core.view.NestedScrollingParent3
import androidx.core.view.ViewCompat
import com.levochkaa.openarc.ui.kit.blockTouches
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassRim
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Where a panel is on its way between the bar and its place. All of it moves together. */
class PanelState(
    /** The panel's top edge in the window. */
    @JvmField var top: Float = 0f,
    /** [BarPanel.setShare]. */
    @JvmField var share: Float = 0f,
    /** 1 with the corners all round. */
    @JvmField var rounding: Float = 0f,
    /** How much of the panel's own glass shows instead of the bar's. */
    @JvmField var glass: Float = 0f,
    /** The bar's side controls on the panel's edge. */
    @JvmField var controls: Float = 1f,
    /** The page behind: 0 whole, 1 the card above search. */
    @JvmField var card: Float = 0f,
    /** Pixels the panel is held above its place. */
    @JvmField var lift: Float = 0f,
    /** Out of the floating bar: 0 as wide as the piece of glass it grows from, 1 the whole panel. */
    @JvmField var spread: Float = 1f,
) {
    fun set(other: PanelState) = blend(other, other, 0f)

    fun blend(from: PanelState, to: PanelState, by: Float) {
        top = lerp(from.top, to.top, by)
        share = lerp(from.share, to.share, by)
        rounding = lerp(from.rounding, to.rounding, by)
        glass = lerp(from.glass, to.glass, by)
        controls = lerp(from.controls, to.controls, by)
        card = lerp(from.card, to.card, by)
        lift = lerp(from.lift, to.lift, by)
        spread = lerp(from.spread, to.spread, by)
    }
}

/** How much of the way into the field the plus, and what is beside it in the capsule, takes to be gone. */
internal const val PLUS_SHARE = 0.3f

/**
 * A finger that lifts search out of the address's capsule puts a plus in its middle. Nothing there travels: what the
 * capsule holds is gone by [POINT] of the way, and only then the plus comes in.
 */
internal object PlusSwap {
    const val POINT = 0.35f

    fun isInMiddle(way: Float) = way > POINT

    fun beside(way: Float) = (1 - way / POINT).coerceIn(0f, 1f)

    fun middle(way: Float) = ((way - POINT) / 0.4f).coerceIn(0f, 1f)
}

/**
 * The glass that rises out of the bar and holds search or the page menu. It keeps one size and only slides, so neither
 * its blur nor its contents lay out while it moves. A finger drags it, or a list in it that has reached its end.
 */
@SuppressLint("ViewConstructor")
class PanelSurface(
    context: Context, val panel: BarPanel, private val bar: BarView, backdrop: GlassBackdrop, private val isSearch: Boolean,
    private val onMove: (PanelState) -> Unit,
) : FrameLayout(context), NestedScrollingParent3 {
    interface Host {
        /** The finger let go; true closes the panel. */
        fun released(closes: Boolean, velocity: Float)

        /** The finger that holds the panel is at [y] of the window. */
        fun dragged(y: Float)

        /** A finger comes down where the bar stands while the panel is still on its way there. */
        fun touchedBar()

        /** The highest the panel goes. */
        val highest: Float
    }

    var host: Host? = null

    /**
     * On its way out. The spring's end is too slow to see, and a quick second tap on New Tab comes while the panel still
     * lies over the bar: its field would take the focus and leave the keyboard to the page.
     */
    var isLeaving = false
    val state = PanelState()

    /** Where the panel rests open, in the window. */
    var restTop = 0f

    /** Where it closes to. */
    var barTop = 0f

    /** The floating bar's glass it grows out of, in the window; null out of the docked bar, which it is as wide as. */
    var source: RectF? = null
        set(value) {
            field = value
            glass.style = mixed(state.glass)
            radius = -1f
            controls.invalidate()
        }
    private val from = PanelState()
    private val to = PanelState()
    private val progress = SpringValue(1f, ::step)
    private var timed: Animator? = null

    /** Where the panel is opening to on its spring; nothing while it stands, closes or is held. */
    private var goal = Float.NaN
    private var onOpen: () -> Unit = {}
    private val glass = GlassView(context).apply { this.backdrop = backdrop }
    private val controls = object : View(context) {
        override fun onDraw(canvas: Canvas) = bar.drawSideControls(canvas)
    }

    /** The glass of the panel it turned out of; its own comes in as it opens. */
    internal var cameFrom: GlassStyle? = null

    /** Its glass belongs to the panel that took its place, and its contents fade over that one. */
    var isGhost = false
        set(value) {
            field = value
            if (value) glass.paneAlpha = 0f
        }
    private var radius = -1f
    private val shape = Rect()
    private val rimBounds = RectF()
    private val rim = GlassRim(resources.displayMetrics.density)

    /** What the panel's glass looks like now. */
    internal val style: GlassStyle get() = glass.style
    internal val clarity: Float get() = glass.clarity
    private var mixedShare = -1f
    private var mixedStyle = GlassStyle.barLight

    init {
        addView(glass, frame())
        addView(panel.view, frame(height = 0))
        addView(controls, frame(height = dp(72)))
        controls.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        blockTouches()
        clipToOutline = true
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                // The bottom corners hang below the window.
                if (source == null) outline.setRoundRect(0, 0, view.width, view.height + dp(40), max(radius, 0f))
                else outline.setRoundRect(shape, max(radius, 0f))
            }
        }
        glass.style = mixed(0f)
    }

    /** The height the panel's contents have; more than the open panel shows is under the keyboard. */
    var contentHeight: Int
        get() = panel.view.layoutParams.height
        set(value) {
            if (value == contentHeight) return
            panel.view.layoutParams = frame(height = max(value, 0))
        }

    fun place(change: PanelState.() -> Unit) {
        stop()
        state.change()
        apply()
    }

    private fun step(share: Float) {
        state.blend(from, to, share)
        if (isLeaving && source != null) {
            // The small glass hides neither the page's edges nor a dark panel's color: both are back before it lands.
            val left = (1 - share).coerceIn(0f, 1f)
            state.card = from.card * left * left
            state.glass = from.glass * left * left
        }
        apply()
    }

    private fun apply() {
        translationY = state.top
        panel.setLift(state.spread.coerceIn(0f, 1f), state.glass.coerceIn(0f, 1f))
        panel.setShare(state.share)
        source?.let(::shapeFrom) ?: round(dp(RADIUS) * state.rounding.coerceIn(0f, 1f))
        look()
        // The field's text takes the place of a name beside the plus, so that goes with the plus; under a finger the plus does.
        controls.alpha =
            (if (bar.panelTakesName) 1 - max(state.share / PLUS_SHARE, state.spread / PlusSwap.POINT) else state.controls).coerceIn(0f, 1f)
        onMove(state)
    }

    private fun round(radius: Float) {
        if (radius == this.radius) return
        this.radius = radius
        invalidateOutline()
    }

    /** It widens from the glass it grows out of; laid out over the whole window, it only uncovers more of itself. */
    private fun shapeFrom(source: RectF) {
        val spread = state.spread
        shape.set(
            lerp(source.left, 0f, spread).roundToInt(), 0, lerp(source.right, width.toFloat(), spread).roundToInt(),
            (lerp(source.bottom, height + dp(40f), spread) - state.top).roundToInt().coerceAtLeast(1),
        )
        radius = lerp(source.height() / 2, dp(RADIUS), spread.coerceIn(0f, 1f))
        invalidateOutline()
        // At the very end the bar's own glass, with its bent rim, takes over.
        if (isGhost) return
        glass.paneAlpha = if (isLeaving) (spread / LANDING).coerceIn(0f, 1f) else 1f
        bar.landing = 1 - glass.paneAlpha
        panel.capsuleMiddle?.let { controls.translationY = it - source.height() / 2 }
        invalidate()
    }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        val alpha = 1 - state.spread.coerceIn(0f, 1f)
        if (source == null || alpha <= 0f) return
        rimBounds.set(shape)
        rim.draw(canvas, rimBounds, radius, bar.rimColor, bar.rimLine, alpha * glass.paneAlpha)
    }

    /** The bar turned light or dark under the panel, as when a page that just showed reports its color. */
    fun shade() {
        panel.setBarDark(bar.looksDark)
        mixedShare = -1f
        look()
        controls.invalidate()
    }

    /** The glass turns into the bar's on the way down, and clears where the bar has none. */
    private fun look() {
        cameFrom?.let {
            // Its own blur the whole way, as in [mixed].
            glass.style = openGlass.toward(it, 1 - state.share.coerceIn(0f, 1f))
            return
        }
        val barShare = 1 - state.glass.coerceIn(0f, 1f)
        glass.style = mixed(1 - barShare * bar.materialAlpha)
        glass.clarity = barShare * (1 - bar.materialAlpha)
    }

    /** The open panel's glass: search has the system's look, the page menu the bar's. */
    private val openGlass: GlassStyle
        get() = when {
            !isSearch -> bar.shaded(GlassStyle.menuLight, GlassStyle.menuDark)
            context.isNight -> GlassStyle.panel
            else -> GlassStyle.panelLight
        }

    private fun mixed(share: Float): GlassStyle {
        if (share == mixedShare) return mixedStyle
        mixedShare = share
        // One blur the whole way: changing it makes the glass's effect again.
        mixedStyle = openGlass.toward(bar.glassStyle, 1 - share)
        return mixedStyle
    }

    private fun stop() {
        goal = Float.NaN
        progress.stop()
        timed?.cancel()
        timed = null
    }

    private val opened: PanelState.() -> Unit = {
        top = restTop
        share = 1f
        rounding = 1f
        glass = 1f
        controls = 0f
        if (isSearch) card = 1f
        lift = 0f
        spread = 1f
    }

    /**
     * The keyboard tells its height while search is on its way to the place it was expected to have: that way goes on
     * untouched, and to another place it turns with the speed it has.
     */
    fun open(spring: Spring = Spring(0.3f), onEnd: () -> Unit = {}) {
        onOpen = onEnd
        if (goal == restTop) return
        val speed = if (progress.isRunning && !goal.isNaN()) progress.velocity * (to.top - from.top) else 0f
        val arrive = {
            goal = Float.NaN
            onOpen()
        }
        go(spring, speed, arrive) {
            opened()
            goal = restTop
        }
    }

    /** At once, also when it was still on its way. */
    fun stand() = place(opened)

    /** On a curve: the page menu leaves the bar at full speed and slows all the way in. */
    fun open(seconds: Float, curve: TimeInterpolator) = run(seconds, curve, {}, opened)

    private val closed: PanelState.() -> Unit = {
        top = barTop
        share = 0f
        rounding = 0f
        glass = 0f
        controls = 1f
        card = 0f
        lift = 0f
        spread = 0f
    }

    fun close(spring: Spring, velocity: Float, onEnd: () -> Unit) {
        isLeaving = true
        go(spring, velocity, onEnd, closed)
    }

    fun close(seconds: Float, curve: TimeInterpolator, onEnd: () -> Unit) {
        isLeaving = true
        run(seconds, curve, onEnd, closed)
    }

    /** [velocity] is downward; one away from where the panel goes counts as none. */
    private fun go(spring: Spring, velocity: Float, onEnd: () -> Unit, change: PanelState.() -> Unit) {
        start(change)
        val way = to.top - from.top
        val distance = abs(way)
        progress.snapTo(0f)
        val pace = if (distance < 1) 0f else spring.withoutOvershoot(-1f, max(velocity / way, 0f))
        progress.animateTo(1f, spring, velocity = pace, threshold = 0.5f / max(distance, 1000f), onEnd = onEnd)
    }

    private fun run(seconds: Float, curve: TimeInterpolator, onEnd: () -> Unit, change: PanelState.() -> Unit) {
        start(change)
        if (!Motion.isOn) {
            state.set(to)
            apply()
            return onEnd()
        }
        timed = animate(seconds, curve, onEnd = onEnd, onChange = ::step)
    }

    private fun start(change: PanelState.() -> Unit) {
        stop()
        from.set(state)
        to.set(state)
        to.change()
    }

    // Dragging

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var velocity: VelocityTracker? = null
    private var downX = 0f
    private var downY = 0f
    private var isDragging = false
    private var isRefused = false
    private var dragTop = 0f

    /** The farthest the finger went in its present direction: a few pixels of jitter are not a turn. */
    private var turn = 0f
    private var goesUp = false

    override fun onInterceptTouchEvent(event: MotionEvent): Boolean = track(event)

    @SuppressLint("ClickableViewAccessibility") // Dragging has a tap outside and Back beside it.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        track(event)
        return true
    }

    private fun track(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (velocity == null) velocity = VelocityTracker.obtain()
                downX = event.rawX
                downY = event.rawY
                isDragging = false
                isRefused = false
            }
            MotionEvent.ACTION_MOVE -> {
                val dx = event.rawX - downX
                val dy = event.rawY - downY
                if (!isDragging && !isRefused && !isNested && max(abs(dx), abs(dy)) > slop) {
                    val x = event.x - dx - panel.view.left
                    val y = event.y - dy - panel.view.top
                    isDragging = abs(dy) > abs(dx) && panel.dragMovesPanel(x, y, dy > 0)
                    isRefused = !isDragging
                    if (isDragging) beginDrag()
                }
                addMovement(event)
                if (isDragging) drag(dy)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                addMovement(event)
                if (isDragging) {
                    isDragging = false
                    velocity?.computeCurrentVelocity(1000)
                    endDrag(
                        event.rawY - downY, velocity?.yVelocity ?: 0f, event.actionMasked == MotionEvent.ACTION_CANCEL,
                    )
                }
                velocity?.recycle()
                velocity = null
            }
        }
        return isDragging
    }

    /** The surface slides under the finger, so only the screen's coordinates are steady. */
    private fun addMovement(event: MotionEvent) {
        val copy = MotionEvent.obtain(event)
        copy.setLocation(event.rawX, event.rawY)
        velocity?.addMovement(copy)
        copy.recycle()
    }

    private var fingerY = 0f

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (isGhost) return false
        fingerY = event.y + translationY
        if (isLeaving) {
            if (event.actionMasked != MotionEvent.ACTION_DOWN || fingerY < barTop) return true
            val host = host ?: return true
            host.touchedBar()
            // On to the bar below.
            return false
        }
        return super.dispatchTouchEvent(event)
    }

    private fun beginDrag() {
        stop()
        dragTop = state.top
        turn = 0f
        goesUp = false
    }

    private fun drag(dy: Float) {
        val jitter = dp(6f)
        if (if (goesUp) dy > turn + jitter else dy < turn - jitter) goesUp = !goesUp
        turn = if (goesUp) min(turn, dy) else max(turn, dy)
        hold(if (dy >= 0) dragTop + dy else dragTop - resistance(-dy))
        host?.dragged(fingerY)
    }

    /** The panel under a finger at [top]: the page behind follows it. */
    private fun hold(top: Float) = place {
        this.top = top
        card = if (top <= restTop) 1f else 1 - ((top - restTop) / max(barTop - restTop, 1f)).coerceAtMost(1f)
        lift = max(restTop - top, 0f)
    }

    /** Up it gives about half the finger's way at first, less with each point, and never goes past its highest. */
    private fun resistance(value: Float): Float {
        val reach = dragTop - (host?.highest ?: 0f)
        return if (reach <= 0) 0f else min(Motion.rubberBand(value, height * 0.8f), reach)
    }

    private fun endDrag(dy: Float, velocity: Float, isCancelled: Boolean) {
        val density = resources.displayMetrics.density
        host?.released(!isCancelled && PanelRules.closes(isSearch, dy / density, velocity / density, goesUp), velocity)
    }

    // A list in the panel, past its end

    private var isNested = false
    private var nested = 0f

    override fun onStartNestedScroll(child: View, target: View, axes: Int, type: Int): Boolean =
        axes and ViewCompat.SCROLL_AXIS_VERTICAL != 0 && type == ViewCompat.TYPE_TOUCH && !isDragging

    override fun onNestedScrollAccepted(child: View, target: View, axes: Int, type: Int) {
        nested = 0f
    }

    override fun onNestedPreScroll(target: View, dx: Int, dy: Int, consumed: IntArray, type: Int) {
        // On the way back the panel returns to its place before the list scrolls.
        if (!isNested || type != ViewCompat.TYPE_TOUCH) return
        val back = if (nested > 0 && dy > 0) min(dy.toFloat(), nested) else if (nested < 0 && dy < 0) max(dy.toFloat(), nested) else return
        nested -= back
        consumed[1] = back.toInt()
        drag(nested)
    }

    override fun onNestedScroll(target: View, x: Int, y: Int, freeX: Int, freeY: Int, type: Int, consumed: IntArray) {
        if (freeY == 0 || type != ViewCompat.TYPE_TOUCH) return
        if (!isNested) {
            isNested = true
            beginDrag()
        }
        nested -= freeY
        consumed[1] += freeY
        drag(nested)
    }

    override fun onNestedScroll(target: View, x: Int, y: Int, freeX: Int, freeY: Int, type: Int) =
        onNestedScroll(target, x, y, freeX, freeY, type, IntArray(2))

    override fun onNestedPreFling(target: View, velocityX: Float, velocityY: Float): Boolean {
        if (!isNested || nested == 0f) return false
        isNested = false
        endDrag(nested, -velocityY, isCancelled = false)
        return true
    }

    override fun onStopNestedScroll(target: View, type: Int) {
        if (!isNested || type != ViewCompat.TYPE_TOUCH) return
        isNested = false
        endDrag(nested, 0f, isCancelled = false)
    }

    companion object {
        const val RADIUS = 36f

        /** The last of [PanelState.spread], over which the panel gives way to the bar's glass. */
        private const val LANDING = 0.08f
    }
}

internal object PanelRules {
    /**
     * Search closes when the finger last moved down, however little and even after it stopped; the page menu needs 80
     * dp or a flick. [velocity] is downward, dp a second.
     */
    fun closes(isSearch: Boolean, dy: Float, velocity: Float, goesUp: Boolean): Boolean =
        velocity > 500 || dy > (if (isSearch) 0 else 80) && !goesUp && velocity > -100

    /** Let go slowly, the panel takes longer the farther it has to go; flicked, it goes quicker, down to 0.24 s. */
    fun closingTime(distance: Float, velocity: Float): Float {
        val slow = (0.22f + distance / 1200).coerceIn(0.3f, 0.6f)
        val flick = ((velocity - 500) / 2000).coerceIn(0f, 1f)
        return slow - (slow - 0.24f) * flick
    }
}
