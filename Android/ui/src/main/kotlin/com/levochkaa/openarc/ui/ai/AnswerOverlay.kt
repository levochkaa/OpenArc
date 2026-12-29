package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import androidx.core.view.ViewCompat
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WindowEdges
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.blockTouches
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hasDarkStatusIcons
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.kit.withNight

/** The full-window reading surface for a page's summary and an answer: a dark blur that comes in over the page. */
@SuppressLint("ViewConstructor")
internal abstract class AnswerOverlay(context: Context, title: String) :
    FrameLayout(context.withNight(true)), WindowView.Overlay {
    protected val window = context.window
    private val glass = GlassView(getContext()).apply {
        backdrop = window.content
        style = GlassStyle.reading
    }

    /** How much of the glass is there. The page blurs and darkens under it, where the device can; else the glass fades in. */
    private var presence = 0f
        set(value) {
            field = value
            if (GlassLevel.current <= GlassLevel.BLUR) glass.clarity = 1 - value else glass.paneAlpha = value
        }
    protected val heading = getContext().text(TextStyle.HEADLINE, title).apply {
        gravity = Gravity.CENTER
        ViewCompat.setAccessibilityHeading(this, true)
    }

    /** A light capsule, 112 by 48 dp. */
    protected val closeButton = getContext().symbolButton(
        "xmark", 17f, getContext().getString(R.string.oa_close), SymbolWeight.BOLD, { Color.BLACK },
    ) { close() }.apply { background = rounded(0xD6FFFFFF.toInt(), dp(24f)) }
    protected var edges = WindowEdges()
        private set

    /** What fades in with the title once the blur is on its way. */
    protected abstract val appearing: List<View>
    override var isClosing = false
        protected set
    protected var isOpen = false
        private set

    /** Another page comes up under it, so it only fades: the page it came from is not there to go back to. */
    protected var isForPage = false
        private set
    private var hadDarkIcons = false

    override val view: View get() = this
    override val hasDarkIcons get() = false

    init {
        blockTouches()
        addView(glass, frame())
        presence = 0f
        ViewCompat.setAccessibilityPaneTitle(this, title)
        window.onEdges(this) {
            edges = it
            requestLayout()
        }
    }

    fun show() {
        window.hideKeyboard()
        window.show(this)
        hadDarkIcons = context.activity.window.hasDarkStatusIcons
        context.activity.window.hasDarkStatusIcons = false
        val fading = listOf(heading, closeButton) + appearing
        fading.forEach { it.alpha = 0f }
        post {
            animate(0.43f, onEnd = {
                isOpen = true
                if (!isClosing) onOpened()
            }) {
                if (isClosing) return@animate
                presence = it
                moveIn(it)
            }
            animate(0.26f, Curves.easeInOut, delay = 0.19f) { share -> if (!isClosing) fading.forEach { it.alpha = share } }
        }
    }

    fun close() {
        if (isClosing) return
        isClosing = true
        window.hideKeyboard()
        onClosing()
        val from = presence
        animate(0.32f, onEnd = {
            context.activity.window.hasDarkStatusIcons = hadDarkIcons
            window.remove(this)
            onClosed()
        }) {
            presence = from * (1 - it)
            for (child in listOf(heading, closeButton) + appearing) child.alpha = minOf(child.alpha, 1 - it)
            moveOut(it)
        }
    }

    protected open fun moveIn(share: Float) {}

    protected open fun moveOut(share: Float) {}

    protected open fun onOpened() {}

    protected open fun onClosing() {}

    protected open fun onClosed() {}

    override fun onBack(): Boolean {
        close()
        return true
    }

    override fun onShowPage() {
        if (isClosing) return
        isForPage = true
        close()
    }
}
