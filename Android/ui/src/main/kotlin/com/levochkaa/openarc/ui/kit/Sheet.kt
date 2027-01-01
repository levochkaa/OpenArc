package com.levochkaa.openarc.ui.kit

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Outline
import android.graphics.RectF
import android.graphics.drawable.ColorDrawable
import android.os.SystemClock
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewOutlineProvider
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import android.widget.TextView
import androidx.core.view.NestedScrollingParent3
import androidx.core.view.ViewCompat
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.R
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** One screen of a [Sheet]: a title, bar buttons and a view. Its view is made once and kept while it is on the stack. */
abstract class Screen(val context: Context) {
    open val title: CharSequence = ""

    /**
     * What checks call the screen: the sheet's close button is `<name>.done`, a list `<name>List` and its row
     * `<name>.<the row's id>` (docs/mobile-ui-checks.md).
     */
    open val checkName: String get() = "browser.sheet"

    /** Bar buttons at the trailing edge, first one outermost, but for a [BarAction.isLeading] one. Call [updateBar] after a change. */
    open val actions: List<BarAction> get() = emptyList()

    /** Stands in the bar in place of the title, from the leading edge to the buttons. */
    open val titleView: View? get() = null

    /** The sheet's color under its first screen; null is a grouped list's. */
    open val background: Int? get() = null

    /** False hides the round close button of the first screen. */
    open val showsClose: Boolean get() = true

    internal var sheet: Sheet? = null

    val view: View by lazy(LazyThreadSafetyMode.NONE) { createView() }

    protected abstract fun createView(): View

    open fun onShow() {}

    open fun onHide() {}

    /** Back or a pull down asks; false keeps the screen. */
    open fun canClose(): Boolean = true

    fun push(screen: Screen) = checkNotNull(sheet).push(screen)

    fun pop() {
        sheet?.pop()
    }

    fun dismiss(onEnd: (() -> Unit)? = null) {
        sheet?.dismiss(onEnd)
    }

    fun updateBar() {
        sheet?.updateBar(this)
    }
}

/**
 * A bar button with a [symbol] or a [title]. A [isProminent] one is the step that finishes the screen. A [isLeading] one
 * stands across from Close, and at the trailing edge where Back has its place.
 */
class BarAction(
    val title: CharSequence,
    val symbol: String? = null,
    val isProminent: Boolean = false,
    val isLeading: Boolean = false,
    val isEnabled: Boolean = true,
    val onClick: (View) -> Unit,
)

/** The glass circle a [Sheet] grows out of and folds back into. */
interface SheetOrigin {
    /** False once it stands there no more: the sheet then leaves by the bottom edge. */
    val isReady: Boolean

    /** Its place in the window, in pixels. */
    fun frame(into: RectF)

    /** Its color, without what shows through. */
    val color: Int

    /** Draws its symbol about the canvas's origin; it goes along and fades. */
    fun drawGlyph(canvas: Canvas)

    /** 1 while the sheet has its glass, 0 when it is back in its place. The sheet carries the symbol until then. */
    fun setOut(share: Float)
}

/**
 * A sheet over the window: from the bottom edge on a narrow window, a card in the middle of a wide one. A finger pulls
 * it down from its bar or from a list at its top. Screens push onto it with the system's Back between them.
 */
@SuppressLint("ViewConstructor")
class Sheet(
    context: Context,
    root: Screen,
    /** Share of the window's height it opens at; the sheet can be pulled up to full from there. Null opens it full. */
    private val detent: (() -> Float)? = null,
    /** Runs once the sheet is gone, however it closed. */
    private val onDismiss: (() -> Unit)? = null,
    private val origin: SheetOrigin? = null,
) : FrameLayout(context), NestedScrollingParent3, WindowView.Overlay {
    private val window = context.window
    private val screens = mutableListOf<Screen>()
    private val dim = View(context).apply { setBackgroundColor(Color.BLACK) }

    // In the first screen's context: one that is always dark has a dark sheet.
    private val card = object : FrameLayout(root.context) {
        override fun addChildrenForAccessibility(out: ArrayList<View>) = out.addForAccessibility(bar, pages)
    }.apply {
        themed { setBackgroundColor(root.background ?: it.groupedBackground) }
        blockTouches()
    }
    private val pages = FrameLayout(context)
    private val bar = SheetBar(root.context, root.background)
    private val grabber = View(root.context).apply { themed { background = rounded(it.tertiaryLabel, dp(2.5f)) } }

    /** Under the system's three buttons: rows that scroll there would run into them. */
    private val footer = View(root.context).apply {
        themed { setBackgroundColor(root.background ?: it.groupedBackground) }
    }
    override var isClosing = false
        private set
    private var closingSince = 0L
    private var isShown = false
    private var edges = WindowEdges()

    /** The page of each screen, first one lowest. */
    private val stack = mutableListOf<Page>()

    /** How far the card is below its place, in pixels. */
    private val offset = SpringValue { place(it) }

    /** From the [origin]'s circle, 0, to the whole sheet, 1. */
    private val growth = SpringValue(1f) { place(offset.value) }
    private val circle = RectF()
    private var clipHeight = 0
    private var clipRadius = 0f

    /** The circle's color over the sheet. */
    private val veil = origin?.let { origin ->
        object : View(context) {
            override fun onDraw(canvas: Canvas) = canvas.drawColor(origin.color)
        }
    }

    /**
     * The circle's symbol in the middle of the sheet, as large as the sheet is by then. It is the only one on the
     * screen and does not fade with the sheet at the circle: the two would show side by side.
     */
    private val glyph = origin?.let { origin ->
        object : View(context) {
            override fun onDraw(canvas: Canvas) {
                if (circle.isEmpty) return
                val scale = grown.width() / circle.width()
                canvas.translate(grown.centerX(), grown.centerY())
                canvas.scale(scale, scale)
                origin.drawGlyph(canvas)
            }
        }
    }

    /** The sheet's frame on the way between the circle and its place. */
    private val grown = RectF()

    override val view: View get() = this

    /** A card does not reach the buttons at the bottom. */
    override val hasDarkBottomIcons: Boolean? get() = if (isCard) null else !card.context.isNight

    val topScreen: Screen get() = screens.last()

    init {
        addView(dim, frame())
        addView(card, frame())
        card.addView(pages, frame())
        card.addView(footer, frame(height = 0, gravity = Gravity.BOTTOM))
        card.addView(bar, frame(height = WRAP, gravity = Gravity.TOP))
        card.addView(grabber, frame(dp(36), dp(5), Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin = dp(5) })
        veil?.let {
            it.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            it.isVisible = false
            card.addView(it, frame())
        }
        glyph?.let {
            it.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            it.isVisible = false
            addView(it, frame())
        }
        dim.setOnClickListener { requestClose() }
        dim.contentDescription = null
        dim.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        ViewCompat.setAccessibilityPaneTitle(card, root.title)
        window.onEdges(this) {
            edges = it
            requestLayout()
        }
        root.sheet = this
        screens += root
        addPage(root)
        updateBar(root)
    }

    fun show() {
        window.show(this)
        window.hideKeyboard()
        dim.alpha = 0f
        card.visibility = INVISIBLE
        post {
            // Dismissed before it was up.
            if (isClosing) return@post
            card.visibility = VISIBLE
            isShown = true
            if (origin != null && origin.isReady && Motion.isOn) {
                origin.frame(circle)
                offset.snapTo(restOffset)
                growth.snapTo(0f)
                growth.animateTo(1f, OPEN, threshold = 0.0005f)
            } else {
                offset.snapTo(closedOffset)
                offset.animateTo(restOffset, OPEN)
            }
            topScreen.onShow()
        }
    }

    // Geometry

    private val isCard: Boolean get() = isCard(width, height)

    private fun isCard(width: Int, height: Int) = edges.spine != null || width >= dp(600) && height >= dp(480)

    private val closedOffset: Float get() = (height - card.top).toFloat()

    private var isExpanded = detent == null

    private val restOffset: Float
        get() = if (isExpanded || isCard) 0f else detentOffset

    private val detentOffset: Float get() = if (detent == null) 0f else max(0f, card.height - height * detent())

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        dim.measure(exactly(width), exactly(height))
        val asCard = isCard(width, height)
        val room = edges.middle(width, height)
        val cardWidth = if (asCard) min(dp(560), room.width() - dp(if (edges.spine == null) 48 else 24))
        else width - 2 * max(max(edges.bars.left, edges.bars.right), if (width > dp(480)) dp(16) else 0)
        var cardHeight = if (asCard) min(dp(720), room.height() - dp(24)) else height - room.top - dp(10)
        // A card is no higher than what the sheet would show of itself at first.
        if (asCard && detent != null) cardHeight = min(cardHeight, (height * detent()).roundToInt() - edges.bars.bottom)
        // Before the card is measured: one that keeps its size would never lay out what asks for it afterwards.
        val bottom = if (asCard) 0 else edges.bottom
        for (screen in screens) {
            if (screen.view.paddingBottom != bottom || screen.view.paddingTop != bar.contentHeight) {
                screen.view.setPadding(screen.view.paddingLeft, bar.contentHeight, screen.view.paddingRight, bottom)
            }
        }
        // The line of the gesture way home is thinner and lies over everything.
        val hasButtons = !asCard && edges.bars.bottom > dp(34)
        footer.layoutParams.height = if (hasButtons) edges.bars.bottom else 0
        card.measure(exactly(cardWidth), exactly(cardHeight))
        glyph?.measure(exactly(width), exactly(height))
    }

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(max(0, size), MeasureSpec.EXACTLY)

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        dim.layout(0, 0, width, height)
        glyph?.layout(0, 0, width, height)
        val room = edges.middle(width, height)
        val x = if (isCard) room.centerX() - card.measuredWidth / 2 else (width - card.measuredWidth) / 2
        val y = if (isCard) room.centerY() - card.measuredHeight / 2 else height - card.measuredHeight
        card.layout(x, y, x + card.measuredWidth, y + card.measuredHeight)
        if (growth.value < 1f) clipToGrowth() else card.roundCorners(dp(if (isCard) 28f else 24f), hasBottom = isCard)
        grabber.isVisible = !isCard
        if (!isShown || isClosing || isDragging) return
        if (!offset.isRunning) offset.snapTo(restOffset)
        // The keyboard left while the sheet was on its way.
        else if (offset.target != restOffset) offset.animateTo(restOffset, OPEN)
    }

    private fun place(offset: Float) {
        card.translationY = offset
        footer.translationY = -offset
        if (closedOffset > 0) dim.alpha = 0.32f * (1 - (offset / closedOffset).coerceIn(0f, 1f))
        if (origin != null) placeGrowth(origin, offset, growth.value)
        if (isClosing && this.offset.isRunning && offset >= closedOffset) leave()
    }

    private fun placeGrowth(origin: SheetOrigin, offset: Float, share: Float) {
        val veil = veil ?: return
        val glyph = glyph ?: return
        if (share >= 1f || card.width == 0) {
            if (!veil.isVisible) return
            veil.isVisible = false
            glyph.isVisible = false
            card.scaleX = 1f
            card.scaleY = 1f
            card.translationX = 0f
            card.alpha = 1f
            card.roundCorners(dp(if (isCard) 28f else 24f), hasBottom = isCard)
            origin.setOut(1f)
            return
        }
        val width = lerp(circle.width(), card.width.toFloat(), share)
        val height = lerp(circle.height(), card.height.toFloat(), share)
        val x = lerp(circle.centerX(), card.left + card.width / 2f, share)
        val y = lerp(circle.centerY(), card.top + offset + card.height / 2f, share)
        val scale = width / card.width
        card.pivotX = 0f
        card.pivotY = 0f
        card.scaleX = scale
        card.scaleY = scale
        card.translationX = x - width / 2 - card.left
        card.translationY = y - height / 2 - card.top
        clipHeight = (height / scale).roundToInt()
        clipRadius = lerp(min(width, height) / 2, dp(if (isCard) 28f else 24f), share.coerceIn(0f, 1f)) / scale
        clipToGrowth()
        // At first and at last the glass itself shows; the sheet's color comes over it and goes, by then about as
        // large as the circle: a larger one would hang around it as a shadow.
        card.alpha = (share / LANDED).coerceIn(0f, 1f)
        origin.setOut(card.alpha)
        veil.isVisible = true
        veil.alpha = 1 - ((share - 0.08f) / 0.3f).coerceIn(0f, 1f)
        veil.invalidate()
        // At the circle the bar's own is back.
        glyph.isVisible = share > 0f
        glyph.alpha = veil.alpha
        grown.set(x - width / 2, y - height / 2, x + width / 2, y + height / 2)
        glyph.invalidate()
        dim.alpha *= share.coerceIn(0f, 1f)
    }

    private fun clipToGrowth() {
        card.clipToOutline = true
        card.outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                // The lower corners go under the window's edge as the sheet gets there.
                val below = if (isCard) 0f else clipRadius * growth.value.coerceIn(0f, 1f)
                outline.setRoundRect(0, 0, view.width, clipHeight + below.roundToInt(), clipRadius)
            }
        }
    }

    // Screens

    /** A screen with the sheet's color behind it: two of them pass over each other when one is pushed or popped. */
    private inner class Page(val screen: Screen) : FrameLayout(card.context) {
        init {
            themed { setBackgroundColor(screens.first().background ?: it.groupedBackground) }
            foreground = ColorDrawable(Color.BLACK).apply { alpha = 0 }
            addView(screen.view, frame())
        }

        /** [share] of the way under the page above, 0 to 1. */
        fun setCovered(share: Float) {
            translationX = -direction * pages.width * share / 3
            foreground.alpha = (255 * 0.1f * share).roundToInt()
        }
    }

    private val direction: Int get() = if (isRtl) -1 else 1

    private fun addPage(screen: Screen): Page = Page(screen).also {
        stack += it
        pages.addView(it, frame())
    }

    /** Puts [screen] over the first one before the sheet comes up, as if it had been opened from there. */
    private fun startOn(screen: Screen) {
        val below = stack.last()
        screen.sheet = this
        screens += screen
        addPage(screen)
        below.isVisible = false
        updateBar(screen)
        ViewCompat.setAccessibilityPaneTitle(card, screen.title)
    }

    fun push(screen: Screen) {
        finishMove()
        val from = topScreen
        screen.sheet = this
        screens += screen
        val page = addPage(screen)
        from.onHide()
        screen.view.setPadding(0, bar.contentHeight, 0, if (isCard) 0 else edges.bottom)
        updateBar(screen)
        val below = stack[stack.lastIndex - 1]
        move(page, below, from = 1f, to = 0f) { below.isVisible = false }
        screen.onShow()
        ViewCompat.setAccessibilityPaneTitle(card, screen.title)
    }

    fun pop() {
        if (screens.size < 2) {
            dismiss()
            return
        }
        // A page caught on its way in goes back from where it is, and so does one Back's pull has let go of.
        val from = if (isPulled || moving === stack.last()) motionShare else 0f
        finishMove()
        val page = stack.removeAt(stack.lastIndex)
        screens.removeAt(screens.lastIndex).onHide()
        window.hideKeyboard()
        updateBar(topScreen)
        move(page, stack.last(), from, to = 1f) {
            pages.removeView(page)
            page.removeAllViews()
        }
        topScreen.onShow()
        ViewCompat.setAccessibilityPaneTitle(card, topScreen.title)
    }

    /** How far the upper page is off to the side: 0 is in its place and 1 out of the sheet. */
    private var motionShare = 0f
    private var motion: SpringValue? = null

    /** The page that comes in or goes out. */
    private var moving: Page? = null
    private var endMove: (() -> Unit)? = null

    /** The finger of Back holds the top page, or has just let go of it. */
    private var isPulled = false

    private fun place(upper: Page, lower: Page, share: Float) {
        motionShare = share
        upper.translationX = direction * pages.width * share
        lower.setCovered(1 - share)
    }

    private fun move(upper: Page, lower: Page, from: Float, to: Float, onEnd: () -> Unit) {
        lower.isVisible = true
        moving = upper
        val end = {
            motion = null
            moving = null
            endMove = null
            isPulled = false
            place(upper, lower, to)
            onEnd()
        }
        endMove = end
        motion = SpringValue(from) { place(upper, lower, it) }.also {
            it.snapTo(from)
            it.animateTo(to, PUSH, threshold = 0.001f, onEnd = end)
        }
    }

    private fun finishMove() {
        motion?.stop()
        endMove?.invoke()
    }

    internal fun updateBar(screen: Screen) {
        if (screen !== screens.lastOrNull()) return
        bar.checkName = screen.checkName
        bar.set(
            title = screen.title,
            titleView = screen.titleView,
            actions = screen.actions,
            back = if (screens.size > 1) ({ if (screen.canClose()) pop() }) else null,
            close = if (screens.size == 1 && screen.showsClose) ({ requestClose() }) else null,
        )
    }

    // Closing

    private fun requestClose() {
        if (screens.all { it.canClose() }) dismiss()
    }

    fun dismiss(onEnd: (() -> Unit)? = null) = close(offset.velocity, onEnd)

    private fun close(velocity: Float, onEnd: (() -> Unit)? = null) {
        if (isClosing) return
        isClosing = true
        closingSince = SystemClock.uptimeMillis()
        window.hideKeyboard()
        topScreen.onHide()
        afterClose = onEnd
        if (origin != null && origin.isReady && Motion.isOn) {
            origin.frame(circle)
            offset.snapTo(offset.value)
            growth.animateTo(0f, CLOSE, 0f, threshold = 0.001f, onEnd = ::leave)
        } else {
            // A spring slows down before its end: headed for the edge itself, the sheet's last strip would creep out of sight.
            origin?.setOut(0f)
            offset.animateTo(closedOffset + dp(PAST_EDGE), CLOSE, velocity, onEnd = ::leave)
        }
    }

    private var afterClose: (() -> Unit)? = null

    /** Nothing of the sheet is in the window any more. */
    private fun leave() {
        offset.stop()
        growth.stop()
        origin?.setOut(0f)
        window.remove(this)
        afterClose.also { afterClose = null }?.invoke()
        onDismiss?.invoke()
    }

    override fun endClosing() = leave()

    /** What is under a sheet on its way out gets the finger, all but the second tap of a double tap on Done. */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val isNew = event.actionMasked == MotionEvent.ACTION_DOWN
        if (!isNew || !isClosing || !window.passesTouch(closingSince)) return super.dispatchTouchEvent(event)
        // On the circle it folds into: that is a button again only once the sheet is gone.
        if (origin != null && circle.contains(event.x, event.y)) leave()
        return false
    }

    override fun onBack(): Boolean {
        if (isClosing) return true
        if (topScreen.canClose()) if (screens.size > 1) pop() else dismiss()
        return true
    }

    override fun onShowPage() = dismiss()

    override fun onBackProgress(progress: Float?) {
        val share = progress ?: 0f
        if (screens.size > 1) {
            val below = stack[stack.lastIndex - 1]
            if (progress != null) {
                if (!isPulled) finishMove()
                isPulled = true
                motion?.stop()
                below.isVisible = true
                place(stack.last(), below, 0.12f * share)
            } else if (isPulled) {
                move(stack.last(), below, motionShare, to = 0f) { below.isVisible = false }
            }
        } else if (!isClosing && isShown) {
            offset.snapTo(restOffset + dp(56f) * share)
        }
    }

    // Pulling. The bar and empty parts pull at once; a list pulls once it is at its top.

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var downX = 0f
    private var downY = 0f
    private var lastY = 0f
    private var isDragging = false
    private var isNested = false
    private var tracker: VelocityTracker? = null

    override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            downX = event.x
            downY = event.y
            lastY = event.rawY
            isDragging = false
            isNested = false
        }
        if (isClosing) return true
        val startsOnBar = downY < card.y + bar.contentHeight && downY >= card.y
        if (event.actionMasked == MotionEvent.ACTION_MOVE && startsOnBar) {
            val dy = event.y - downY
            if (abs(dy) > slop && abs(dy) > abs(event.x - downX)) {
                isDragging = true
                lastY = event.rawY
                return true
            }
        }
        return false
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (!isDragging) return isClosing
        val tracker = tracker ?: VelocityTracker.obtain().also { tracker = it }
        tracker.addMovement(MotionEvent.obtain(event).apply { setLocation(event.rawX, event.rawY) })
        when (event.actionMasked) {
            MotionEvent.ACTION_MOVE -> {
                pull(event.rawY - lastY)
                lastY = event.rawY
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                tracker.computeCurrentVelocity(1000)
                isDragging = false
                settle(tracker.yVelocity)
                tracker.recycle()
                this.tracker = null
            }
        }
        return true
    }

    private fun pull(distance: Float) {
        val next = offset.value + distance
        // A card gives a little; a sheet that left the bottom edge would show the window under it.
        offset.snapTo(if (next >= 0) next else if (isCard) next / 3 else 0f)
    }

    private fun settle(velocity: Float) {
        val range = closedOffset
        val landing = offset.value + velocity * 0.15f
        val rest = if (isCard) 0f else detentOffset
        when {
            landing > rest + (range - rest) * 0.4f && screens.all { it.canClose() } -> close(velocity)
            else -> {
                if (detent != null) isExpanded = landing < rest / 2
                // The flick that scrolls the list on ends here too, and must not throw the sheet off the bottom edge.
                offset.animateTo(restOffset, OPEN, OPEN.withoutOvershoot(offset.value - restOffset, velocity))
            }
        }
    }

    override fun onStartNestedScroll(child: View, target: View, axes: Int, type: Int): Boolean =
        axes and ViewCompat.SCROLL_AXIS_VERTICAL != 0 && !isClosing

    override fun onNestedScrollAccepted(child: View, target: View, axes: Int, type: Int) {
        if (type == ViewCompat.TYPE_TOUCH) nestedVelocity = 0f
    }

    private var nestedVelocity = 0f

    override fun onNestedPreScroll(target: View, dx: Int, dy: Int, consumed: IntArray, type: Int) {
        if (type != ViewCompat.TYPE_TOUCH || dy <= 0 || offset.value <= 0f) return
        val used = min(dy.toFloat(), offset.value)
        pull(-used)
        isNested = true
        consumed[1] += used.roundToInt()
    }

    override fun onNestedScroll(
        target: View, dxConsumed: Int, dyConsumed: Int, dxUnconsumed: Int, dyUnconsumed: Int, type: Int, consumed: IntArray,
    ) {
        if (type != ViewCompat.TYPE_TOUCH || dyUnconsumed >= 0) return
        pull(-dyUnconsumed.toFloat())
        isNested = true
        consumed[1] += dyUnconsumed
    }

    override fun onNestedScroll(target: View, dxConsumed: Int, dyConsumed: Int, dxUnconsumed: Int, dyUnconsumed: Int, type: Int) =
        onNestedScroll(target, dxConsumed, dyConsumed, dxUnconsumed, dyUnconsumed, type, IntArray(2))

    override fun onNestedPreFling(target: View, velocityX: Float, velocityY: Float): Boolean {
        nestedVelocity = -velocityY
        return offset.value > restOffset
    }

    override fun onStopNestedScroll(target: View, type: Int) {
        if (type != ViewCompat.TYPE_TOUCH || !isNested) return
        isNested = false
        settle(nestedVelocity)
    }

    override fun getNestedScrollAxes() = ViewCompat.SCROLL_AXIS_VERTICAL

    companion object {
        private val OPEN = Spring(0.42f)
        private val CLOSE = Spring(0.32f)
        private val PUSH = Spring(0.38f)

        /** The share of its growth within which a sheet is as good as its circle. */
        private const val LANDED = 0.02f

        /** How far below the window a closing sheet is headed, in dp: it is still quick when its top passes the edge. */
        private const val PAST_EDGE = 40f

        /** With [top] the sheet comes up on it, and Back leads to [root]. */
        fun show(
            context: Context, root: Screen, detent: (() -> Float)? = null, over: List<Screen> = emptyList(), origin: SheetOrigin? = null,
            onDismiss: (() -> Unit)? = null,
        ): Sheet = Sheet(context, root, detent, onDismiss, origin).also { sheet ->
            over.forEach(sheet::startOn)
            sheet.show()
        }
    }
}

/** The bar over a sheet's screen: Back or Close, the title and the screen's buttons. */
@SuppressLint("ViewConstructor")
private class SheetBar(context: Context, color: Int?) : FrameLayout(context) {
    val contentHeight = dp(64)
    var checkName = ""
    private val title: TextView = context.text(TextStyle.HEADLINE).apply {
        gravity = Gravity.CENTER
        maxLines = 2
        ellipsize = TextUtils.TruncateAt.END
        ViewCompat.setAccessibilityHeading(this, true)
        // The bar keeps its height at every font size, so a title of two lines grows only as far as it fits.
        themed {
            val most = context.sp(TextStyle.HEADLINE.size).toInt()
            setAutoSizeTextTypeUniformWithConfiguration(dp(13), max(most, dp(14)), dp(1), TypedValue.COMPLEX_UNIT_PX)
        }
    }
    private val leading = context.row()
    private val trailing = context.row()
    private var titleView: View? = null

    init {
        minimumHeight = contentHeight
        themed { setBackgroundColor(color ?: it.groupedBackground) }
        addView(title, frame(height = contentHeight))
        addView(leading, frame(WRAP, contentHeight, Gravity.START))
        addView(trailing, frame(WRAP, contentHeight, Gravity.END))
        leading.setPaddingRelative(dp(10), dp(6), 0, 0)
        trailing.setPaddingRelative(0, dp(6), dp(10), 0)
        title.padding(0, dp(6))
    }

    fun set(title: CharSequence, titleView: View?, actions: List<BarAction>, back: (() -> Unit)?, close: (() -> Unit)?) {
        this.title.text = title
        this.title.isVisible = titleView == null
        if (this.titleView !== titleView) {
            removeView(this.titleView)
            this.titleView = titleView
            titleView?.let { addView(it, 0, frame(height = contentHeight)) }
        }
        leading.removeAllViews()
        trailing.removeAllViews()
        if (back != null) leading.addView(round("chevron.backward", context.getString(R.string.oa_back)) { back() }.apply { checkId = "browser.sheet.back" })
        if (close != null) {
            val button = round("xmark", context.getString(R.string.oa_close)) { close() }.apply { checkId = "$checkName.done" }
            // One button is enough where the screen's own finishes it.
            if (actions.any { it.isProminent }) leading.addView(button) else trailing.addView(button)
        }
        for (action in actions) if (action.isLeading && back == null) leading.addView(button(action)) else trailing.addView(button(action), 0)
        // The title keeps clear of the wider side, so it stays in the middle.
        val measure = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        leading.measure(measure, measure)
        trailing.measure(measure, measure)
        val side = max(leading.measuredWidth, trailing.measuredWidth) + dp(4)
        this.title.setPadding(side, dp(6), side, 0)
        (titleView?.layoutParams as? LayoutParams)?.apply {
            marginStart = leading.measuredWidth
            marginEnd = trailing.measuredWidth
        }
        titleView?.requestLayout()
    }

    private fun button(action: BarAction): View {
        val view = if (action.symbol != null) {
            round(action.symbol, action.title, action.isProminent, action.onClick)
        } else {
            context.text(if (action.isProminent) TextStyle.HEADLINE else TextStyle.BODY, action.title) { it.blue }.apply {
                gravity = Gravity.CENTER
                minimumWidth = dp(48)
                minimumHeight = dp(48)
                padding(dp(8))
                asButton()
                setOnClickListener(action.onClick)
                PressFeedback(this, 0.94f)
            }
        }
        view.isEnabled = action.isEnabled
        view.alpha = if (action.isEnabled) 1f else 0.35f
        return view
    }

    /** A 34 dp disc in a 48 dp target. */
    private fun round(symbol: String, label: CharSequence, isProminent: Boolean = false, onClick: (View) -> Unit) =
        context.symbolButton(symbol, 15f, label, SymbolWeight.BOLD, { if (isProminent) Color.WHITE else it.secondaryLabel }, onClick)
            .apply {
                themed {
                    background = android.graphics.drawable.InsetDrawable(
                        rounded(if (isProminent) it.blue else it.tertiaryFill, dp(17f)), dp(7),
                    )
                }
            }
}

/** Hides the keyboard of whatever field has it. */
fun WindowView.hideKeyboard() {
    val field = findFocus() ?: return
    context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)
        .hideSoftInputFromWindow(windowToken, 0)
    field.clearFocus()
}

fun View.showKeyboard() {
    requestFocus()
    onWindowFocus {
        // The field may have closed in between.
        if (isFocused) context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)
            .showSoftInput(this, 0)
    }
}

/**
 * Runs [action] once the window has the focus: soon, or when the app is in front. The system gives neither the keyboard
 * nor the microphone to a window that is still on its way there.
 */
fun View.onWindowFocus(action: () -> Unit) {
    if (hasWindowFocus()) {
        post(action)
        return
    }
    val observer = viewTreeObserver
    observer.addOnWindowFocusChangeListener(object : ViewTreeObserver.OnWindowFocusChangeListener {
        override fun onWindowFocusChanged(hasFocus: Boolean) {
            if (!hasFocus) return
            (if (observer.isAlive) observer else viewTreeObserver).removeOnWindowFocusChangeListener(this)
            post(action)
        }
    })
}
