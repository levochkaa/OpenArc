package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import androidx.core.graphics.withTranslation
import androidx.core.view.ViewCompat
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassRow
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.SheetOrigin
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The bottom bar: the tab stack at the left, New Tab in the middle, the page menu at the right. Scrolling down shrinks
 * it to a strip over the system's navigation. On the home and in the switcher it shows Spaces and Settings at the sides.
 */
@SuppressLint("ViewConstructor")
class BarView(context: Context, backdrop: GlassBackdrop) : SlidingBar(context) {
    /** A finger dragging on the bar; one [Drag.begin] accepts goes on to [Drag.move] and [Drag.end]. */
    interface Drag {
        fun begin(x: Float, y: Float, isSideways: Boolean, isForward: Boolean, isOnStack: Boolean): Boolean

        /** The finger in the window and how far it went from where it came down. */
        fun move(x: Float, y: Float, dx: Float, dy: Float)

        fun end(dx: Float, dy: Float, velocityX: Float, velocityY: Float, isCancelled: Boolean)

        /** A finger came down: what a drag would need can be made ready. */
        fun prepare() {}
    }

    var drag: Drag? = null
    var onExpand: () -> Unit = {}

    val tabStack = TabStackView(context)
    val newTab = BarButton(context, "plus", 20f, SymbolWeight.SEMIBOLD, PLUS_WIDTH, CONTROL_HEIGHT)
    val more = BarButton(context, "chevron.up", 15f, SymbolWeight.BOLD, ROUND_SIDE, ROUND_SIDE)
    val spaces = BarButton(context, "desktopcomputer", 16f, SymbolWeight.MEDIUM, ROUND_SIDE, ROUND_SIDE)
    val settings = BarButton(context, "gear", 18f, SymbolWeight.MEDIUM, ROUND_SIDE, ROUND_SIDE)
    val loadingLine = LoadingLine(context)

    /** The floating bar's own: the site's name, and Reload beside it. */
    internal val address = AddressView(context)
    val reload = BarButton(context, "arrow.clockwise", 16f, SymbolWeight.SEMIBOLD, ROUND_SIDE, ROUND_SIDE)
    private val leadingGlass = GlassView(context)
    private val trailingGlass = GlassView(context)
    private val addressGlass = GlassView(context)
    private val pieces = listOf(leadingGlass, trailingGlass, addressGlass)
    private val swells = pieces.associateWith { piece -> SpringValue(0f) { grow(piece, it) } }
    private val presses = mutableMapOf<View, PressFeedback>()

    /** The address stays swollen while its menu is open. */
    var holdsAddress = false
        set(value) {
            field = value
            if (!value) swells.getValue(addressGlass).animateTo(0f, Spring(0.4f, 0.35f), threshold = 0.001f)
        }
    /** Under the floating buttons. */
    internal val edgeBlur = EdgeBlur(context, backdrop)
    private val material = GlassView(context).apply { this.backdrop = backdrop }
    private val hairline = View(context)
    private val pageControls = listOf(tabStack, more)
    private val switcherControls = listOf(spaces, settings)

    override var collapse = 0f
        set(value) {
            field = value.coerceIn(0f, 1f)
            edgeBlur.follow(field, vanishes)
            applyAlphas()
            if (isFloating) placeFloating()
        }

    /** 0: the tab stack and the page menu, 1: Spaces and Settings. */
    var switcherShare = 0f
        private set
    private var keepsMaterial = true

    /** How much of the bar's glass shows: none over the switcher's cards. */
    val materialAlpha: Float get() = if (keepsMaterial || isFloating) 1f else 1 - switcherShare

    /** What a panel's glass turns into on its way into the bar. */
    internal val glassStyle: GlassStyle
        get() = if (isFloating) shaded(GlassStyle.floatingLight, GlassStyle.floatingDark) else docked
    private val docked: GlassStyle
        get() = shaded(GlassStyle.barLight, GlassStyle.barDark).let { if (blursPage) it else it.opaque() }
    internal val rimColor: Int get() = shaded(GlassStyle.floatingLight, GlassStyle.floatingDark).edge
    internal val rimLine: Int get() = shaded(GlassStyle.floatingLight, GlassStyle.floatingDark).outline

    var style = BarStyle.DOCKED
        set(value) {
            if (field == value) return
            field = value
            applyStyle()
        }
    val isFloating: Boolean get() = style != BarStyle.DOCKED

    /** The floating bar has the site's name in its middle, with Reload before it and New Tab after it. */
    val hasAddress: Boolean get() = style == BarStyle.ADDRESS
    override val leavesPill: Boolean get() = hasAddress

    /** How far New Tab is from the middle of the capsule a panel grows out of, in pixels. */
    val plusShift: Float
        get() = if (!hasAddress || isOverSwitcher || panelSource != PanelSource.NEW_TAB) 0f
        else (newTab.left + newTab.right - addressGlass.left - addressGlass.right) / 2f

    /** How far a swipe past the last tab has pulled New Tab out of its place, 0 to 1. */
    var pull = 0f
        set(value) {
            val share = value.coerceIn(0f, 1f)
            if (field == share) return
            field = share
            placeFloating()
            applyAlphas()
        }

    /** How far New Tab's edge goes as it is pulled all the way out, in pixels. */
    val pullTravel: Float
        get() {
            // From the capsule's end it gets to the middle as letting go starts to open search.
            val density = resources.displayMetrics.density
            if (hasAddress) return SwipeRules.pullReach(width / density) * density
            return floatingLayout.run { address(1f).left - address(0f).left } * density
        }

    /** Pulled out of the capsule's end, New Tab pushes the name out at the other one. */
    val pushedName: Float get() = -pull * 0.625f

    /** The panel the pulled New Tab turned into covers the bar, which stands as ever under it. */
    fun endPull() {
        if (pull == 0f) return
        slideAddress(0f)
        pull = 0f
    }

    /** The system's strip under the bar and how far the bar slides down, in dp; a bar that [vanishes] takes its pill along. */
    private var bottomInset = 0f
    private var drop = 0f
    private var vanishes = false

    /** The piece a panel grows out of. */
    var panelSource = PanelSource.NEW_TAB

    /** While a panel covers the bar: how much shows of the pieces it does not grow out of. */
    var sides = 1f
        set(value) {
            if (field == value) return
            field = value
            if (isFloating && isCovered) applyAlphas()
        }

    /** 1 once a closing panel has given way to the glass it goes back into; its controls still show for the bar's. */
    var landing = 0f
        set(value) {
            if (field == value) return
            field = value
            if (isFloating && isCovered) applyAlphas()
        }

    /** The circles at the sides, while the Spaces and Settings sheets are out of them. */
    private var leadingOut = 0f
    private var trailingOut = 0f

    /** Set while a panel that rose out of the bar shows the controls as its own. */
    var isCovered = false
        set(value) {
            field = value
            applyAlphas()
        }

    var isDark = false
        private set
    private var darkness = 0f

    /** Whether it looks dark by now; [isDark] is where it is going. */
    val looksDark: Boolean get() = darkness > 0.5f

    /** Between the light and the dark one, the way the bar is now; so are the light on its edge and its outline. */
    fun shaded(light: GlassStyle, dark: GlassStyle): GlassStyle =
        light.toward(dark, darkness)
            .copy(edge = mix(light.edge, dark.edge, darkness), outline = mix(light.outline, dark.outline, darkness))

    /** Runs with every step of the way from light to dark and back. */
    var onShade: () -> Unit = {}

    /** Runs when the address turns into another one. */
    var onAddress: () -> Unit = {}
    private var darkening: android.animation.Animator? = null

    /** Room the side controls keep clear of. */
    var sideInsets = 0 to 0
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
        }

    /** A window no taller than a phone on its side: the controls stand closer to the bar's edges. */
    var isLow = false
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
        }

    /** A fold the window shows across, from left to right; New Tab stands beside it. */
    var hinge: IntRange? = null
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
        }

    init {
        clipChildren = false
        for (view in listOf(edgeBlur, material, hairline) + pieces + listOf(address, tabStack, more, reload, spaces, settings, newTab, loadingLine)) {
            addView(view)
        }
        val row = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) GlassRow(this, backdrop) else null
        for (piece in pieces) {
            piece.backdrop = backdrop
            piece.row = row
        }
        address.checkId = "browser.address"
        reload.checkId = "browser.bar.reload"
        presses[address] = PressFeedback(address, 0.97f) { swell(address) }
        presses[reload] = PressFeedback(reload, 0.88f) { swell(reload) }
        tabStack.asButton()
        checkId = "browser.phoneBar"
        tabStack.checkId = "browser.showTabs"
        newTab.checkId = "browser.newTab"
        more.checkId = "browser.pageMenu"
        spaces.checkId = "browser.spaces"
        settings.checkId = "browser.settings"
        presses[tabStack] = PressFeedback(tabStack, 0.85f, 0.3f) { swell(tabStack) }
        presses[newTab] = PressFeedback(newTab, 0.95f) { swell(newTab) }
        for (button in listOf(more, spaces, settings)) presses[button] = PressFeedback(button, 0.92f) { swell(button) }
        setOnClickListener { if (collapse >= 1f) onExpand() }
        isClickable = false
        applyStyle()
        refreshTexts()
    }

    private fun applyStyle() {
        tabStack.cardScale = if (isFloating) 0.78f else 1f
        for (button in listOf(newTab, more, spaces, settings, reload)) button.isBare = isFloating
        // The page's load line runs along the docked bar's top, along the bottom of the floating bar's address, and
        // under the buttons, whose New Tab is too short for it, along the screen's edge.
        (loadingLine.parent as? ViewGroup)?.removeView(loadingLine)
        if (hasAddress) address.addView(loadingLine) else addView(loadingLine)
        placeLine()
        for (view in pieces) view.visibility = if (isFloating) VISIBLE else GONE
        for (view in listOf(address, reload)) view.visibility = if (hasAddress) VISIBLE else GONE
        hairline.visibility = if (isFloating) GONE else VISIBLE
        showEdgeBlur()
        pull = 0f
        applyTheme()
        applyAlphas()
        requestLayout()
    }

    /** The page is blurred under the docked bar and around the floating one. The floating pieces are glass either way. */
    var blursPage = true
        set(value) {
            if (field == value) return
            field = value
            showEdgeBlur()
            applyTheme()
        }

    private fun showEdgeBlur() {
        edgeBlur.visibility = if (isFloating && blursPage) VISIBLE else GONE
    }

    /** What the floating bar needs of the window, in dp. */
    fun setRoom(bottom: Float, drop: Float, vanishes: Boolean) {
        if (bottom == bottomInset && drop == this.drop && vanishes == this.vanishes) return
        bottomInset = bottom
        this.drop = drop
        this.vanishes = vanishes
        edgeBlur.follow(collapse, vanishes)
        placeFloating()
    }

    fun setAddress(title: String, isInsecure: Boolean, isLoading: Boolean) {
        val changes = title != address.title || isInsecure != address.isInsecure
        address.isInsecure = isInsecure
        address.title = title
        if (changes) onAddress()
        ViewCompat.setStateDescription(address, title)
        reload.symbol = if (isLoading) "xmark" else "arrow.clockwise"
        reload.contentDescription = context.getString(if (isLoading) R.string.oa_stop_loading else R.string.oa_reload)
        if (isFloating && collapse > 0) placeFloating()
    }

    /** A swipe along the bar carries the name off and the [neighbor]'s in; the buttons beside it leave its way. */
    fun slideAddress(share: Float, neighbor: String? = null) {
        address.setSlide(share, neighbor)
        if (isFloating) applyAlphas()
    }

    fun refreshTexts() {
        address.contentDescription = context.getString(R.string.oa_address)
        reload.contentDescription = context.getString(R.string.oa_reload)
        tabStack.contentDescription = context.getString(R.string.oa_tabs)
        newTab.contentDescription = context.getString(R.string.oa_new_tab)
        more.contentDescription = context.getString(R.string.oa_page_menu)
        spaces.contentDescription = context.getString(R.string.oa_spaces)
        settings.contentDescription = context.getString(R.string.oa_settings)
    }

    fun setDark(dark: Boolean, isAnimated: Boolean = true) {
        if (dark == isDark) return
        isDark = dark
        darkening?.cancel()
        val from = darkness
        val to = if (dark) 1f else 0f
        if (!isAnimated || !isAttachedToWindow) {
            darkness = to
            return applyTheme()
        }
        darkening = animate(0.25f) {
            darkness = from + (to - from) * it
            applyTheme()
        }
    }

    private fun applyTheme() {
        material.style = docked
        hairline.setBackgroundColor(mix(0x1A000000, 0x1AFFFFFF, darkness))
        tabStack.darkness = darkness
        edgeBlur.darkness = darkness
        for (button in listOf(newTab, more, spaces, settings, reload)) button.darkness = darkness
        address.color = SiteName.color(darkness)
        if (isFloating) for (piece in pieces) piece.style = glassStyle
        onShade()
    }

    /** The material fades away with the page's controls unless something scrolls under the bar. */
    fun setSwitcherShare(share: Float, keepsMaterial: Boolean) {
        val moves = isFloating && share != switcherShare
        switcherShare = share
        this.keepsMaterial = keepsMaterial
        applyAlphas()
        if (moves) placeFloating()
    }

    /** The buttons' load line stays on the screen's edge while the bar slides past it. */
    override fun setTranslationY(translationY: Float) {
        super.setTranslationY(translationY)
        placeLine()
    }

    private fun placeLine() {
        loadingLine.translationY = if (style == BarStyle.FLOATING) -translationY else 0f
    }

    private fun applyAlphas() {
        // The line is the page's: not over the tabs, nor under a panel.
        loadingLine.isAway = switcherShare > 0f || isCovered
        if (isFloating) return applyFloatingAlphas()
        val shown = if (isCovered) 0f else 1 - collapse
        show(newTab, shown)
        for (view in pageControls) show(view, shown * (1 - switcherShare))
        for (view in switcherControls) show(view, shown * switcherShare)
        material.paneAlpha = materialAlpha
        hairline.alpha = materialAlpha
        // A tap on the strip brings the bar back, and only once it is all the way down.
        isClickable = collapse >= 1f
        contentDescription = if (isClickable) context.getString(R.string.oa_show_toolbar) else null
    }

    private fun show(view: View, alpha: Float) {
        view.alpha = alpha
        val isEnabled = alpha > 0.5f
        // A disabled button is not told of the finger that lifts, and would stay pressed.
        if (view.isEnabled && !isEnabled) presses[view]?.release()
        view.isEnabled = isEnabled
        // Over the page's buttons: clickable and disabled, it would take their touches until its last trace is gone.
        if (view in switcherControls) view.isClickable = isEnabled
        view.visibility = if (alpha > 0f) VISIBLE else INVISIBLE
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        measure(material, width, height)
        measure(hairline, width, max(1, dp(0.33f).roundToInt()))
        measure(loadingLine, width, dp(LoadingLine.GLOW_ABOVE + LoadingLine.GLOW_BELOW).roundToInt())
        measure(tabStack, dp(76), dp(64))
        measure(newTab, dp(PLUS_WIDTH).roundToInt(), dp(TARGET))
        for (button in listOf(more, spaces, settings)) measure(button, dp(TARGET), dp(TARGET))
        setMeasuredDimension(width, height)
    }

    private fun measure(view: View, width: Int, height: Int) =
        view.measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY))

    // The floating bar

    /** Whether the bar stands as over the switcher: Spaces, New Tab in the middle and Settings. */
    private val isOverSwitcher: Boolean get() = switcherShare > 0.5f

    /** New Tab in the middle, between two circles. */
    private val centersPlus: Boolean get() = isOverSwitcher || !hasAddress

    /** Whether the panel over the bar shows the address it grew out of. */
    val panelShowsAddress: Boolean get() = hasAddress && !isOverSwitcher && panelSource == PanelSource.ADDRESS

    /** Whether the panel over the bar came out of the plus beside the name: all else in their capsule goes along with it. */
    val panelTakesName: Boolean get() = hasAddress && !isOverSwitcher && panelSource == PanelSource.NEW_TAB && pull == 0f

    /** The piece under a finger at [x]; by then the finger may be over the bar, so only the side it is at tells. */
    fun sourceAt(x: Float): PanelSource {
        val plus = if (isOverSwitcher) trailingGlass.left - dp(4) else newTab.left
        return if (!hasAddress || x >= plus) PanelSource.NEW_TAB else PanelSource.ADDRESS
    }

    private val floatingLayout: FloatingBarLayout
        get() = FloatingBarLayout.of(this, sideInsets, hinge)

    /** On the floating bar a press swells the glass with all that stands on it. */
    private fun swell(control: View): SpringValue? {
        if (!isFloating) return null
        val piece = piece(control)
        return swells.getValue(piece).takeUnless { piece === addressGlass && holdsAddress }
    }

    private fun piece(control: View): GlassView = when (control) {
        tabStack, spaces -> leadingGlass
        settings, more -> trailingGlass
        else -> addressGlass
    }

    /** The same few points on every piece, however wide it is. */
    private fun grow(piece: GlassView, share: Float) {
        if (piece.width == 0) return
        val scale = 1 + share * dp(SWELL) / piece.width
        for (view in listOf(piece, address, tabStack, more, reload, spaces, settings, newTab)) {
            if (view !== piece && piece(view) !== piece) continue
            view.pivotX = piece.left + piece.width / 2f - view.left
            view.pivotY = piece.top + piece.height / 2f - view.top
            view.scaleX = scale
            view.scaleY = scale
        }
    }

    private fun placeFloating() {
        if (!isFloating || width == 0) return
        val density = resources.displayMetrics.density
        val layout = floatingLayout
        // The bar with an address shrinks into a pill as the page scrolls; the buttons slide away as the docked bar does.
        val collapse = if (hasAddress) collapse else 0f
        // A pull widens New Tab's own capsule to both sides; beside the address only the plus moves.
        val open = layout.address(if (hasAddress) switcherShare else 1 - pull)
        val mini = layout.mini(address.shrunkWidth / density, bottomInset, drop, vanishes)
        // The side pieces run into the address and are gone inside it.
        val core = RectF(mini.centerX() - 12, mini.centerY() - 12, mini.centerX() + 12, mini.centerY() + 12)
        val capsule = open.toward(mini, collapse)
        val leading = layout.leading.toward(core, collapse)
        val trailing = layout.trailing.toward(core, collapse)
        for ((piece, frame) in listOf(leadingGlass to leading, trailingGlass to trailing, addressGlass to capsule)) {
            put(piece, frame.scaled(density))
            piece.setCorners(piece.height / 2f)
        }
        address.openWidth = layout.address(0f).width() * density
        address.shrink = collapse
        put(address, capsule.scaled(density))
        address.invalidateOutline()
        fun middle(view: View, x: Float, y: Float, size: Float = TARGET.toFloat()) =
            put(view, RectF(x - size / 2, y - TARGET / 2, x + size / 2, y + TARGET / 2).scaled(density))
        middle(tabStack, leading.centerX(), leading.centerY(), 56f)
        middle(spaces, leading.centerX(), leading.centerY())
        middle(settings, trailing.centerX(), trailing.centerY())
        middle(more, trailing.centerX(), trailing.centerY())
        middle(reload, capsule.left + END, capsule.centerY())
        // New Tab does not travel: it fades out in its circle and in in the middle capsule.
        if (centersPlus) middle(newTab, capsule.centerX(), capsule.centerY(), PLUS_WIDTH)
        else middle(newTab, lerp(capsule.right - END, capsule.centerX(), pull), capsule.centerY())
    }

    private fun put(view: View, frame: RectF) {
        val left = frame.left.roundToInt()
        val top = frame.top.roundToInt()
        val right = frame.right.roundToInt()
        val bottom = frame.bottom.roundToInt()
        if (view.width != right - left || view.height != bottom - top || view.isLayoutRequested) measure(view, right - left, bottom - top)
        view.layout(left, top, right, bottom)
    }

    private fun applyFloatingAlphas() {
        // The controls are gone by the middle of the way to the pill; the name stays to the end.
        val shown = if (hasAddress) 1 - min(collapse * 2.6f, 1f) else 1 - collapse
        val glass = if (hasAddress) 1f else 1 - collapse
        val onPage = 1 - min(switcherShare * 2, 1f)
        val overSwitcher = max(switcherShare * 2 - 1, 0f)
        val aside = max(1 - abs(address.slide) * 8, 0f)
        fun part(piece: GlassView) = when {
            !isCovered -> 1f
            piece === addressGlass -> 0f
            else -> sides
        }
        val leading = part(leadingGlass)
        val trailing = part(trailingGlass)
        val middle = part(addressGlass)
        val merged = if (!hasAddress) glass else 1 - ((collapse - 0.5f) * 2).coerceIn(0f, 1f)
        leadingGlass.paneAlpha = leading * merged * (1 - leadingOut)
        trailingGlass.paneAlpha = trailing * merged * (1 - trailingOut)
        addressGlass.paneAlpha = if (isCovered) landing else glass
        // A sheet out of the circle carries the symbol all the way back: never two of them.
        val leadingSymbol = if (leadingOut > 0f) 0f else leading
        val trailingSymbol = if (trailingOut > 0f) 0f else trailing
        material.paneAlpha = 0f
        if (hasAddress) {
            address.nameAlpha = 1 - min(switcherShare * 4, 1f)
            show(address, middle * glass)
            address.isEnabled = !isCovered && collapse < 0.5f && switcherShare < 0.5f
        }
        show(more, trailingSymbol * shown * onPage)
        if (hasAddress) show(reload, middle * shown * aside * onPage)
        show(tabStack, leadingSymbol * shown * onPage)
        show(spaces, leadingSymbol * shown * overSwitcher)
        show(settings, trailingSymbol * shown * overSwitcher)
        val plus = when {
            !hasAddress -> middle
            isOverSwitcher -> middle * overSwitcher
            // It leaves the way of a name that goes to another tab's, and pushes the last one's itself.
            else -> middle * onPage * if (pull > 0f) 1f else aside
        }
        show(newTab, shown * plus)
        // A tap on the pill brings the bar back.
        isClickable = collapse >= 1f
        contentDescription = if (isClickable) context.getString(R.string.oa_show_toolbar) else null
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        // Between the pieces of glass a finger is on the page. The buttons, wide apart over the blur, have the whole width.
        if (hasAddress && event.actionMasked == MotionEvent.ACTION_DOWN && !isOnGlass(event.x, event.y)) return false
        return super.dispatchTouchEvent(event)
    }

    private fun isOnGlass(x: Float, y: Float): Boolean {
        val reach = dp(if (collapse >= 1f) 12 else 4)
        return pieces.any { x >= it.left - reach && x <= it.right + reach && y >= it.top - reach && y <= it.bottom + reach }
    }

    /** The circle under [button] a sheet grows out of; null while the bar does not show it. */
    fun sheetOrigin(button: View): SheetOrigin? {
        fun isShown() = isFloating && collapse == 0f && if (button === tabStack) switcherShare <= 0f else switcherShare >= 1f
        if (!isShown() || isCovered || width == 0) return null
        val isLeading = button !== settings
        val piece = if (isLeading) leadingGlass else trailingGlass
        return object : SheetOrigin {
            override val isReady get() = isShown() && isAttachedToWindow

            override fun frame(into: RectF) {
                val at = IntArray(2)
                getLocationInWindow(at)
                // Held, it is larger than at rest.
                into.set(0f, 0f, piece.width.toFloat(), piece.height.toFloat())
                piece.matrix.mapRect(into)
                into.offset(at[0] + piece.left.toFloat(), at[1] + piece.top.toFloat())
            }

            override val color: Int get() = shaded(GlassStyle.floatingLight, GlassStyle.floatingDark).solid

            override fun drawGlyph(canvas: Canvas) {
                canvas.translate(-button.width / 2f, -button.height / 2f)
                button.draw(canvas)
            }

            override fun setOut(share: Float) {
                if (isLeading) leadingOut = share else trailingOut = share
                applyAlphas()
            }
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        if (isFloating) {
            systemGestureExclusionRects = listOf(Rect(0, 0, right - left, bottom - top))
            val reach = dp(EdgeBlur.REACH).roundToInt()
            measure(edgeBlur, right - left, bottom - top + reach)
            edgeBlur.layout(0, -reach, right - left, bottom - top)
            if (!hasAddress) {
                val line = bottom - top - dp(1f).roundToInt()
                loadingLine.layout(0, line - dp(LoadingLine.GLOW_ABOVE).roundToInt(), right - left, line + dp(LoadingLine.GLOW_BELOW).roundToInt())
            }
            return placeFloating()
        }
        val width = right - left
        material.layout(0, 0, width, bottom - top)
        hairline.layout(0, 0, width, hairline.measuredHeight)
        loadingLine.layout(0, -dp(LoadingLine.GLOW_ABOVE).roundToInt(), width, dp(LoadingLine.GLOW_BELOW).roundToInt())
        val middle = dp((if (isLow) LOW_CONTROL_TOP else CONTROL_TOP) + CONTROL_HEIGHT / 2).roundToInt()
        // Tabs are switched along the whole bar; the system's Back would take a swipe that starts at its ends.
        systemGestureExclusionRects = listOf(Rect(0, 0, width, bottom - top))
        // Beside a side inset the controls move in by most of it.
        val start = max(sideInsets.first - dp(24), 0)
        val end = max(sideInsets.second - dp(8), 0)
        val round = dp(24 + ROUND_SIDE / 2).roundToInt()
        place(newTab, capsuleCenter(width), middle)
        place(tabStack, start + dp(9 + 38), middle)
        place(spaces, start + round, middle)
        place(more, width - end - round, middle)
        place(settings, width - end - round, middle)
    }

    private fun place(view: View, x: Int, y: Int) =
        view.layout(x - view.measuredWidth / 2, y - view.measuredHeight / 2, x + view.measuredWidth / 2, y + view.measuredHeight / 2)

    private fun capsuleCenter(width: Int): Int {
        val middle = width / 2
        val half = dp(PLUS_WIDTH / 2).roundToInt()
        val hinge = hinge ?: return middle
        val isClear = middle + half < hinge.first || middle - half > hinge.last
        return if (isClear) middle else hinge.last + dp(16) + half
    }

    /** New Tab's capsule in this view. */
    fun capsule(into: Rect) {
        if (isFloating) return addressGlass.run { into.set(left, top, right, bottom) }
        val half = dp(CONTROL_HEIGHT / 2).roundToInt()
        val middle = (newTab.top + newTab.bottom) / 2
        into.set(newTab.left, middle - half, newTab.right, middle + half)
    }

    /** The controls beside New Tab, for the edge of a panel that covers the bar. */
    fun drawSideControls(canvas: Canvas) {
        if (isFloating) {
            val beside = when {
                panelShowsAddress -> listOf(newTab, reload)
                // The panel has only the plus of all the capsule holds.
                panelTakesName -> listOf(address, reload)
                else -> emptyList()
            }
            for (view in beside) canvas.withTranslation(
                view.left.toFloat(), (view.top - addressGlass.top).toFloat(), view::draw,
            )
            return
        }
        for (view in if (switcherShare > 0.5f) switcherControls else pageControls) {
            canvas.save()
            canvas.translate(view.left.toFloat(), view.top.toFloat())
            view.draw(canvas)
            canvas.restore()
        }
    }

    // Dragging

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var velocity: VelocityTracker? = null
    private var downX = 0f
    private var downY = 0f
    private var isDragging = false
    private var isRefused = false

    /** The name in the pill is a button too, and would keep the tap that brings the bar back. */
    override fun onInterceptTouchEvent(event: MotionEvent): Boolean = track(event) || collapse >= 1f

    @SuppressLint("ClickableViewAccessibility") // The click is the strip's, and super performs it.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (track(event)) return true
        super.onTouchEvent(event)
        return true
    }

    private fun track(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (velocity != null) return isDragging
                velocity = VelocityTracker.obtain()
                downX = event.rawX
                downY = event.rawY
                isDragging = false
                isRefused = false
                drag?.prepare()
            }
            MotionEvent.ACTION_MOVE -> {
                val dx = event.rawX - downX
                val dy = event.rawY - downY
                if (!isDragging && !isRefused && max(abs(dx), abs(dy)) > slop) {
                    val isSideways = isSideways(dx, dy)
                    val x = event.x - dx
                    if (isFloating) panelSource = sourceAt(x)
                    val isOnStack = switcherShare == 0f && collapse < 0.5f &&
                        x >= tabStack.left - dp(8) && x <= tabStack.right + dp(8)
                    // A thumb's swipe is an arc: one that starts downward waits to show where it goes.
                    if (isSideways || dy < 0) {
                        isDragging = drag?.begin(event.rawX, event.rawY, isSideways, dx < 0, isOnStack) == true
                        isRefused = !isDragging
                    } else {
                        isRefused = dy > slop * 4
                    }
                }
                addMovement(event)
                if (isDragging) drag?.move(event.rawX, event.rawY, dx, dy)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                addMovement(event)
                val tracker = velocity
                velocity = null
                if (isDragging) {
                    isDragging = false
                    tracker?.computeCurrentVelocity(1000)
                    drag?.end(
                        event.rawX - downX, event.rawY - downY, tracker?.xVelocity ?: 0f, tracker?.yVelocity ?: 0f,
                        event.actionMasked == MotionEvent.ACTION_CANCEL,
                    )
                    tracker?.recycle()
                    return true
                }
                tracker?.recycle()
            }
        }
        return isDragging
    }

    /** The bar slides under the finger, so only the screen's coordinates are steady. */
    private fun addMovement(event: MotionEvent) {
        val copy = MotionEvent.obtain(event)
        copy.setLocation(event.rawX, event.rawY)
        velocity?.addMovement(copy)
        copy.recycle()
    }

    fun onHold(view: View, action: () -> Unit) = view.setOnLongClickListener {
        Haptics.medium(view)
        action()
        true
    }

    companion object {
        private const val CONTROL_TOP = 12f
        private const val LOW_CONTROL_TOP = 6f

        /** The most of the gesture strip kept clear: makers report up to 48, and the way home needs no more than this. */
        private const val GESTURES = 24f
        private const val LOW_GESTURES = 14f

        /** A window lower than this is a phone on its side. */
        const val LOW_WINDOW = 480f
        const val CONTROL_HEIGHT = 40f

        /** A taller strip at the bottom holds the system's buttons, which the controls must not reach into. */
        private const val BUTTONS = 34f
        const val PLUS_WIDTH = 76f

        /** How much wider a piece of glass gets under a finger. */
        private const val SWELL = 8f
        const val ROUND_SIDE = 34f
        private const val TARGET = 48

        /** From the end of the address's capsule to the middle of the button there. */
        private const val END = 24f

        /** Whether the system's navigation, [bottom] dp high, is its buttons or a taskbar and not the line of the way home. */
        fun hasButtons(bottom: Float): Boolean = bottom > BUTTONS

        /**
         * Room for the controls and the system's navigation, or only the navigation's strip, in dp. The controls stand
         * above [gestures]: a swipe up from them there would go home. Over the system's buttons, or a tablet's taskbar,
         * they keep the same gap below as above. A bar that [hides] leaves the window when collapsed, except over the
         * system's buttons: a site's own footer would go under them.
         */
        fun height(bottom: Float, gestures: Float, isCollapsed: Boolean, isLow: Boolean = false, hides: Boolean = false): Float = when {
            isCollapsed -> if (hides && !hasButtons(bottom)) 0f else max(bottom, 12f)
            hasButtons(bottom) -> 2 * (if (isLow) LOW_CONTROL_TOP else CONTROL_TOP) + CONTROL_HEIGHT + bottom
            isLow -> LOW_CONTROL_TOP + CONTROL_HEIGHT + LOW_GESTURES
            else -> CONTROL_TOP + CONTROL_HEIGHT + min(max(max(bottom - 10, 12f), gestures), GESTURES)
        }

        /** A sideways swipe may rise or fall on its way; only a clear pull is up or down. */
        fun isSideways(dx: Float, dy: Float): Boolean = abs(dx) > abs(dy) * 0.7f
    }
}

/** A round button or a capsule on the bar, smaller than the area that takes its taps. */
@SuppressLint("ViewConstructor")
class BarButton(
    context: Context, symbol: String, private val size: Float, private val weight: SymbolWeight, private val shownWidth: Float,
    private val shownHeight: Float,
) : View(context) {
    private var glyph = Symbols.drawable(context, symbol, size, weight).mutate()

    var symbol = symbol
        set(value) {
            if (field == value) return
            field = value
            glyph = Symbols.drawable(context, value, size, weight).mutate()
            glyph.setTint(mix(0xFF363636.toInt(), -1, darkness))
            invalidate()
        }
    private val badge = Symbols.drawable(context, "lock.slash.fill", 9f, SymbolWeight.SEMIBOLD).mutate()
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val border = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = max(1f, dp(0.33f))
    }
    private val badgeFill = Paint(Paint.ANTI_ALIAS_FLAG)

    /** On the floating bar's glass a control is only its glyph; the lock stands by the address there. */
    var isBare = false
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    /** 0 to 1: how dark the bar is. */
    var darkness = 0f
        set(value) {
            field = value
            fill.color = mix(0x1A000000, 0x1FFFFFFF, value)
            border.color = mix(0x1F000000, 0x14FFFFFF, value)
            glyph.setTint(mix(0xFF363636.toInt(), -1, value))
            badgeFill.color = mix(-1, 0xFF000000.toInt(), value)
            badgeFill.setShadowLayer(dp(3f), 0f, 0f, mix(0x24000000, 0, value))
            invalidate()
        }

    /** The page came over plain http. */
    var showsInsecure = false
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    init {
        badge.setTint(0xFF8B8B90.toInt())
        asButton()
        darkness = 0f
    }

    override fun onDraw(canvas: Canvas) {
        val x = width / 2f
        val y = height / 2f
        if (isBare) return draw(glyph, canvas, x, y)
        val halfWidth = dp(shownWidth) / 2
        val halfHeight = dp(shownHeight) / 2
        canvas.drawRoundRect(x - halfWidth, y - halfHeight, x + halfWidth, y + halfHeight, halfHeight, halfHeight, fill)
        val inset = border.strokeWidth / 2
        canvas.drawRoundRect(
            x - halfWidth + inset, y - halfHeight + inset, x + halfWidth - inset, y + halfHeight - inset,
            halfHeight - inset, halfHeight - inset, border,
        )
        draw(glyph, canvas, x, y)
        if (showsInsecure) {
            canvas.drawCircle(x + dp(12.8f), y - dp(13.2f), dp(18.7f) / 2, badgeFill)
            draw(badge, canvas, x + dp(12.8f), y - dp(13.2f))
        }
    }

    private fun draw(symbol: android.graphics.drawable.Drawable, canvas: Canvas, x: Float, y: Float) {
        val width = symbol.intrinsicWidth
        val height = symbol.intrinsicHeight
        val left = (x - width / 2f).roundToInt()
        val top = (y - height / 2f).roundToInt()
        symbol.setBounds(left, top, left + width, top + height)
        symbol.draw(canvas)
    }
}
