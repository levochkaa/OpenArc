package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.os.Build
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import androidx.core.view.isVisible
import com.levochkaa.openarc.data.Space
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassLens
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.edgeLight
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The Spaces at the sheet's bottom: a glass pane of icons with names, the current one under a lens. A finger lifts the
 * lens and drags it from Space to Space; letting go opens the one under it. Spaces that do not fit go under More.
 * As a rail it stands at the sheet's side and shows only the icons, until a finger holds it.
 */
@SuppressLint("ViewConstructor")
internal class SpaceStrip(context: Context, backdrop: GlassBackdrop) : FrameLayout(context) {
    var onSelect: (String) -> Unit = {}

    var isRail = false
        set(value) {
            if (field == value) return
            field = value
            refill()
        }

    private val pane = GlassView(context).apply {
        this.backdrop = backdrop
        style = GlassStyle.floating(isDark = true)
    }
    private val lens = Lens()
    private val labels = Labels(isUnderLens = false)
    private val blueLabels = Labels(isUnderLens = true)
    private val moreIcon = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
    private val more = GlassView(context).apply {
        this.backdrop = backdrop
        setCorners(dp(24f))
        addView(moreIcon, frame())
        checkId = "browser.spaces.more"
        contentDescription = context.getString(R.string.oa_spaces)
        asButton()
        setOnClickListener { showMore() }
    }

    private var spaces = emptyList<Space>()
    private var selectedId: String? = null
    private var places = StripPlaces(0, 0f, false, dp(1f))

    /** The buttons are of other Spaces or of another number of them. */
    private var isStale = true

    /** The lens's place, counted in Spaces. */
    private val position = SpringValue { place() }

    /** 0 at rest, 1 under a finger. */
    private val lift = SpringValue { place() }

    /** 1 while a held rail shows the names. */
    private val spread = SpringValue { place() }

    init {
        clipChildren = false
        addView(pane)
        addView(lens)
        addView(blueLabels)
        addView(labels)
        addView(more)
    }

    fun update(spaces: List<Space>, selectedId: String?) {
        isVisible = spaces.size > 1
        if (this.spaces != spaces) {
            this.spaces = spaces
            refill()
        }
        select(selectedId)
    }

    private fun refill() {
        isStale = true
        requestLayout()
    }

    /** Moves the lens; a finger on the strip keeps it. */
    fun select(id: String?) {
        if (selectedId == id) return
        selectedId = id
        updateMore()
        if (!isTracking) settle()
    }

    private val selectedIndex: Int? get() = spaces.take(places.count).indexOfFirst { it.id == selectedId }.takeIf { it >= 0 }

    // Places

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        setMeasuredDimension(MeasureSpec.getSize(widthSpec), MeasureSpec.getSize(heightSpec))
        val old = places
        places = StripPlaces(spaces.size, (if (isRail) measuredHeight else measuredWidth).toFloat(), isRail, dp(1f))
        if (isStale || places != old) updateMore()
        if (isStale || places.count != old.count) {
            isStale = false
            letGo()
            labels.fill()
            blueLabels.fill()
            position.snapTo((selectedIndex ?: 0).toFloat())
        }
        for (view in listOf(labels, blueLabels)) view.measure(exactly(measuredWidth), exactly(measuredHeight))
        more.measure(exactly(dp(48)), exactly(dp(48)))
    }

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(size, MeasureSpec.EXACTLY)

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        for (view in listOf(labels, blueLabels)) view.layout(0, 0, width, height)
        val along = (places.start + places.length).roundToInt() + dp(12)
        val x = if (isRail) (width - dp(48)) / 2 else if (isRtl) width - along - dp(48) else along
        val y = if (isRail) height - dp(48) else (height - dp(48)) / 2
        more.layout(x, y, x + dp(48), y + dp(48))
        // The lens may rise past the strip's edges.
        lens.layout(-dp(LENS_ROOM), -dp(LENS_ROOM), width + dp(LENS_ROOM), height + dp(LENS_ROOM))
        place()
    }

    /** Puts the pane, the buttons and the lens where the springs have them now. */
    private fun place() {
        if (width == 0) return
        val shape = places.shape(lift.value, spread.value)
        val start = shape.start.roundToInt()
        val end = (shape.start + shape.length).roundToInt()
        val side = ((if (isRail) width else height) - shape.across).roundToInt() / 2
        when {
            isRail -> pane.layout(side, start, width - side, end)
            isRtl -> pane.layout(width - end, side, width - start, height - side)
            else -> pane.layout(start, side, end, height - side)
        }
        pane.setCorners(min(pane.width, pane.height) / 2f)
        val first = shape.start + (shape.length - places.count * shape.step) / 2
        labels.place(first, shape.step)
        blueLabels.place(first, shape.step)

        val isShown = places.count > 0 && (isTracking || selectedIndex != null)
        val along = first + (position.value + 0.5f) * shape.step
        val lensAlong = if (isShown) shape.lensAlong else 0f
        if (isRail) lens.set(width / 2f, along, if (isShown) shape.lensAcross else 0f, lensAlong)
        else lens.set(if (isRtl) width - along else along, height / 2f, lensAlong, shape.lensAcross)
        labels.invalidate()
        blueLabels.invalidate()
        lens.bend(blueLabels)
    }

    /** The glass under the finger: a light plate at rest, a clear bubble with a bright edge once lifted. */
    private inner class Lens : View(context) {
        val shape = Path()
        var middleX = 0f
            private set
        var middleY = 0f
            private set
        private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
        private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }

        /** The middle and the size, in the strip. */
        fun set(x: Float, y: Float, width: Float, height: Float) {
            middleX = x
            middleY = y
            shape.rewind()
            box.set(x - width / 2, y - height / 2, x + width / 2, y + height / 2)
            radius = min(width, height) / 2
            if (width > 0f) shape.addRoundRect(box, radius, radius, Path.Direction.CW)
            edge.shader = edgeLight(height, Color.WHITE).apply { setLocalMatrix(Matrix().apply { setTranslate(0f, box.top) }) }
            invalidate()
        }

        private val box = RectF()
        private var radius = 0f

        /** Lifted, the glass bends the icons and names along its rim as it slides over them. */
        fun bend(view: View) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || GlassLevel.current != GlassLevel.LENS) return
            val rim = dp(12f) * lift.value.coerceIn(0f, 1f)
            view.setRenderEffect(if (box.isEmpty || rim < 1f) null else GlassLens.effect(box, radius, rim, GlassLens.CLOSE))
        }

        override fun onDraw(canvas: Canvas) {
            canvas.translate(-left.toFloat(), -top.toFloat())
            fill.color = Color.argb(0.14f - 0.06f * lift.value.coerceIn(0f, 1f), 1f, 1f, 1f)
            canvas.drawPath(shape, fill)
            edge.strokeWidth = dp(1f)
            edge.alpha = (200 * lift.value.coerceIn(0f, 1f)).roundToInt()
            canvas.drawPath(shape, edge)
        }
    }

    /** One set of icons and names. The blue one shows only through the lens, the other only around it. */
    private inner class Labels(private val isUnderLens: Boolean) : ViewGroup(context) {
        init {
            clipChildren = false
            if (isUnderLens) importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        }

        fun fill() {
            removeAllViews()
            for (space in spaces.take(places.count)) addView(SpaceButton(space, isUnderLens))
            showSelection()
        }

        fun showSelection() {
            for (index in 0 until childCount) getChildAt(index).isSelected = spaces[index].id == selectedId
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            setMeasuredDimension(widthSpec, heightSpec)
            val pitch = exactly(places.pitch.roundToInt())
            val across = exactly(if (isRail) dp(RAIL_NAMES) else measuredHeight)
            for (index in 0 until childCount) getChildAt(index).measure(if (isRail) across else pitch, if (isRail) pitch else across)
        }

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            for (index in 0 until childCount) getChildAt(index).run { layout(0, 0, measuredWidth, measuredHeight) }
        }

        /** The buttons keep their size while a rail grows and only move, so nothing is laid out again. */
        fun place(first: Float, step: Float) {
            for (index in 0 until childCount) {
                val child = getChildAt(index) as SpaceButton
                val along = first + (index + 0.5f) * step
                child.translationX = (if (isRail) width / 2f else if (isRtl) width - along else along) - child.measuredWidth / 2f
                child.translationY = (if (isRail) along else height / 2f) - child.measuredHeight / 2f
                child.showName()
            }
        }

        override fun dispatchDraw(canvas: Canvas) {
            canvas.save()
            if (isUnderLens) {
                canvas.clipPath(lens.shape)
                // Lifted, the lens enlarges what it covers. A rail's icons grow by themselves.
                val scale = if (isRail) 1f else 1 + 0.08f * lift.value
                canvas.scale(scale, scale, lens.middleX, lens.middleY)
            } else {
                canvas.clipOutPath(lens.shape)
            }
            super.dispatchDraw(canvas)
            canvas.restore()
        }
    }

    private inner class SpaceButton(space: Space, isBlue: Boolean) : FrameLayout(context) {
        private val icon = ImageView(context).apply {
            scaleType = ImageView.ScaleType.CENTER
            setImageDrawable(Symbols.drawable(context, space.icon, 22f, SymbolWeight.MEDIUM))
        }
        private val name = TextView(context).apply {
            text = space.title
            gravity = Gravity.CENTER
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }

        init {
            val color = { palette: Palette -> if (isBlue) palette.blue else palette.label }
            if (!space.icon.startsWith(Symbols.EMOJI)) icon.themed { icon.imageTintList = tintOf(color(it)) }
            name.themed {
                // The strip's height is fixed, so a large font grows the name only a little.
                name.font(10f * min(1f, 1.3f / resources.configuration.fontScale), 500)
                name.setTextColor(color(it))
            }
            addView(icon, frame(dp(28), dp(28), Gravity.CENTER))
            addView(name, frame(height = dp(18), gravity = Gravity.CENTER).apply {
                marginStart = dp(4)
                marginEnd = dp(4)
            })
            if (!isBlue) {
                checkId = "browser.space.${space.id}"
                contentDescription = space.title
                asButton()
                // A finger goes to the strip; this is for TalkBack and the keyboard.
                setOnClickListener { onSelect(space.id) }
            }
        }

        /** A rail at rest has the icon in the middle; the name comes under it once there is room. */
        fun showName() {
            val share = if (isRail) spread.value else 1f
            icon.translationY = -dp(7f) * share
            name.translationY = dp(22f - 8 * share)
            name.alpha = ((share - 0.5f) / 0.4f).coerceIn(0f, 1f)
            val scale = if (isRail) lerp(1 + 0.16f * lift.value, 1.04f, share) else 1f
            icon.scaleX = scale
            icon.scaleY = scale
        }
    }

    // The finger

    private var isTracking = false
    private var startAlong = 0f
    private var startIndex = 0
    private var startTime = 0L
    private var hasMoved = false
    private val lower = Runnable { lift.animateTo(0f, LIFT, threshold = 0.01f) }
    private val showNames = Runnable { spread.animateTo(1f, SETTLE, threshold = 0.005f) }

    override fun onInterceptTouchEvent(event: MotionEvent) = isOnPane(event)

    private fun isOnPane(event: MotionEvent) = places.count > 0 &&
        if (isRail) event.y >= pane.top && event.y < pane.bottom else event.x >= pane.left && event.x < pane.right

    /** The Spaces changed or stand another way: the finger has nothing under it. */
    private fun letGo() {
        isTracking = false
        removeCallbacks(lower)
        removeCallbacks(showNames)
        lift.snapTo(0f)
        spread.snapTo(0f)
    }

    @SuppressLint("ClickableViewAccessibility") // TalkBack presses the buttons.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (!isOnPane(event)) return false
                parent.requestDisallowInterceptTouchEvent(true)
                removeCallbacks(lower)
                val padding = (places.length - places.count * places.pitch) / 2
                startAlong = along(event)
                startIndex = ((startAlong - places.start - padding) / places.pitch).toInt().coerceIn(0, places.count - 1)
                startTime = event.eventTime
                isTracking = true
                hasMoved = false
                Haptics.light(this)
                position.animateTo(startIndex.toFloat(), LIFT, threshold = 0.005f)
                lift.animateTo(1f, LIFT, threshold = 0.01f)
                if (isRail) postDelayed(showNames, HOLD)
            }
            MotionEvent.ACTION_MOVE -> if (isTracking) {
                val distance = along(event) - startAlong
                if (abs(distance) > dp(4f)) hasMoved = true
                if (hasMoved) {
                    val target = (startIndex + distance / places.pitch).coerceIn(0f, places.count - 1f)
                    if (target.roundToInt() != position.target.roundToInt()) Haptics.selection(this)
                    position.animateTo(target, Spring(0.17f, 0.14f), threshold = 0.005f)
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> if (isTracking) {
                isTracking = false
                removeCallbacks(showNames)
                spread.animateTo(0f, SETTLE, threshold = 0.005f)
                if (event.actionMasked == MotionEvent.ACTION_UP) onSelect(spaces[position.target.roundToInt()].id)
                settle()
                postDelayed(lower, max(0, startTime + MIN_LIFT - event.eventTime))
            }
        }
        return true
    }

    /** From the strip's leading edge, or a rail's top. */
    private fun along(event: MotionEvent) = if (isRail) event.y else if (isRtl) width - event.x else event.x

    private fun settle() {
        labels.showSelection()
        val index = selectedIndex ?: return place()
        position.animateTo(index.toFloat(), SETTLE, threshold = 0.005f)
    }

    // More

    private fun updateMore() {
        more.isVisible = places.overflows
        if (!places.overflows) return
        val current = spaces.drop(places.count).firstOrNull { it.id == selectedId }
        val palette = Palette.of(isDark = true)
        val glass = GlassStyle.floating(isDark = true)
        more.style = if (current == null) glass else glass.copy(tint = palette.blue, bottomTint = palette.blue, solid = palette.blue)
        moreIcon.setImageDrawable(Symbols.drawable(context, current?.icon ?: "ellipsis", 20f, SymbolWeight.MEDIUM))
        moreIcon.imageTintList = tintOf(Color.WHITE).takeIf { current?.icon?.startsWith(Symbols.EMOJI) != true }
        androidx.core.view.ViewCompat.setStateDescription(more, current?.title)
    }

    private fun showMore() {
        Menus.show(more, spaces.drop(places.count).map { space ->
            MenuItem(space.title, space.icon, isChecked = space.id == selectedId) { onSelect(space.id) }
        })
    }

    companion object {
        const val HEIGHT = StripPlaces.HEIGHT

        /** Room for the lifted lens, which is wider than the pane. */
        const val RAIL_WIDTH = 92f

        /** The widest a held rail gets. */
        private const val RAIL_NAMES = 79
        private const val LENS_ROOM = 24

        /** How long a finger rests on a rail before the names show. */
        private const val HOLD = 200L
        private const val MIN_LIFT = 220L
        private val LIFT = Spring(0.25f, 0.14f)
        private val SETTLE = Spring(0.35f, 0.14f)
    }
}
