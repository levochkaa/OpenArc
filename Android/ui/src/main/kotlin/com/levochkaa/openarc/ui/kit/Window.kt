package com.levochkaa.openarc.ui.kit

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.PointF
import android.graphics.Rect
import android.hardware.Sensor
import android.hardware.SensorManager
import android.os.Build
import android.os.SystemClock
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.EditText
import android.widget.FrameLayout
import androidx.activity.BackEventCompat
import androidx.activity.OnBackPressedCallback
import androidx.core.graphics.Insets
import androidx.core.graphics.withMatrix
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsAnimationCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.children
import androidx.lifecycle.lifecycleScope
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import com.levochkaa.openarc.engine.PageLayer
import com.levochkaa.openarc.engine.placeIn
import com.levochkaa.openarc.ui.R
import kotlin.math.hypot
import kotlin.math.max
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/** Room the system takes at the window's edges, and the fold across it, in pixels. */
data class WindowEdges(
    /** Bars and the cutout. */
    val bars: Insets = Insets.NONE,
    /** Where a finger that comes down is the system's, whatever is there: the way home at the bottom. */
    val gestures: Insets = Insets.NONE,
    /** The keyboard's height from the window's bottom edge; it follows its animation. */
    val keyboard: Int = 0,
    /** What parts the window in two while the device stands half open; no control crosses it. */
    val fold: Rect? = null,
) {
    /** What the bottom of a scrolling screen has to stay clear of. */
    val bottom: Int get() = maxOf(bars.bottom, keyboard)

    /** An upright fold: the device is held like a book. */
    val spine: Rect? get() = fold?.takeIf { it.height() > it.width() }

    /** A column in the middle of the window, [width] wide, is between [bars]' left and this: before the spine. */
    fun columnEnd(width: Int): Int = spine?.left ?: (width - bars.right)

    /** How far such a column's middle is from the window's own. */
    fun columnShift(width: Int): Float = if (spine == null) 0f else (bars.left + columnEnd(width) - width) / 2f

    /** Clear of the bars and the keyboard, on the side of the fold where the point is. */
    fun side(x: Float, y: Float, width: Int, height: Int): Rect {
        val area = Rect(bars.left, bars.top, width - bars.right, height - bottom)
        val fold = fold ?: return area
        when {
            spine != null -> if (x <= fold.centerX()) area.right = fold.left else area.left = fold.right
            y <= fold.centerY() -> area.bottom = minOf(area.bottom, fold.top)
            fold.bottom < area.bottom -> area.top = fold.bottom
        }
        return area
    }

    /** Where a card or a question stands: before a spine, and under a lying fold unless the keyboard leaves no room. */
    fun middle(width: Int, height: Int): Rect {
        val lying = fold?.takeIf { spine == null } ?: return side(0f, 0f, width, height)
        val isUnder = height - bottom - lying.bottom >= (lying.top - bars.top) * 0.6f
        return side(0f, if (isUnder) height.toFloat() else 0f, width, height)
    }
}

/**
 * The activity's root view: [content], which glass sees, and above it the sheets, menus and alerts, topmost last. Views
 * of the activity find it through [Context.window]. Everything stays in one Android window, so glass, the keyboard and
 * the state survive a fold or a rotation together.
 */
class WindowView(
    context: Context,
    folds: Flow<FoldingFeature?> = WindowInfoTracker.getOrCreate(context).windowLayoutInfo(context.activity)
        .map { info -> info.displayFeatures.filterIsInstance<FoldingFeature>().firstOrNull { it.isSeparating } },
) : FrameLayout(context) {
    /** Something over the content. Back closes the topmost one first. */
    interface Overlay {
        val view: View

        /** On its way out: it no longer stands in the way of what comes next. */
        val isClosing: Boolean get() = false

        /** Something else comes up while this is on its way out: it is gone at once. */
        fun endClosing() {}

        /** Fills the window up to the system's bars and says how their icons look on it; null leaves that to what is below. */
        val hasDarkIcons: Boolean? get() = null

        /** The same of the buttons at the bottom, for what reaches only that edge. */
        val hasDarkBottomIcons: Boolean? get() = hasDarkIcons

        /** Back was pressed or Escape hit; false leaves it to what is below. */
        fun onBack(): Boolean

        /** The person is pulling the edge: 0 to 1, and null when they let go without going back. */
        fun onBackProgress(progress: Float?) {}

        /** The page is asked for: a sheet or a menu over it leaves. A question stays. */
        fun onShowPage() {}
    }

    val content = GlassBackdrop(context)

    /** The shell's own controls between the content and the overlays: glass over [content] cannot be inside it. */
    val chrome: FrameLayout = object : FrameLayout(context) {
        override fun addChildrenForAccessibility(out: ArrayList<View>) {
            super.addChildrenForAccessibility(out)
            catcher?.let(out::readLast)
        }
    }

    /** The content and the chrome over it, a panel too: what a menu or a question lies on. */
    internal val scene = GlassBackdrop(context)

    /** The layer of the page in [content], for the glass over it. */
    var pageLayer: PageLayer? = null
        set(value) {
            field = value
            content.layer = value
            scene.layer = value
            value?.onPicture = {
                content.invalidateGlass()
                scene.invalidateGlass()
            }
        }

    /** Lies in [chrome] under a panel; a touch closes that. */
    var catcher: View? = null
    private val overlays = mutableListOf<Overlay>()
    private val layer = FrameLayout(context)

    /** What the bar or a panel shows in front of the overlays, such as a toast. */
    val top = FrameLayout(context)

    var edges = WindowEdges()
        private set
    private val edgeListeners = mutableSetOf<(WindowEdges) -> Unit>()

    /** Back with no overlay open; the shell sets it. */
    var shellBack: Overlay? = null
        set(value) {
            field = value
            updateBack()
        }

    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() {
            // Nothing but a sheet on its way out: a hurried second Back does not leave the app.
            val top = topOverlay ?: shellBack ?: overlays.lastOrNull()
            top?.onBackProgress(null)
            if (top?.onBack() != true) context.activity.moveTaskToBack(true)
        }

        override fun handleOnBackProgressed(backEvent: BackEventCompat) {
            (topOverlay ?: shellBack)?.onBackProgress(backEvent.progress)
        }

        override fun handleOnBackCancelled() {
            (topOverlay ?: shellBack)?.onBackProgress(null)
        }
    }

    init {
        // With the focus nowhere in this view, dispatchKeyEvent does not hear of a key.
        addOnUnhandledKeyEventListener { _, event ->
            !hasFocus() && if (overlays.isEmpty()) onKey(event) else closesOverlay(event)
        }
        scene.addView(content, frame())
        scene.addView(chrome, frame())
        addView(scene, frame())
        addView(layer, frame())
        addView(top, frame())
        context.activity.window.decorView.setTag(R.id.kit_window, this)
        context.activity.onBackPressedDispatcher.addCallback(back)
        context.activity.lifecycleScope.launch(Dispatchers.Main) { folds.collect { set(edges.copy(fold = it?.bounds)) } }
        ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
            update(insets, keyboard = null)
            insets
        }
        ViewCompat.setWindowInsetsAnimationCallback(
            this,
            object : WindowInsetsAnimationCompat.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
                override fun onPrepare(animation: WindowInsetsAnimationCompat) {
                    if (animation.typeMask and WindowInsetsCompat.Type.ime() != 0) keyboardAnimations++
                }

                override fun onProgress(
                    insets: WindowInsetsCompat,
                    running: MutableList<WindowInsetsAnimationCompat>,
                ): WindowInsetsCompat {
                    update(insets, insets.getInsets(WindowInsetsCompat.Type.ime()).bottom)
                    return insets
                }

                override fun onEnd(animation: WindowInsetsAnimationCompat) {
                    if (animation.typeMask and WindowInsetsCompat.Type.ime() == 0) return
                    keyboardAnimations--
                    ViewCompat.getRootWindowInsets(this@WindowView)?.let { update(it, keyboard = null) }
                }
            },
        )
    }

    private var keyboardAnimations = 0

    private fun update(insets: WindowInsetsCompat, keyboard: Int?) {
        val bars = WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
        set(edges.copy(
            bars = insets.getInsets(bars),
            gestures = insets.getInsets(WindowInsetsCompat.Type.mandatorySystemGestures()).let {
                Insets.of(it.left, it.top, it.right, max(it.bottom, homeGesture()))
            },
            // The end state arrives before the animation starts, and the animation reports each step after.
            keyboard = keyboard
                ?: if (keyboardAnimations > 0) edges.keyboard else insets.getInsets(WindowInsetsCompat.Type.ime()).bottom,
        ))
    }

    /** How high the way home starts. A phone that hides its line at the bottom counts no room for the gesture. */
    @SuppressLint("DiscouragedApi", "InternalInsetResource")
    private fun homeGesture(): Int {
        val mode = resources.getIdentifier("config_navBarInteractionMode", "integer", "android")
        val height = resources.getIdentifier("navigation_bar_gesture_height", "dimen", "android")
        val isOn = mode != 0 && height != 0 && resources.getInteger(mode) == 2
        return if (isOn) resources.getDimensionPixelSize(height) else 0
    }

    private fun set(new: WindowEdges) {
        if (new == edges) return
        edges = new
        edgeListeners.toList().forEach { it(new) }
    }

    fun onEdges(owner: View, listener: (WindowEdges) -> Unit) {
        val attach = {
            edgeListeners += listener
            listener(edges)
        }
        if (owner.isAttachedToWindow) attach()
        owner.addOnAttachStateChangeListener(object : OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(view: View) = attach()

            override fun onViewDetachedFromWindow(view: View) {
                edgeListeners -= listener
            }
        })
    }

    /** A panel of the shell's is over the page: a screen reader stays in it. */
    var hasPanel = false
        set(value) {
            if (field == value) return
            if (value) markReading()
            field = value
            updateBack()
            if (!value) goOnReading()
        }

    /** What a screen reader was at before a panel or an overlay came up. */
    private var readBelow: View? = null

    private fun markReading() {
        if (readBelow?.isAttachedToWindow == true) return
        val manager = context.getSystemService(AccessibilityManager::class.java)
        readBelow = if (manager?.isTouchExplorationEnabled == true) read(this) else null
    }

    private fun read(view: View): View? {
        if (view.isAccessibilityFocused) return view
        return (view as? ViewGroup)?.children?.firstNotNullOfOrNull(::read)
    }

    /** Back at the button that opened what is gone now, and not at the top of the window. */
    private fun goOnReading() {
        if (overlays.isNotEmpty() || hasPanel) return
        val view = readBelow ?: return
        readBelow = null
        // The controls are only on their way back.
        postDelayed({
            if (view.isAttachedToWindow) view.performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
        }, 100)
    }

    private var lastDown: PointF? = null

    /** The finger came down where it did the last time. */
    private var isSamePlace = false

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            val slop = ViewConfiguration.get(context).scaledDoubleTapSlop
            isSamePlace = lastDown?.let { hypot(event.x - it.x, event.y - it.y) < slop } == true
            lastDown = PointF(event.x, event.y)
        }
        return super.dispatchTouchEvent(event)
    }

    /**
     * Whether what has been leaving since [start], in uptime milliseconds, lets the finger that came down through to
     * what is under it. Only the second tap of a double tap has to wait, or it would hit a link.
     */
    fun passesTouch(start: Long): Boolean =
        !isSamePlace || SystemClock.uptimeMillis() - start > DOUBLE_TAP * Motion.scale

    /** What had the focus under the first overlay. */
    private var focusBelow: View? = null

    fun show(overlay: Overlay) {
        overlays.filter { it.isClosing }.forEach(Overlay::endClosing)
        if (overlays.isEmpty()) {
            markReading()
            focusBelow = content.findFocus()
            // Or the page would go on taking the keys.
            content.descendantFocusability = FOCUS_BLOCK_DESCENDANTS
            focusBelow?.clearFocus()
        }
        overlays += overlay
        layer.addView(overlay.view, frame())
        updateBack()
        onOverlays()
    }

    fun remove(overlay: Overlay) {
        if (!overlays.remove(overlay)) return
        layer.removeView(overlay.view)
        updateBack()
        if (overlays.isNotEmpty()) return onOverlays()
        updateFocus()
        focusBelow?.takeIf { it.isAttachedToWindow && findFocus() == null }?.requestFocus()
        focusBelow = null
        goOnReading()
        onOverlays()
    }

    /** Search has the keyboard: a page that is still opening takes the focus otherwise, and typing goes nowhere. */
    var keepsFocus = false
        set(value) {
            field = value
            updateFocus()
        }

    private fun updateFocus() {
        content.descendantFocusability = if (keepsFocus || overlays.isNotEmpty()) FOCUS_BLOCK_DESCENDANTS else FOCUS_BEFORE_DESCENDANTS
    }

    /** An overlay came or left. */
    var onOverlays: () -> Unit = {}

    /**
     * An opaque overlay fills the window, so nothing behind it is drawn. Android 10 also loses the overlay's round
     * shapes otherwise: it draws them together with those behind, under the overlay's own background.
     */
    var hidesBehind = false
        set(value) {
            field = value
            val visibility = if (value) INVISIBLE else VISIBLE
            content.visibility = visibility
            chrome.visibility = visibility
        }

    fun closeForPage() = overlays.reversed().forEach { it.onShowPage() }

    val hasOverlays: Boolean get() = overlays.isNotEmpty()

    /** What the topmost overlay with a say wants of the system's icons. */
    val hasDarkIcons: Boolean? get() = overlays.asReversed().firstNotNullOfOrNull { it.hasDarkIcons }
    val hasDarkBottomIcons: Boolean? get() = overlays.asReversed().firstNotNullOfOrNull { it.hasDarkBottomIcons }

    /** The one that stays on top, if any. */
    val topOverlay: Overlay? get() = overlays.lastOrNull { !it.isClosing }

    /** A sheet, menu or question is over the page and stays there. */
    val isCovered: Boolean get() = overlays.any { !it.isClosing }

    private fun updateBack() {
        back.isEnabled = overlays.isNotEmpty() || shellBack != null
        fun reading(isHidden: Boolean) =
            if (isHidden) View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS else View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        content.importantForAccessibility = reading(overlays.isNotEmpty() || hasPanel)
        chrome.importantForAccessibility = reading(overlays.isNotEmpty())
        overlays.forEachIndexed { index, overlay ->
            overlay.view.importantForAccessibility = if (index == overlays.lastIndex) {
                View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
            } else {
                View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            }
        }
    }

    /** A key with no overlay open, before the page, which takes every key it gets. */
    var onKey: (KeyEvent) -> Boolean = { false }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        val layer = pageLayer ?: return
        layerPlace = placeOfLayer()
        val place = layerPlace ?: return
        if (canvas.isHardwareAccelerated) canvas.withMatrix(place) { layer.place(this) }
    }

    /** From the layer's pixels to the window's; null while no page shows. */
    private fun placeOfLayer() = pageLayer?.hole?.takeIf { it.isShown }?.placeIn(this)
    private var layerPlace: Matrix? = null

    /** The page moves with views that are not drawn again for it, and its layer is to go along in the same frame. */
    private val layerFollows = ViewTreeObserver.OnPreDrawListener {
        if (pageLayer != null && placeOfLayer() != layerPlace) invalidate()
        true
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        viewTreeObserver.addOnPreDrawListener(layerFollows)
    }

    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnPreDrawListener(layerFollows)
        super.onDetachedFromWindow()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (overlays.isEmpty()) return onKey(event) || super.dispatchKeyEvent(event)
        // A text field would keep Escape and only lose its focus.
        if (!(event.isEscape && findFocus() is EditText) && super.dispatchKeyEvent(event)) return true
        return closesOverlay(event)
    }

    private val KeyEvent.isEscape get() = keyCode == KeyEvent.KEYCODE_ESCAPE && action == KeyEvent.ACTION_DOWN

    private fun closesOverlay(event: KeyEvent) = event.isEscape && overlays.last().onBack()

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        refreshTheme()
    }

    /** An unfolded phone that opens wider than tall. Known before the children measure themselves. */
    var isPassport = false
        private set

    private val isFoldable = context.isFoldable

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val density = resources.displayMetrics.density
        isPassport = isFoldable &&
            isPassportShaped(MeasureSpec.getSize(widthSpec) / density, MeasureSpec.getSize(heightSpec) / density)
        super.onMeasure(widthSpec, heightSpec)
    }

    /** A window this wide shows sheets as cards in its middle, whatever the device is. */
    val isWide: Boolean get() = width >= dp(600)

    private companion object {
        /** In milliseconds: the second tap of a hurried pair has come by then. */
        const val DOUBLE_TAP = 220f
    }
}

/** Not every maker names the feature, so the sensor itself counts too. */
internal val Context.isFoldable: Boolean
    get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && (
        packageManager.hasSystemFeature(PackageManager.FEATURE_SENSOR_HINGE_ANGLE) ||
            getSystemService(SensorManager::class.java)?.getDefaultSensor(Sensor.TYPE_HINGE_ANGLE) != null
        )

/**
 * In dp: the shape of a phone that unfolds like a passport. A tablet, a phone that unfolds into a square or a tall page,
 * and a phone that unfolds twice, as large as a tablet, are not.
 */
internal fun isPassportShaped(width: Float, height: Float) = height in 480f..760f && width / height in 1.25f..1.6f

val Context.window: WindowView
    get() = activity.window.decorView.getTag(R.id.kit_window) as WindowView
