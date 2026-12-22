package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.content.res.Configuration
import android.view.KeyEvent
import android.view.View
import android.widget.EditText
import android.widget.FrameLayout
import androidx.activity.BackEventCompat
import androidx.activity.OnBackPressedCallback
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsAnimationCompat
import androidx.core.view.WindowInsetsCompat
import com.levochkaa.openarc.ui.R

/** Room the system takes at the window's edges, in pixels. */
data class WindowEdges(
    /** Bars and the cutout. */
    val bars: Insets = Insets.NONE,
    /** Where the system's own gestures start. */
    val gestures: Insets = Insets.NONE,
    /** The keyboard's height from the window's bottom edge; it follows its animation. */
    val keyboard: Int = 0,
) {
    /** What the bottom of a scrolling screen has to stay clear of. */
    val bottom: Int get() = maxOf(bars.bottom, keyboard)
}

/**
 * The activity's root view: [content], which glass sees, and above it the sheets, menus and alerts, topmost last. Views
 * of the activity find it through [Context.window]. Everything stays in one Android window, so glass, the keyboard and
 * the state survive a fold or a rotation together.
 */
class WindowView(context: Context) : FrameLayout(context) {
    /** Something over the content. Back closes the topmost one first. */
    interface Overlay {
        val view: View

        /** Back was pressed or Escape hit; false leaves it to what is below. */
        fun onBack(): Boolean

        /** The person is pulling the edge: 0 to 1, and null when they let go without going back. */
        fun onBackProgress(progress: Float?) {}

        /** The page is asked for: a sheet or a menu over it leaves. A question stays. */
        fun onShowPage() {}
    }

    val content = GlassBackdrop(context)

    /** The shell's own controls between the content and the overlays: glass over [content] cannot be inside it. */
    val chrome = FrameLayout(context)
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
            val top = overlays.lastOrNull() ?: shellBack
            top?.onBackProgress(null)
            if (top?.onBack() != true) context.activity.moveTaskToBack(true)
        }

        override fun handleOnBackProgressed(backEvent: BackEventCompat) {
            (overlays.lastOrNull() ?: shellBack)?.onBackProgress(backEvent.progress)
        }

        override fun handleOnBackCancelled() {
            (overlays.lastOrNull() ?: shellBack)?.onBackProgress(null)
        }
    }

    init {
        addView(content, frame())
        addView(chrome, frame())
        addView(layer, frame())
        addView(top, frame())
        context.activity.window.decorView.setTag(R.id.kit_window, this)
        context.activity.onBackPressedDispatcher.addCallback(back)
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
        val new = WindowEdges(
            bars = insets.getInsets(bars),
            gestures = insets.getInsets(WindowInsetsCompat.Type.systemGestures()),
            // The end state arrives before the animation starts, and the animation reports each step after.
            keyboard = keyboard
                ?: if (keyboardAnimations > 0) edges.keyboard else insets.getInsets(WindowInsetsCompat.Type.ime()).bottom,
        )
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

    fun show(overlay: Overlay) {
        overlays += overlay
        layer.addView(overlay.view, frame())
        updateBack()
        if (overlays.size == 1) onOverlays()
    }

    fun remove(overlay: Overlay) {
        if (!overlays.remove(overlay)) return
        layer.removeView(overlay.view)
        updateBack()
        if (overlays.isEmpty()) onOverlays()
    }

    /** The first overlay came or the last one left. */
    var onOverlays: () -> Unit = {}

    fun closeForPage() = overlays.reversed().forEach { it.onShowPage() }

    val hasOverlays: Boolean get() = overlays.isNotEmpty()

    private fun updateBack() {
        back.isEnabled = overlays.isNotEmpty() || shellBack != null
        val hidden = if (overlays.isEmpty()) View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        else View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        content.importantForAccessibility = hidden
        chrome.importantForAccessibility = hidden
        overlays.forEachIndexed { index, overlay ->
            overlay.view.importantForAccessibility = if (index == overlays.lastIndex) {
                View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
            } else {
                View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            }
        }
    }

    private fun goBack() = (overlays.lastOrNull() ?: shellBack)?.onBack() ?: false

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val isEscape = event.keyCode == KeyEvent.KEYCODE_ESCAPE && event.action == KeyEvent.ACTION_DOWN
        // A text field would keep the key and only lose its focus. A page may want it for itself.
        if (!(isEscape && findFocus() is EditText) && super.dispatchKeyEvent(event)) return true
        if (!isEscape) return false
        return (overlays.lastOrNull() ?: shellBack)?.onBack() ?: false
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        refreshTheme()
    }

    /** A window this wide shows sheets as cards in its middle, whatever the device is. */
    val isWide: Boolean get() = width >= dp(600)
}

val Context.window: WindowView
    get() = activity.window.decorView.getTag(R.id.kit_window) as WindowView
