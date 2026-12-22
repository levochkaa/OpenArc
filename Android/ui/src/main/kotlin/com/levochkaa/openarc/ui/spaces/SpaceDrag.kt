package com.levochkaa.openarc.ui.spaces

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import android.view.Choreographer
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.core.view.isVisible
import androidx.recyclerview.widget.RecyclerView
import com.levochkaa.openarc.data.DropPosition
import com.levochkaa.openarc.data.SidebarRow
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.text
import kotlin.math.hypot

/** Where rows may land and landing there: the workspace's rules. */
internal interface DropRules {
    fun canDrop(rowIds: List<String>, anchorId: String, position: DropPosition): Boolean

    fun drop(rowIds: List<String>, anchorId: String, position: DropPosition): Boolean

    /** At the end of Today, under the last row. */
    fun dropBelow(rowIds: List<String>, spaceId: String): Boolean

    /** The finger let go or the drag was cancelled: the list may change again. */
    fun onDragEnd()
}

/**
 * Holding a row of a [SpacePage]: the menu opens at once, and moving on turns it into a drag. While it goes, a tap of
 * another finger adds a row, the list's ends scroll it, and staying over a closed folder opens it for the drag alone.
 */
internal class SpaceDrag(private val page: SpacePage, private val actions: SpacePage.Actions) {
    private enum class Phase { IDLE, PRESSED, HELD, DRAGGING, LANDING }

    private sealed interface Target {
        data class Beside(val anchor: SidebarRow, val position: DropPosition) : Target

        data object Below : Target
    }

    private val slop = ViewConfiguration.get(page.context).scaledTouchSlop
    private var phase = Phase.IDLE
    private var downX = 0f
    private var downY = 0f
    private var x = 0f
    private var y = 0f
    private var pressed: SpaceRow? = null
    private var closeMenu: () -> Unit = {}

    /** In the list's order. */
    private var rowIds = emptyList<String>()
    private var target: Target? = null

    /** Folders the drag opened; they close when it ends. */
    private var expanded = emptySet<String>()
    private var added: SpaceRow? = null

    val isDragging: Boolean get() = phase == Phase.DRAGGING
    val isHolding: Boolean get() = phase == Phase.HELD || phase == Phase.DRAGGING || phase == Phase.LANDING

    fun alpha(rowId: String) = if (isHolding && rowId in rowIds) 0.35f else 1f

    // Touch

    private val hold = Runnable { startHold() }

    /** True when the list must not see the event. */
    fun onTouch(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (phase == Phase.LANDING) return true
                downX = event.x
                downY = event.y
                pressed = rowAt(event.x, event.y)
                // A list still gliding stops under the finger and no row is meant.
                if (pressed != null && page.list.scrollState == RecyclerView.SCROLL_STATE_IDLE) {
                    phase = Phase.PRESSED
                    page.postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
                }
            }
            MotionEvent.ACTION_MOVE -> {
                x = event.x
                y = event.y
                val hasMoved = hypot(x - downX, y - downY) > slop
                when (phase) {
                    Phase.PRESSED -> if (hasMoved) release()
                    Phase.HELD -> if (hasMoved && actions.canEdit) startDrag()
                    Phase.DRAGGING -> move()
                    else -> {}
                }
            }
            MotionEvent.ACTION_POINTER_DOWN -> when (phase) {
                Phase.PRESSED -> release()
                Phase.DRAGGING -> added = rowAt(event.getX(event.actionIndex), event.getY(event.actionIndex))
                else -> {}
            }
            MotionEvent.ACTION_POINTER_UP -> if (phase == Phase.DRAGGING) {
                // The first finger carries the rows.
                if (event.actionIndex == 0) cancel() else added?.row?.let(::add)
                added = null
            }
            MotionEvent.ACTION_UP -> when (phase) {
                Phase.PRESSED -> release()
                Phase.HELD -> endHold()
                Phase.DRAGGING -> drop()
                else -> {}
            }
            MotionEvent.ACTION_CANCEL -> if (phase == Phase.PRESSED) release() else cancel()
        }
        return isHolding || phase == Phase.LANDING
    }

    private fun rowAt(x: Float, y: Float): SpaceRow? =
        if (y < page.list.paddingTop || y > page.height - page.list.paddingBottom) null
        else page.list.findChildViewUnder(x, y) as? SpaceRow

    private fun release() {
        page.removeCallbacks(hold)
        phase = Phase.IDLE
        pressed = null
    }

    private fun startHold() {
        val view = pressed ?: return
        val row = view.row ?: return
        phase = Phase.HELD
        x = downX
        y = downY
        page.parent.requestDisallowInterceptTouchEvent(true)
        // The row under the finger lets go of its press.
        val now = SystemClock.uptimeMillis()
        val end = MotionEvent.obtain(now, now, MotionEvent.ACTION_CANCEL, downX, downY, 0)
        page.passTouch(end)
        end.recycle()
        Haptics.medium(page)
        closeMenu = actions.onMenu(row, view)
    }

    private fun endHold() {
        phase = Phase.IDLE
        pressed = null
        actions.drops.onDragEnd()
    }

    // Dragging

    private fun startDrag() {
        val view = pressed ?: return
        val row = view.row ?: return
        closeMenu()
        phase = Phase.DRAGGING
        rowIds = listOf(row.id)
        lift.start(view)
        dim()
        move()
        Choreographer.getInstance().postFrameCallback(scroller)
    }

    /** Adds a row and puts all in the list's order; one inside a dragged folder already goes with it. */
    private fun add(row: SidebarRow) {
        if (row.id in rowIds || rowIds.size >= MAX_ROWS) return
        val rows = page.entries.mapNotNull { (it as? SpacePage.Entry.Row)?.row }
        val parents = rows.associate { it.id to it.parentId }
        fun isInside(id: String, folders: Collection<String>) =
            generateSequence(parents[id]) { parents[it] }.take(parents.size).any { it in folders }
        if (isInside(row.id, rowIds)) return
        val wanted = rowIds.filterNot { isInside(it, listOf(row.id)) } + row.id
        rowIds = rows.map { it.id }.filter { it in wanted }
        Haptics.selection(page)
        lift.count(rowIds.size)
        dim()
        move()
    }

    private val SidebarRow.parentId: String?
        get() = when (this) {
            is SidebarRow.Page -> folderId
            is SidebarRow.Folder -> parentId
        }

    private fun dim() {
        for (index in 0 until page.list.childCount) {
            val view = page.list.getChildAt(index) as? SpaceRow ?: continue
            view.alpha = alpha(view.row?.id.orEmpty())
        }
    }

    private fun move() {
        lift.moveTo(y)
        val new = target(y)
        if (new != target) {
            target = new
            showTarget()
            if (new != null) Haptics.selection(page)
        }
        hover(y)
    }

    fun onScrolled() {
        if (phase == Phase.DRAGGING) move()
    }

    /** The upper and lower quarters of a folder and the halves of a page are beside it; a folder's middle is inside. */
    private fun place(y: Float): Pair<SpaceRow, DropPosition>? {
        val list = page.list
        val view = list.findChildViewUnder(list.width / 2f, y) ?: return null
        val row = if (view is SpaceRow) view else {
            // The line above Today: before its first row.
            val next = list.findViewHolderForAdapterPosition(list.getChildAdapterPosition(view) + 1)?.itemView as? SpaceRow
            return next?.let { it to DropPosition.BEFORE }
        }
        val share = (y - row.top) / row.height
        val position = when {
            row.row is SidebarRow.Folder && share in 0.25f..0.75f -> DropPosition.INSIDE
            share < 0.5f -> DropPosition.BEFORE
            else -> DropPosition.AFTER
        }
        return row to position
    }

    private fun target(y: Float): Target? {
        val (view, position) = place(y) ?: run {
            val last = page.list.getChildAt(page.list.childCount - 1)
            return Target.Below.takeIf { last == null || y >= last.bottom }
        }
        val row = view.row ?: return null
        return Target.Beside(row, position).takeIf { actions.drops.canDrop(rowIds, row.id, position) }
    }

    // What shows the place

    private val line = View(page.context).apply {
        background = rounded(BLUE, dp(1f))
        isVisible = false
        page.addView(this, frame(height = dp(2)))
    }

    private fun showTarget() {
        val current = target
        var lineY: Float? = null
        var depth = 0
        for (index in 0 until page.list.childCount) {
            val view = page.list.getChildAt(index) as? SpaceRow ?: continue
            val isTarget = current is Target.Beside && view.row?.id == current.anchor.id
            view.isDropTarget = isTarget && current.position == DropPosition.INSIDE
            if (!isTarget || current.position == DropPosition.INSIDE) continue
            depth = current.anchor.depth
            lineY = if (current.position == DropPosition.BEFORE) view.top.toFloat() else bottom(index, current.anchor)
        }
        if (current == Target.Below) lineY = page.list.getChildAt(page.list.childCount - 1)?.bottom?.toFloat()
        line.isVisible = lineY != null
        if (lineY == null) return
        line.translationY = lineY - dp(1f)
        val params = line.layoutParams as FrameLayout.LayoutParams
        params.marginStart = page.dp(20 + SpaceRow.INDENT * depth)
        params.marginEnd = page.dp(20)
        line.requestLayout()
    }

    /** A row after an open folder goes under everything the folder shows. */
    private fun bottom(index: Int, anchor: SidebarRow): Float {
        var last = index
        while (((page.list.getChildAt(last + 1) as? SpaceRow)?.row?.depth ?: -1) > anchor.depth && anchor is SidebarRow.Folder) last++
        return page.list.getChildAt(last).bottom.toFloat()
    }

    private fun dp(value: Float) = page.dp(value)

    // Folders open under a drag that stays

    private var hovered: String? = null
    private val open = Runnable { openHovered() }

    private fun hover(y: Float) {
        val (view, position) = place(y) ?: (null to null)
        val folder = view?.row as? SidebarRow.Folder
        val id = folder?.id.takeIf {
            position == DropPosition.INSIDE && folder?.isExpanded == false && actions.drops.canDrop(rowIds, folder.id, DropPosition.INSIDE)
        }
        if (id == hovered) return
        page.removeCallbacks(open)
        hovered = id
        if (id != null) page.postDelayed(open, HOVER)
    }

    private fun openHovered() {
        val id = hovered ?: return
        // A list in the middle of a change opens the folder a moment later.
        if (page.list.hasPendingAdapterUpdates() || page.list.isAnimating) {
            page.postDelayed(open, 50)
            return
        }
        hovered = null
        expanded = expanded + id
        val sidebar = actions.rows(page.spaceId, expanded)
        Haptics.light(page)
        page.show(sidebar)
        page.list.post { if (phase == Phase.DRAGGING) move() }
    }

    // The ends of the list scroll it, faster toward the edge

    private val scroller = object : Choreographer.FrameCallback {
        private var last = 0L

        override fun doFrame(now: Long) {
            if (phase != Phase.DRAGGING) {
                last = 0
                return
            }
            val seconds = if (last == 0L) 0f else ((now - last) / 1e9f).coerceAtMost(0.05f)
            last = now
            val top = page.list.paddingTop.toFloat()
            val bottom = (page.height - page.list.paddingBottom).toFloat()
            val zone = dp(56f)
            val push = when {
                y < top + zone -> -(1 - (y - top) / zone).coerceIn(0f, 1f)
                y > bottom - zone -> (1 - (bottom - y) / zone).coerceIn(0f, 1f)
                else -> 0f
            }
            val distance = (push * dp(900f) * seconds).toInt()
            if (distance != 0 && page.list.canScrollVertically(distance)) page.list.scrollBy(0, distance)
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    // The end

    private fun drop() {
        val target = target
        val isDone = when (target) {
            is Target.Beside -> actions.drops.drop(rowIds, target.anchor.id, target.position)
            Target.Below -> actions.drops.dropBelow(rowIds, page.spaceId)
            null -> false
        }
        if (isDone) Haptics.medium(page)
        val landing = when {
            !isDone -> null
            line.isVisible -> line.translationY
            else -> (target as? Target.Beside)?.let { page.view(it.anchor) }?.let { it.top + it.height / 2f }
        }
        end(landing)
    }

    /** True when there was a drag to cancel. */
    fun cancel(): Boolean {
        page.removeCallbacks(hold)
        return when (phase) {
            Phase.DRAGGING -> {
                end(null)
                true
            }
            Phase.HELD -> {
                endHold()
                false
            }
            Phase.LANDING -> false
            else -> {
                phase = Phase.IDLE
                false
            }
        }
    }

    /** The lifted rows fly to [landing], or back to where they were taken. */
    private fun end(landing: Float?) {
        phase = Phase.LANDING
        page.removeCallbacks(open)
        hovered = null
        target = null
        showTarget()
        lift.land(landing) {
            phase = Phase.IDLE
            rowIds = emptyList()
            expanded = emptySet()
            pressed = null
            dim()
            actions.drops.onDragEnd()
        }
    }

    /** The picture under the finger: the first row, a second behind it and how many there are. */
    private inner class Lift {
        private val picture = ImageView(page.context)
        private val behind = View(page.context).apply { background = rounded(0xFF3C3C3C.toInt(), dp(12f)) }
        private val badge = page.context.text(TextStyle.FOOTNOTE).apply {
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            minWidth = page.dp(22)
            minHeight = page.dp(22)
            setPadding(page.dp(6), 0, page.dp(6), 0)
            background = rounded(BLUE, dp(11f))
        }
        private val view = FrameLayout(page.context).apply {
            clipChildren = false
            clipToPadding = false
            addView(behind, frame().apply { setMargins(page.dp(6), page.dp(6), page.dp(-6), page.dp(-6)) })
            addView(picture, frame())
            addView(badge, frame(-2, -2, Gravity.TOP or Gravity.END).apply {
                topMargin = page.dp(-8)
                marginEnd = page.dp(-8)
            })
        }
        private var grab = 0f
        private var origin = 0f
        private var from = 0f
        private var to = 0f
        private val rise = SpringValue {
            view.scaleX = lerp(1f, 1.03f, it)
            view.scaleY = lerp(1f, 1.03f, it)
        }

        fun start(row: SpaceRow) {
            val bitmap = Bitmap.createBitmap(row.width, row.height, Bitmap.Config.ARGB_8888)
            row.alpha = 1f
            row.draw(Canvas(bitmap))
            picture.setImageBitmap(bitmap)
            picture.background = android.graphics.drawable.InsetDrawable(rounded(0xFF454545.toInt(), dp(12f)), page.dp(12), 0, page.dp(12), 0)
            count(1)
            grab = downY - row.top
            origin = row.top.toFloat()
            (view.parent as? FrameLayout)?.removeView(view)
            view.alpha = 0.95f
            view.elevation = dp(8f)
            page.addView(view, frame(height = row.height).apply {
                setMargins(page.dp(4), 0, page.dp(4), 0)
            })
            rise.snapTo(0f)
            rise.animateTo(1f, Spring(0.25f, 0.2f), threshold = 0.01f)
        }

        fun count(rows: Int) {
            badge.text = String.format(page.resources.configuration.locales[0], "%d", rows)
            badge.isVisible = rows > 1
            behind.isVisible = rows > 1
        }

        fun moveTo(y: Float) {
            view.translationY = y - grab
        }

        fun land(landing: Float?, onEnd: () -> Unit) {
            from = view.translationY
            to = landing?.let { it - view.height / 2f } ?: origin
            val flight = SpringValue {
                view.translationY = lerp(from, to, it)
                view.alpha = 0.95f * (1 - 0.9f * it)
                if (landing != null) view.scaleY = lerp(1.03f, 0.6f, it)
            }
            flight.animateTo(1f, Spring(0.25f), threshold = 0.01f) {
                page.removeView(view)
                onEnd()
            }
        }
    }

    private val lift = Lift()

    private companion object {
        const val HOVER = 600L
        const val MAX_ROWS = 1000
        val BLUE = Palette.of(isDark = true).blue
    }
}
