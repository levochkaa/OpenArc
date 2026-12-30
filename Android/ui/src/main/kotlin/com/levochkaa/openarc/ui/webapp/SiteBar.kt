package com.levochkaa.openarc.ui.webapp

import android.annotation.SuppressLint
import android.content.Context
import android.text.TextUtils
import android.view.Gravity
import android.widget.FrameLayout
import androidx.core.graphics.Insets
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.blockTouches
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed

/**
 * Names the site at the top of an app's window while that shows another one, or a page that did not load, with the ways
 * out: back to the app, once more, or on in the browser.
 */
@SuppressLint("ViewConstructor")
internal class SiteBar(context: Context, onClose: () -> Unit, onReload: () -> Unit, onOpenInBrowser: () -> Unit) : FrameLayout(context) {
    private val close = context.symbolButton("xmark", 17f, context.getString(R.string.oa_close)) { onClose() }.apply { checkId = "webApp.close" }
    private val title = context.text(TextStyle.SUBHEADLINE).apply {
        isSingleLine = true
        ellipsize = TextUtils.TruncateAt.END
    }

    /** Its end is what tells whose site it is, so a long one loses its start. */
    private val host = context.text(TextStyle.FOOTNOTE) { it.secondaryLabel }.apply {
        isSingleLine = true
        ellipsize = TextUtils.TruncateAt.START
        textDirection = TEXT_DIRECTION_LTR
        checkId = "webApp.host"
    }
    private val words = context.column {
        addView(title, linear())
        addView(host, linear())
    }
    private val controls = context.row {
        addView(close, linear(WRAP))
        addView(words, linear(0, WRAP, 1f).apply { marginStart = dp(4) })
        val reload = context.symbolButton("arrow.clockwise", 17f, context.getString(R.string.oa_browser_developer_reload)) { onReload() }
        addView(reload.apply { checkId = "webApp.reload" }, linear(WRAP))
        val open = context.symbolButton("safari", 18f, context.getString(R.string.oa_browser_web_app_open_in_browser_action)) { onOpenInBrowser() }
        addView(open.apply { checkId = "webApp.openInBrowser" }, linear(WRAP))
    }

    init {
        blockTouches()
        themed { setBackgroundColor(it.background) }
        addView(controls, frame(height = dp(HEIGHT), gravity = Gravity.BOTTOM))
    }

    fun show(title: String, host: String, hasClose: Boolean) {
        this.title.text = title
        this.title.visibility = if (title.isEmpty()) GONE else VISIBLE
        this.host.text = host
        close.visibility = if (hasClose) VISIBLE else GONE
        words.setPaddingRelative(if (hasClose) 0 else dp(12), 0, 0, 0)
    }

    /** Fills the strip of the status bar too. */
    fun setEdges(bars: Insets) = setPadding(bars.left + dp(4), bars.top, bars.right + dp(4), 0)

    companion object {
        const val HEIGHT = 52
    }
}
