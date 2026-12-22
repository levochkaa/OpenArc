package com.levochkaa.openarc.engine.webview

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.WindowInsets
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.core.graphics.Insets
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.isVisible
import com.levochkaa.openarc.engine.PageInsets

/**
 * Holds the pages behind the browser's bars. A page starts below the top inset, which the browser fills with an opaque
 * strip anyway: WebView cannot move a header pinned to the top. It reaches behind the bottom bar and learns its height
 * as a safe area.
 */
@SuppressLint("ViewConstructor")
internal class PageHost(context: Context) : FrameLayout(context) {
    private var fullscreen: View? = null
    private var windowInsets: WindowInsets? = null

    var insets = PageInsets()
        set(value) {
            if (field == value) return
            val movesPages = value.copy(bottom = 0) != field.copy(bottom = 0)
            field = value
            if (movesPages) pages().forEach { it.layoutParams = pageParams() }
            pages().forEach(::tellInsets)
        }

    fun addPage(page: WebView, isShown: Boolean) {
        addView(page, 0, pageParams())
        setShown(page, isShown)
        tellInsets(page)
    }

    /** A hidden page keeps its place, so its picture can be taken, but stops drawing and playing animations. */
    fun setShown(page: WebView?, isShown: Boolean) {
        page?.visibility = if (isShown) VISIBLE else INVISIBLE
    }

    fun pull(offset: Float) = pages().forEach { it.translationY = if (it.isVisible) offset else 0f }

    fun showFullscreen(content: View?) {
        fullscreen?.let(::removeView)
        fullscreen = content
        content?.let {
            it.setBackgroundColor(Color.BLACK)
            addView(it, LayoutParams(MATCH_PARENT, MATCH_PARENT))
        }
    }

    override fun dispatchApplyWindowInsets(insets: WindowInsets): WindowInsets {
        windowInsets = insets
        pages().forEach(::tellInsets)
        return insets
    }

    /** The keyboard is the window's; the bars are the browser's. */
    private fun tellInsets(page: WebView) {
        val window = windowInsets?.let { WindowInsetsCompat.toWindowInsetsCompat(it) } ?: return
        val none = Insets.NONE
        val told = WindowInsetsCompat.Builder()
            .setInsets(WindowInsetsCompat.Type.ime(), window.getInsets(WindowInsetsCompat.Type.ime()))
            .setInsets(WindowInsetsCompat.Type.statusBars(), none)
            .setInsets(WindowInsetsCompat.Type.navigationBars(), Insets.of(0, 0, 0, insets.bottom))
            .build()
        told.toWindowInsets()?.let(page::dispatchApplyWindowInsets)
    }

    private fun pages() = (0 until childCount).map(::getChildAt).filterIsInstance<PageWebView>()

    private fun pageParams() = LayoutParams(MATCH_PARENT, MATCH_PARENT).apply {
        setMargins(insets.left, insets.top, insets.right, 0)
    }
}
