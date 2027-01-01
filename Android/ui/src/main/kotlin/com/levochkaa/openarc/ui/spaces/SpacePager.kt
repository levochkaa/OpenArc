package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.ViewConfiguration
import android.widget.FrameLayout
import com.levochkaa.openarc.data.Space
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

/** The Spaces side by side, one page each. A sideways swipe turns one page at a time. */
@SuppressLint("ViewConstructor")
internal class SpacePager(context: Context, private val makePage: (String) -> SpacePage) : FrameLayout(context) {
    /** The page in the middle became this Space's. */
    var onSelect: (String) -> Unit = {}

    /** Every frame of a move: how many pages each Space is from the middle, by its place in the list. */
    var onMove: () -> Unit = {}

    private var spaces = emptyList<Space>()
    private val pages = mutableMapOf<String, SpacePage>()
    var selectedId: String? = null
        private set

    /** How far the selected page is from its place, in pixels toward the leading end. */
    private val offset = SpringValue { place() }

    val current: SpacePage? get() = selectedId?.let(pages::get)

    val shownPages: Collection<SpacePage> get() = pages.values

    val isMoving: Boolean get() = isDragged || offset.isRunning

    fun distance(spaceId: String): Float =
        if (width == 0) 0f else (index(spaceId) - index(selectedId)) + offset.value / width

    private var handover: TitleHandover? = null

    /** As [distance] for a Space's name, which skips the pages between the one left and the one chosen. */
    fun titleDistance(spaceId: String): Float {
        val handover = handover ?: return distance(spaceId)
        return if (width == 0) 0f else handover.distance(spaceId, position) ?: HIDDEN
    }

    /** The page in the middle, by its place in the list. */
    private val position get() = index(selectedId) - offset.value / width

    private fun index(id: String?) = spaces.indexOfFirst { it.id == id }

    /** The Space nearest the middle. */
    val nearestId: String? get() = when {
        spaces.isEmpty() || width == 0 -> selectedId
        else -> spaces[(index(selectedId) - offset.value / width).roundToInt().coerceIn(spaces.indices)].id
    }

    fun update(spaces: List<Space>, selectedId: String?) {
        this.spaces = spaces
        // The last Space can go under the finger.
        if (spaces.isEmpty()) isDragged = false
        for (id in pages.keys.filter { id -> spaces.none { it.id == id } }) removeView(pages.remove(id))
        if (selectedId != this.selectedId) {
            // Chosen elsewhere: another window, a menu or a deleted Space.
            this.selectedId = selectedId
            handover = null
            if (!isDragged) offset.snapTo(0f)
        }
        place()
    }

    /** Slides to a Space from the strip or the menu. */
    fun select(id: String) {
        if (isDragged || id == selectedId || index(id) < 0) return
        settle(index(id), velocity = 0f)
    }

    private fun place() {
        if (width == 0) return
        val sign = if (isRtl) -1 else 1
        for (space in spaces) {
            val distance = distance(space.id)
            val page = pages[space.id]
            if (abs(distance) >= 1f) {
                // A Space comes back at the top of its list, so its page is not kept.
                if (page != null && !isMoving) removeView(pages.remove(space.id)) else page?.translationX = sign * distance * width
                continue
            }
            val shown = page ?: makePage(space.id).also {
                pages[space.id] = it
                addView(it, frame())
            }
            shown.translationX = sign * distance * width
        }
        onMove()
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        post { if (isMoving) place() else offset.snapTo(0f) }
    }

    // The finger

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var downX = 0f
    private var downY = 0f
    private var start = 0f
    private var isDragged = false
    private var tracker: VelocityTracker? = null

    override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                isDragged = false
            }
            MotionEvent.ACTION_MOVE -> {
                val dx = abs(event.x - downX)
                if (spaces.size > 1 && dx > slop && dx > abs(event.y - downY) * 1.2f) {
                    beginDrag(event)
                    return true
                }
            }
        }
        return false
    }

    private fun beginDrag(event: MotionEvent) {
        isDragged = true
        handover = null
        parent.requestDisallowInterceptTouchEvent(true)
        downX = event.x
        // A page caught while it settles goes on from where it is.
        start = offset.value
        offset.snapTo(start)
        tracker = VelocityTracker.obtain().apply { addMovement(event) }
    }

    @SuppressLint("ClickableViewAccessibility") // Nothing here clicks; TalkBack uses the strip and the menu.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (!isDragged) return true
        tracker?.addMovement(event)
        val sign = if (isRtl) -1 else 1
        when (event.actionMasked) {
            MotionEvent.ACTION_MOVE -> {
                val raw = start + sign * (event.x - downX)
                val upper = index(selectedId) * width.toFloat()
                val lower = -(spaces.size - 1 - index(selectedId)) * width.toFloat()
                val limit = dp(120f)
                offset.snapTo(
                    when {
                        raw > upper -> upper + Motion.rubberBand(raw - upper, limit)
                        raw < lower -> lower - Motion.rubberBand(lower - raw, limit)
                        else -> raw
                    },
                )
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                val tracker = tracker?.apply { computeCurrentVelocity(1000) }
                val velocity = if (event.actionMasked == MotionEvent.ACTION_UP) sign * (tracker?.xVelocity ?: 0f) else 0f
                tracker?.recycle()
                this.tracker = null
                isDragged = false
                // Released past half a page, counting the flick, it turns one page and never past those in view.
                val moved = -offset.value / width
                val projected = (-(offset.value + velocity * 0.15f) / width).roundToInt().toFloat()
                val step = if (event.actionMasked == MotionEvent.ACTION_UP) projected.coerceIn(floor(moved), ceil(moved)).toInt() else 0
                settle((index(selectedId) + step).coerceIn(0, spaces.size - 1), velocity)
            }
        }
        return true
    }

    private fun settle(target: Int, velocity: Float) {
        val from = index(selectedId)
        var distance = offset.value
        val leaving = spaces.minByOrNull { abs(titleDistance(it.id)) }
        handover = if (width == 0 || leaving == null) null
        else TitleHandover(leaving.id, spaces[target].id, titleDistance(leaving.id), position, target)
        if (target != from) {
            // The pages stay where they are while the Space under them changes.
            distance += (target - from) * width
            selectedId = spaces[target].id
        }
        offset.stop()
        offset.snapTo(distance)
        // After a frame of the end the pages out of sight go.
        offset.animateTo(0f, SETTLE, velocity) { place() }
        if (target != from) onSelect(spaces[target].id)
    }

    private companion object {
        val SETTLE = Spring(0.2f)

        /** Farther than any name shows. */
        const val HIDDEN = 1f
    }
}
