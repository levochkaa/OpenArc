package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.TextView
import androidx.core.view.isVisible
import androidx.core.widget.doAfterTextChanged
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.ui.kit.blockTouches
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.refreshTheme
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.showKeyboard
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Find on Page, in the bar's place and above the keyboard. Its bottom edge is the window's, or the keyboard's: it keeps
 * its controls over the system's bar by itself.
 */
@SuppressLint("ViewConstructor")
class FindBar(context: Context, private val shell: Shell) : FrameLayout(context) {
    var onClosed: (() -> Unit)? = null

    private val engine = shell.workspace.engine
    private var tab: Tab? = null
    private var watch: Job? = null
    private var total = 0

    /** The bar's colors go with the page under it, not with the system's theme. */
    private var palette = Palette.of(context)

    private val glass = GlassView(context).apply {
        backdrop = context.window.content
        themed { style = if (palette.isDark) GlassStyle.barDark else GlassStyle.barLight }
    }
    private val field = object : EditText(context) {
        override fun onKeyDown(code: Int, event: KeyEvent): Boolean {
            if (code == KeyEvent.KEYCODE_ENTER) {
                next(isForward = !event.isShiftPressed)
                return true
            }
            return super.onKeyDown(code, event)
        }
    }.apply {
        background = null
        setPadding(0, 0, 0, 0)
        themed { hint = context.getString(R.string.oa_find_on_page) }
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        isSingleLine = true
        ellipsize = TextUtils.TruncateAt.END
        imeOptions = EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        themed {
            font(17f)
            setTextColor(palette.label)
            setHintTextColor(palette.secondaryLabel)
        }
        doAfterTextChanged { find() }
        setOnEditorActionListener { _, _, _ ->
            next(isForward = true)
            true
        }
    }
    private val count = TextView(context).apply {
        maxLines = 1
        accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
        themed {
            font(14f)
            setTextColor(palette.secondaryLabel)
        }
    }
    private val previous = button("chevron.up", R.string.oa_browser_find_bar_previous_match) { next(isForward = false) }
    private val following = button("chevron.down", R.string.oa_browser_find_bar_next_match) { next(isForward = true) }
    private val content = context.row {
        setPaddingRelative(dp(12), 0, dp(6), 0)
        addView(
            context.row {
                themed { background = rounded(palette.tertiaryFill, dp(21f)) }
                setPaddingRelative(dp(12), 0, dp(14), 0)
                addView(context.symbol("magnifyingglass", 17f) { palette.secondaryLabel }, linear(dp(22), dp(22)))
                addView(field, linear(0, MATCH, 1f).apply { marginStart = dp(6) })
                addView(count, linear(WRAP).apply { marginStart = dp(8) })
            },
            linear(0, dp(42), 1f),
        )
        addView(previous, linear(dp(44), dp(48)).apply { marginStart = dp(4) })
        addView(following, linear(dp(44), dp(48)))
        addView(button("xmark", R.string.oa_browser_find_bar_close) { close() }, linear(dp(44), dp(48)))
    }

    init {
        addView(glass, frame())
        addView(content, frame(height = dp(HEIGHT), gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL))
        blockTouches()
        isVisible = false
        showCount(0, 0)
        context.window.onEdges(this) { requestLayout() }
    }

    private fun button(symbol: String, label: Int, onClick: (View) -> Unit) =
        context.symbolButton(symbol, 18f, context.getString(label), color = { palette.label }, onClick = onClick).apply {
            minimumWidth = dp(44)
            themed { contentDescription = context.getString(label) }
        }

    /** Closes again at once on a page that is still loading or did not load. */
    fun open(isDark: Boolean) {
        val tab = shell.workspace.state.value.selectedTab
        if (tab == null || !PageCommands.of(context, shell).canFind) {
            onClosed?.invoke()
            return
        }
        this.tab = tab
        palette = Palette.of(isDark)
        refreshTheme()
        isVisible = true
        // A private tab's text stays with it and is not offered elsewhere.
        field.setText(if (tab.isPrivate) "" else lastText)
        field.showKeyboard()
        field.selectAll()
        watch?.cancel()
        watch = context.activity.lifecycleScope.launch {
            val url = tab.url.substringBefore('#')
            shell.workspace.state.first { state ->
                state.selectedTab?.let { it.id != tab.id || it.page.isLoading || it.url.substringBefore('#') != url } != false
            }
            watch = null
            close()
        }
    }

    fun close() {
        if (tab == null) return
        tab = null
        watch?.cancel()
        watch = null
        engine.stopFinding()
        if (field.isFocused) context.window.hideKeyboard()
        isVisible = false
        onClosed?.invoke()
    }

    private fun find() {
        val tab = tab ?: return
        val text = field.text.toString()
        if (!tab.isPrivate) lastText = text
        if (text.isEmpty()) {
            engine.stopFinding()
            return showCount(0, 0)
        }
        engine.find(tab.pageId, text) { current, total, isFinal ->
            // A long page counts on for a while: nothing found means nothing until it ends.
            if (this.tab === tab && field.text.toString() == text && (isFinal || total > 0)) showCount(current, total)
        }
    }

    private fun next(isForward: Boolean) {
        if (total > 0) engine.findNext(isForward)
    }

    private fun showCount(current: Int, total: Int) {
        this.total = total
        count.isVisible = field.length() > 0
        count.text = if (total == 0) context.getString(R.string.oa_browser_find_bar_not_found)
        else context.getString(R.string.oa_arg_of_arg, current.toString(), total.toString())
        for (button in listOf(previous, following)) {
            button.isEnabled = total > 0
            button.alpha = if (total > 0) 1f else 0.35f
        }
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val edges = context.window.edges
        val room = if (edges.keyboard > 0) 0 else edges.bars.bottom
        val spare = width - edges.columnEnd(width)
        val sides = max(edges.bars.left, edges.bars.right)
        (content.layoutParams as LayoutParams).run {
            this.width = min(if (edges.spine == null) width - sides * 2 else width - spare, dp(MAX_WIDTH))
            rightMargin = if (edges.spine == null) 0 else spare / 2
        }
        super.onMeasure(widthSpec, MeasureSpec.makeMeasureSpec(dp(HEIGHT) + room, MeasureSpec.EXACTLY))
    }

    private companion object {
        const val HEIGHT = 60
        const val MAX_WIDTH = 640

        /** The text of the last search, for the next page. */
        var lastText = ""
    }
}
