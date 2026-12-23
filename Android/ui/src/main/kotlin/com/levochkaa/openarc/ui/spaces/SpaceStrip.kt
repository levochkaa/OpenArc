package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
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
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The Spaces at the sheet's bottom: a glass pane of icons with names, the current one under a lens. A finger lifts the
 * lens and drags it from Space to Space; letting go opens the one under it. Spaces that do not fit go under More.
 */
@SuppressLint("ViewConstructor")
internal class SpaceStrip(context: Context, backdrop: GlassBackdrop) : FrameLayout(context) {
    var onSelect: (String) -> Unit = {}

    private val pane = GlassView(context).apply {
        this.backdrop = backdrop
        style = GlassStyle.floating(isDark = true)
        setCorners(dp(HEIGHT / 2))
    }
    private val lens = Lens()
    private val labels = Labels(isUnderLens = false)
    private val blueLabels = Labels(isUnderLens = true)
    private val moreIcon = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
    private val more = GlassView(context).apply {
        this.backdrop = backdrop
        setCorners(dp(24f))
        addView(moreIcon, frame())
        contentDescription = context.getString(R.string.oa_spaces)
        asButton()
        setOnClickListener { showMore() }
    }

    private var spaces = emptyList<Space>()
    private var selectedId: String? = null
    private var places = Places(0, 0, 0f, 0f, false)

    /** The lens's place, counted in Spaces. */
    private val position = SpringValue { placeLens() }

    /** 0 at rest, 1 under a finger. */
    private val lift = SpringValue { placeLens() }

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
            places = Places(0, 0, 0f, 0f, false)
            requestLayout()
        }
        select(selectedId)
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

    /** Everything in pixels: how many Spaces fit, their distance and the pane's length. */
    private data class Places(val available: Int, val count: Int, val pitch: Float, val length: Float, val overflows: Boolean)

    private fun places(available: Int): Places {
        val slot = dp(54f)
        val margin = dp(12f)
        val overflows = spaces.size * slot + margin > available
        val room = max(0f, available - margin - if (overflows) dp(60f) else 0f)
        val count = min(spaces.size, (room / slot).toInt())
        // The names spread over a wide strip, up to the tablets' distance.
        val padding = min(dp(22f), margin + room - count * slot)
        val pitch = min(dp(78f), (room + margin - padding) / max(1, count))
        return Places(available, count, pitch, if (count == 0) 0f else count * pitch + padding, overflows)
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        setMeasuredDimension(width, dp(HEIGHT).roundToInt())
        val new = places(width)
        if (new != places) {
            places = new
            labels.fill()
            blueLabels.fill()
            updateMore()
            position.snapTo((selectedIndex ?: 0).toFloat())
        }
        val length = exactly(places.length.roundToInt())
        for (view in listOf(pane, labels, blueLabels)) view.measure(length, exactly(measuredHeight))
        more.measure(exactly(dp(48)), exactly(dp(48)))
    }

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(size, MeasureSpec.EXACTLY)

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val extra = if (places.overflows) dp(60) else 0
        val start = ((width - places.length - extra) / 2).roundToInt()
        val length = pane.measuredWidth
        val x = if (isRtl) width - start - length else start
        for (view in listOf(pane, labels, blueLabels)) view.layout(x, 0, x + length, height)
        val moreX = if (isRtl) x - dp(60) else x + length + dp(12)
        more.layout(moreX, (height - dp(48)) / 2, moreX + dp(48), (height + dp(48)) / 2)
        // The lens may rise past the strip's edges.
        lens.layout(-dp(LENS_ROOM), -dp(LENS_ROOM), width + dp(LENS_ROOM), height + dp(LENS_ROOM))
        placeLens()
    }

    private fun placeLens() {
        val isShown = isTracking || selectedIndex != null
        val padding = places.length - places.count * places.pitch
        val growth = dp(12f) * lift.value
        val width = places.pitch + min(dp(16f), max(0f, padding - dp(8f))) + growth
        val height = dp(HEIGHT - 8) + growth
        val along = padding / 2 + (position.value + 0.5f) * places.pitch
        val x = pane.left + if (isRtl) places.length - along else along
        lens.set(x, this.height / 2f, if (isShown) width else 0f, height)
        labels.invalidate()
        blueLabels.invalidate()
    }

    /** The glass under the finger: a light plate at rest, a clear bubble with a bright edge once lifted. */
    private inner class Lens : View(context) {
        val shape = Path()
        private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
        private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }

        /** The middle and the size, in the strip. */
        fun set(x: Float, y: Float, width: Float, height: Float) {
            shape.rewind()
            if (width > 0f) {
                val radius = min(width, height) / 2
                shape.addRoundRect(x - width / 2, y - height / 2, x + width / 2, y + height / 2, radius, radius, Path.Direction.CW)
            }
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            canvas.translate(-left.toFloat(), -top.toFloat())
            fill.color = Color.argb(0.14f - 0.06f * lift.value.coerceIn(0f, 1f), 1f, 1f, 1f)
            canvas.drawPath(shape, fill)
            edge.strokeWidth = dp(1f)
            edge.color = Color.argb(0.45f * lift.value.coerceIn(0f, 1f), 1f, 1f, 1f)
            canvas.drawPath(shape, edge)
        }
    }

    /** One set of icons and names. The blue one shows only through the lens, the other only around it. */
    private inner class Labels(private val isUnderLens: Boolean) : ViewGroup(context) {
        private val clip = Path()

        init {
            clipChildren = false
            if (isUnderLens) importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        }

        fun fill() {
            removeAllViews()
            for (space in spaces.take(places.count)) addView(SpaceButton(space, isUnderLens))
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            setMeasuredDimension(widthSpec, heightSpec)
            for (index in 0 until childCount) getChildAt(index).measure(exactly(places.pitch.roundToInt()), exactly(measuredHeight))
        }

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            val padding = (places.length - places.count * places.pitch) / 2
            for (index in 0 until childCount) {
                val child = getChildAt(index)
                val along = (padding + index * places.pitch).roundToInt()
                val x = if (isRtl) width - along - child.measuredWidth else along
                child.layout(x, 0, x + child.measuredWidth, height)
                child.isSelected = spaces[index].id == selectedId
            }
        }

        override fun dispatchDraw(canvas: Canvas) {
            lens.shape.offset(-left.toFloat(), 0f, clip)
            canvas.save()
            if (isUnderLens) {
                canvas.clipPath(clip)
                // Lifted, the lens enlarges what it covers.
                val scale = 1 + 0.08f * lift.value
                val along = (places.length - places.count * places.pitch) / 2 + (position.value + 0.5f) * places.pitch
                canvas.scale(scale, scale, if (isRtl) width - along else along, height / 2f)
            } else {
                canvas.clipOutPath(clip)
            }
            super.dispatchDraw(canvas)
            canvas.restore()
        }
    }

    private inner class SpaceButton(space: Space, isBlue: Boolean) : FrameLayout(context) {
        init {
            val color = { palette: Palette -> if (isBlue) palette.blue else palette.label }
            addView(ImageView(context).apply {
                scaleType = ImageView.ScaleType.CENTER
                setImageDrawable(Symbols.drawable(context, space.icon, 22f, SymbolWeight.MEDIUM))
                if (!space.icon.startsWith(Symbols.EMOJI)) themed { imageTintList = tintOf(color(it)) }
            }, frame(dp(28), dp(28), Gravity.CENTER).apply { bottomMargin = dp(7) })
            addView(TextView(context).apply {
                text = space.title
                gravity = Gravity.CENTER
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                themed {
                    // The strip's height is fixed, so a large font grows the name only a little.
                    font(10f * min(1f, 1.3f / resources.configuration.fontScale), 500)
                    setTextColor(color(it))
                }
            }, frame(height = dp(18), gravity = Gravity.CENTER).apply {
                topMargin = dp(14)
                marginStart = dp(4)
                marginEnd = dp(4)
            })
            if (!isBlue) {
                contentDescription = space.title
                asButton()
                // A finger goes to the strip; this is for TalkBack and the keyboard.
                setOnClickListener { onSelect(space.id) }
            }
        }
    }

    // The finger

    private var isTracking = false
    private var startX = 0f
    private var startIndex = 0
    private var startTime = 0L
    private var hasMoved = false
    private val lower = Runnable { lift.animateTo(0f, LIFT, threshold = 0.01f) }

    override fun onInterceptTouchEvent(event: MotionEvent) = isOnPane(event)

    private fun isOnPane(event: MotionEvent) = event.x >= pane.left && event.x < pane.right && places.count > 0

    @SuppressLint("ClickableViewAccessibility") // TalkBack presses the buttons.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (!isOnPane(event)) return false
                parent.requestDisallowInterceptTouchEvent(true)
                removeCallbacks(lower)
                val padding = (places.length - places.count * places.pitch) / 2
                startX = along(event)
                startIndex = ((startX - padding) / places.pitch).toInt().coerceIn(0, places.count - 1)
                startTime = event.eventTime
                isTracking = true
                hasMoved = false
                Haptics.light(this)
                position.animateTo(startIndex.toFloat(), LIFT, threshold = 0.005f)
                lift.animateTo(1f, LIFT, threshold = 0.01f)
            }
            MotionEvent.ACTION_MOVE -> if (isTracking) {
                val distance = along(event) - startX
                if (abs(distance) > dp(4f)) hasMoved = true
                if (hasMoved) {
                    val target = (startIndex + distance / places.pitch).coerceIn(0f, places.count - 1f)
                    if (target.roundToInt() != position.target.roundToInt()) Haptics.selection(this)
                    position.animateTo(target, Spring(0.17f, 0.14f), threshold = 0.005f)
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> if (isTracking) {
                isTracking = false
                if (event.actionMasked == MotionEvent.ACTION_UP) onSelect(spaces[position.target.roundToInt()].id)
                settle()
                postDelayed(lower, max(0, startTime + MIN_LIFT - event.eventTime))
            }
        }
        return true
    }

    /** From the pane's leading edge. */
    private fun along(event: MotionEvent) = if (isRtl) pane.right - event.x else event.x - pane.left

    private fun settle() {
        for (index in 0 until labels.childCount) labels.getChildAt(index).isSelected = spaces[index].id == selectedId
        val index = selectedIndex ?: return placeLens()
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
        const val HEIGHT = 62f
        private const val LENS_ROOM = 12
        private const val MIN_LIFT = 220L
        private val LIFT = Spring(0.25f, 0.14f)
        private val SETTLE = Spring(0.35f, 0.14f)
    }
}
