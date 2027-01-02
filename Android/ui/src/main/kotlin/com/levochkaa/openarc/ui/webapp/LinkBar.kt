package com.levochkaa.openarc.ui.webapp

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.RectF
import android.os.Build
import android.view.MotionEvent
import android.view.View
import androidx.core.view.ViewCompat
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassRow
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.shell.AddressView
import com.levochkaa.openarc.ui.shell.BarButton
import com.levochkaa.openarc.ui.shell.BarView
import com.levochkaa.openarc.ui.shell.EdgeBlur
import com.levochkaa.openarc.ui.shell.FloatingBarLayout
import com.levochkaa.openarc.ui.shell.LoadingLine
import com.levochkaa.openarc.ui.shell.SiteName
import com.levochkaa.openarc.ui.shell.SlidingBar
import com.levochkaa.openarc.ui.shell.mix
import com.levochkaa.openarc.ui.shell.scaled
import com.levochkaa.openarc.ui.shell.toward
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The bar of a [LinkWindow], the browser's floating one with other ends: Close, the site's name, and the menu. The name
 * never leaves: scrolling shrinks the bar to a pill with it.
 */
@SuppressLint("ViewConstructor")
internal class LinkBar(context: Context, backdrop: GlassBackdrop) : SlidingBar(context) {
    internal val edgeBlur = EdgeBlur(context, backdrop)
    private val leadingGlass = GlassView(context)
    private val trailingGlass = GlassView(context)
    private val addressGlass = GlassView(context)
    val address = AddressView(context)
    val loadingLine = LoadingLine(context)
    val close = BarButton(context, "xmark", 16f, SymbolWeight.SEMIBOLD, BarView.ROUND_SIDE, BarView.ROUND_SIDE)
    val more = BarButton(context, "chevron.up", 15f, SymbolWeight.BOLD, BarView.ROUND_SIDE, BarView.ROUND_SIDE)
    private val controls = mapOf<View, GlassView>(close to leadingGlass, address to addressGlass, more to trailingGlass)
    private val presses = controls.map { (control, glass) ->
        val size = SpringValue(0f) { swell(control, glass, it) }
        control to PressFeedback(control, 1f) { size }
    }.toMap()

    /** Brings the whole bar back. */
    var onExpand: () -> Unit = {}

    override val leavesPill get() = true

    override var collapse = 0f
        set(value) {
            field = value.coerceIn(0f, 1f)
            edgeBlur.follow(field, vanishes)
            applyAlphas()
            placePieces()
        }

    var isDark = false
        private set
    private var darkness = 0f
    private var darkening: android.animation.Animator? = null

    /** Room the bar keeps clear of at the sides, and the fold across the window. */
    var sideInsets = 0 to 0
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
        }
    var hinge: IntRange? = null
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
        }
    private var bottomInset = 0f
    private var drop = 0f
    private var vanishes = false

    init {
        clipChildren = false
        address.addView(loadingLine)
        for (view in listOf(edgeBlur) + controls.values + controls.keys) addView(view)
        val row = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) GlassRow(this, backdrop) else null
        for (glass in controls.values) {
            glass.backdrop = backdrop
            glass.row = row
        }
        close.isBare = true
        more.isBare = true
        checkId = "link.bar"
        close.checkId = "link.close"
        address.checkId = "link.address"
        more.checkId = "link.menu"
        setOnClickListener { if (collapse >= 1f) onExpand() }
        refreshTexts()
        applyTheme()
        applyAlphas()
    }

    fun refreshTexts() {
        close.contentDescription = context.getString(R.string.oa_close)
        address.contentDescription = context.getString(R.string.oa_address)
        more.contentDescription = context.getString(R.string.oa_page_menu)
    }

    /** As [BarView.setRoom]. */
    fun setRoom(bottom: Float, drop: Float, vanishes: Boolean) {
        bottomInset = bottom
        this.drop = drop
        this.vanishes = vanishes
        edgeBlur.follow(collapse, vanishes)
        placePieces()
    }

    fun setAddress(title: String, isInsecure: Boolean) {
        address.title = title
        address.isInsecure = isInsecure
        ViewCompat.setStateDescription(address, title)
        if (collapse > 0) placePieces()
    }

    fun setDark(dark: Boolean) {
        if (dark == isDark) return
        isDark = dark
        darkening?.cancel()
        val from = darkness
        val to = if (dark) 1f else 0f
        if (!isLaidOut) {
            darkness = to
            return applyTheme()
        }
        darkening = animate(0.25f) {
            darkness = from + (to - from) * it
            applyTheme()
        }
    }

    private fun applyTheme() {
        val light = GlassStyle.floatingLight
        val dark = GlassStyle.floatingDark
        val style = light.toward(dark, darkness)
            .copy(edge = mix(light.edge, dark.edge, darkness), outline = mix(light.outline, dark.outline, darkness))
        for (glass in controls.values) glass.style = style
        close.darkness = darkness
        more.darkness = darkness
        address.color = SiteName.color(darkness)
        edgeBlur.darkness = darkness
    }

    private fun applyAlphas() {
        // The buttons are gone by the middle of the way to the pill, their glass runs into it.
        val shown = 1 - min(collapse * 2.6f, 1f)
        for (button in listOf(close, more)) {
            button.alpha = shown
            button.visibility = if (shown > 0f) VISIBLE else INVISIBLE
            val isEnabled = shown > 0.5f
            // A disabled button is not told of the finger that lifts, and would stay pressed.
            if (button.isEnabled && !isEnabled) presses[button]?.release()
            button.isEnabled = isEnabled
        }
        address.isEnabled = collapse < 0.5f
        val merged = 1 - ((collapse - 0.5f) * 2).coerceIn(0f, 1f)
        leadingGlass.paneAlpha = merged
        trailingGlass.paneAlpha = merged
        // A tap on the pill brings the bar back.
        isClickable = collapse >= 1f
        contentDescription = if (isClickable) context.getString(R.string.oa_show_toolbar) else null
    }

    private fun swell(control: View, glass: GlassView, share: Float) {
        if (glass.width == 0) return
        val scale = 1 + share * dp(8f) / glass.width
        for (view in listOf(glass, control)) {
            view.pivotX = glass.left + glass.width / 2f - view.left
            view.pivotY = glass.top + glass.height / 2f - view.top
            view.scaleX = scale
            view.scaleY = scale
        }
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) = setMeasuredDimension(MeasureSpec.getSize(widthSpec), MeasureSpec.getSize(heightSpec))

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        put(edgeBlur, RectF(0f, -dp(EdgeBlur.REACH), (right - left).toFloat(), (bottom - top).toFloat()))
        placePieces()
    }

    private fun placePieces() {
        if (width == 0) return
        val density = resources.displayMetrics.density
        val layout = FloatingBarLayout.of(this, sideInsets, hinge)
        val open = layout.address(0f)
        val mini = layout.mini(address.shrunkWidth / density, bottomInset, drop, vanishes)
        val core = RectF(mini.centerX() - 12, mini.centerY() - 12, mini.centerX() + 12, mini.centerY() + 12)
        val capsule = open.toward(mini, collapse).scaled(density)
        address.openWidth = open.width() * density
        address.shrink = collapse
        for ((glass, frame) in listOf(
            leadingGlass to layout.leading.toward(core, collapse).scaled(density),
            addressGlass to capsule,
            trailingGlass to layout.trailing.toward(core, collapse).scaled(density),
        )) {
            put(glass, frame)
            glass.setCorners(glass.height / 2f)
        }
        put(address, capsule)
        address.invalidateOutline()
        for ((button, glass) in listOf(close to leadingGlass, more to trailingGlass)) {
            val half = dp(FloatingBarLayout.SIDE) / 2
            val x = (glass.left + glass.right) / 2f
            val y = (glass.top + glass.bottom) / 2f
            put(button, RectF(x - half, y - half, x + half, y + half))
        }
    }

    private fun put(view: View, frame: RectF) {
        val left = frame.left.roundToInt()
        val top = frame.top.roundToInt()
        val right = frame.right.roundToInt()
        val bottom = frame.bottom.roundToInt()
        if (view.width != right - left || view.height != bottom - top || view.isLayoutRequested) view.measure(
            MeasureSpec.makeMeasureSpec(right - left, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(bottom - top, MeasureSpec.EXACTLY),
        )
        view.layout(left, top, right, bottom)
    }

    /** Between the pieces of glass a finger is on the page. */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val reach = dp(if (collapse >= 1f) 12 else 4)
        val isOnGlass = controls.values.any {
            event.x >= it.left - reach && event.x <= it.right + reach && event.y >= it.top - reach && event.y <= it.bottom + reach
        }
        if (event.actionMasked == MotionEvent.ACTION_DOWN && !isOnGlass) return false
        return super.dispatchTouchEvent(event)
    }

    /** The name in the pill is a button too, and would keep the tap that brings the bar back. */
    override fun onInterceptTouchEvent(event: MotionEvent) = collapse >= 1f
}
