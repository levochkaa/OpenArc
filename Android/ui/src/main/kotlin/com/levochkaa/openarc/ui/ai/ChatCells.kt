package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.TextPaint
import android.text.method.LinkMovementMethod
import android.text.style.BackgroundColorSpan
import android.text.style.ClickableSpan
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TableLayout
import android.widget.TableRow
import android.widget.TextView
import androidx.core.view.isVisible
import com.levochkaa.openarc.data.ai.ChatRun
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.sp
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.tintOf
import kotlin.math.PI
import kotlin.math.max
import kotlin.math.sin

/** The transcript's colors; a chat is always dark. */
internal object ChatColors {
    const val TEXT = 0xCCFFFFFF.toInt()
    const val STRONG = Color.WHITE
    const val MUTED = 0xB3FFFFFF.toInt()
    const val LINE = 0x26FFFFFF
    const val SURFACE = 0x80121214.toInt()
    const val BUBBLE = 0x24FFFFFF
    const val LINK = 0xFF9FD5FF.toInt()
}

internal fun interface LinkHandler {
    fun open(url: String)
}

/** What was asked, in a bubble at the trailing edge. */
internal class QuestionCell(context: Context) : FrameLayout(context) {
    private val label = context.text(TextStyle.BODY) { ChatColors.STRONG }.apply {
        padding(dp(16), dp(10))
        background = rounded(ChatColors.BUBBLE, dp(22f))
        setTextIsSelectable(true)
    }

    init {
        addView(label, frame(WRAP, WRAP, Gravity.END))
    }

    fun bind(row: ChatRow.Question, isFirst: Boolean) {
        setPadding(0, if (isFirst) 0 else dp(24), 0, 0)
        label.text = row.text
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        label.maxWidth = (MeasureSpec.getSize(widthSpec) * 0.82f).toInt()
        super.onMeasure(widthSpec, heightSpec)
    }
}

/** A block of an answer in its lists and quotes. */
internal abstract class BlockCell(context: Context) : FrameLayout(context) {
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ChatColors.LINE }
    private val markerPaint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { color = ChatColors.TEXT }
    private var place = Place()

    protected open val firstBaseline: Int get() = dp(17)

    init {
        setWillNotDraw(false)
    }

    protected fun setPlace(place: Place) {
        this.place = place
        layoutDirection = if (place.isRtl) LAYOUT_DIRECTION_RTL else LAYOUT_DIRECTION_LTR
        val top = when (place.gap) {
            Place.Gap.ANSWER -> 22
            Place.Gap.BLOCK -> 14
            Place.Gap.HEADING -> 19
            Place.Gap.ITEM -> 6
            Place.Gap.NONE -> 7
        }
        setPaddingRelative(place.levels.sumOf(::inset), dp(top), 0, 0)
        invalidate()
    }

    private fun inset(level: Place.Level) = if (level == Place.Level.QUOTE) dp(17) else dp(24)

    override fun onDraw(canvas: Canvas) {
        var x = 0
        var item = 0
        val innermost = place.levels.lastIndexOf(Place.Level.QUOTE)
        for ((index, level) in place.levels.withIndex()) {
            if (level == Place.Level.QUOTE) {
                // The bar runs on through the room above the quote's next rows.
                val top = if (place.gap == Place.Gap.ANSWER || (place.opensQuote && index == innermost)) paddingTop else 0
                val left = if (isRtl) width - x - dp(3) else x
                canvas.drawRect(left.toFloat(), top.toFloat(), left + dp(3f), height.toFloat(), line)
            }
            x += inset(level)
            if (level == Place.Level.LIST) item = x
        }
        // The canvas knows no direction: a number's dot goes after it by hand.
        val marker = place.marker?.let { if (isRtl && it.endsWith('.')) "." + it.dropLast(1) else it } ?: return
        markerPaint.textSize = context.sp(TextStyle.BODY.size)
        val start = item - dp(7) - markerPaint.measureText(marker)
        canvas.drawText(marker, if (isRtl) width - item + dp(7f) else max(0f, start), paddingTop + firstBaseline.toFloat(), markerPaint)
    }
}

@SuppressLint("ViewConstructor")
internal class TextCell(context: Context, private val links: LinkHandler) : BlockCell(context) {
    private val label = TextView(context).apply {
        setTextIsSelectable(true)
        movementMethod = LinkMovementMethod.getInstance()
        setLinkTextColor(ChatColors.LINK)
        highlightColor = 0x4D9FD5FF
        includeFontPadding = false
    }

    override val firstBaseline: Int get() = label.baseline

    init {
        addView(label, frame(height = WRAP))
    }

    fun bind(row: ChatRow.Text) {
        setPlace(row.place)
        val (style, color) = when (row.style) {
            ChatRow.Text.Style.LEAD -> TextStyle.TITLE3 to ChatColors.STRONG
            ChatRow.Text.Style.BODY -> TextStyle.BODY to ChatColors.TEXT
            ChatRow.Text.Style.HEADING -> TextStyle.HEADLINE to ChatColors.STRONG
            ChatRow.Text.Style.LARGE_HEADING -> TextStyle.TITLE3 to ChatColors.STRONG
        }
        label.font(style.size, if (row.style == ChatRow.Text.Style.LEAD) 400 else style.weight)
        label.setLineSpacing(0f, 1.15f)
        label.setTextColor(color)
        label.textDirection = if (row.place.isRtl) TEXT_DIRECTION_RTL else TEXT_DIRECTION_LTR
        label.text = styled(row.runs, links)
        val isHeading = row.style == ChatRow.Text.Style.HEADING || row.style == ChatRow.Text.Style.LARGE_HEADING
        androidx.core.view.ViewCompat.setAccessibilityHeading(label, isHeading)
    }
}

internal fun styled(runs: List<ChatRun>, links: LinkHandler): CharSequence {
    val text = SpannableStringBuilder()
    for (run in runs) {
        val start = text.length
        text.append(run.text)
        fun set(span: Any) = text.setSpan(span, start, text.length, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
        if (run.isBold) {
            set(StyleSpan(Typeface.BOLD))
            set(ForegroundColorSpan(ChatColors.STRONG))
        }
        if (run.isItalic) set(StyleSpan(Typeface.ITALIC))
        if (run.isStruck) set(StrikethroughSpan())
        if (run.isCode) {
            set(TypefaceSpan("monospace"))
            set(RelativeSizeSpan(0.89f))
            set(BackgroundColorSpan(ChatColors.SURFACE))
        }
        run.link?.let { url ->
            set(object : ClickableSpan() {
                override fun onClick(widget: View) = links.open(url)
            })
        }
    }
    return text
}

/** Copies on a tap and shows a check mark for 1.4 s. */
internal class CopyButton(context: Context) : FrameLayout(context) {
    private val icon = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER
        imageTintList = tintOf(ChatColors.MUTED)
    }
    private val reset = Runnable { show("doc.on.doc") }
    var text: () -> String = { "" }

    init {
        addView(icon, frame())
        minimumWidth = dp(48)
        minimumHeight = dp(48)
        contentDescription = context.getString(R.string.oa_browser_menu_copy)
        show("doc.on.doc")
        asButton()
        setOnClickListener {
            copy(context, text())
            show("checkmark")
            removeCallbacks(reset)
            postDelayed(reset, 1400)
        }
        PressFeedback(this, 0.88f)
    }

    private fun show(symbol: String) = icon.setImageDrawable(Symbols.drawable(context, symbol, 16f, SymbolWeight.MEDIUM))
}

internal fun copy(context: Context, text: String) {
    context.getSystemService(android.content.ClipboardManager::class.java)
        .setPrimaryClip(android.content.ClipData.newPlainText("OpenArc", text))
}

internal fun Context.smallButton(title: CharSequence, onClick: () -> Unit) = text(TextStyle.FOOTNOTE, title) { ChatColors.MUTED }.apply {
    gravity = Gravity.CENTER
    minimumWidth = dp(48)
    minimumHeight = dp(48)
    padding(dp(12))
    asButton()
    background = pressable(ChatColors.LINE, rounded(Color.WHITE, dp(20f)))
    setOnClickListener { onClick() }
}

@SuppressLint("ViewConstructor")
internal class CodeCell(context: Context, private val links: LinkHandler) : BlockCell(context) {
    private val language = context.text(TextStyle.FOOTNOTE) { ChatColors.MUTED }.apply { font(TextStyle.FOOTNOTE.size, 600) }
    private val toggle = context.smallButton("") {
        isPreview = !isPreview
        show()
    }
    private val copy = CopyButton(context)
    private val code = TextView(context).apply {
        setTextColor(ChatColors.TEXT)
        setTextIsSelectable(true)
        typeface = Typeface.MONOSPACE
        padding(dp(14), dp(12))
        textDirection = TEXT_DIRECTION_LTR
    }
    private val scroll = HorizontalScrollView(context).apply {
        isHorizontalScrollBarEnabled = false
        layoutDirection = LAYOUT_DIRECTION_LTR
        addView(code, frame(WRAP, WRAP))
    }
    private val preview = FrameLayout(context).apply { setBackgroundColor(Color.WHITE) }
    private var row: ChatRow.Code? = null
    private var isPreview = false

    init {
        addView(
            context.column {
                roundCorners(dp(16f))
                setBackgroundColor(ChatColors.SURFACE)
                addView(
                    context.row {
                        setPaddingRelative(dp(14), 0, 0, 0)
                        addView(language, linear(0, WRAP, 1f))
                        addView(toggle, linear(WRAP, WRAP))
                        addView(copy, linear(dp(48), dp(48)))
                    },
                )
                addView(View(context).apply { setBackgroundColor(ChatColors.LINE) }, linear(height = max(1, dp(0.5f).toInt())))
                addView(scroll, linear())
                addView(preview, linear())
            },
            frame(height = WRAP),
        )
    }

    fun bind(row: ChatRow.Code) {
        setPlace(row.place)
        val before = this.row
        this.row = row
        val asksForPreview = row.language == "html-preview"
        language.text = if (asksForPreview) "HTML" else row.language.ifEmpty { context.getString(R.string.oa_code) }
        code.font(TextStyle.BODY.size * 0.8f)
        code.typeface = Typeface.MONOSPACE
        code.setLineSpacing(0f, 1.25f)
        if (before?.text != row.text) code.text = row.text
        copy.text = { row.text }
        val canPreview = row.isComplete && (asksForPreview || row.language == "html")
        if (before?.text != row.text || before.isComplete != row.isComplete) {
            preview.removeAllViews()
            val drawn = if (canPreview) HtmlPreview.view(context, row.text, links) else null
            if (drawn != null) preview.addView(drawn, frame(height = WRAP))
            isPreview = drawn != null && asksForPreview
        }
        show()
    }

    private fun show() {
        toggle.isVisible = preview.childCount > 0
        toggle.text = context.getString(if (isPreview) R.string.oa_code else R.string.oa_preview)
        preview.isVisible = isPreview
        scroll.isVisible = !isPreview
    }
}

@SuppressLint("ViewConstructor")
internal class TableCell(context: Context, private val links: LinkHandler) : BlockCell(context) {
    private val table = TableLayout(context).apply { isStretchAllColumns = true }
    private var shown = emptyList<List<List<ChatRun>>>()

    init {
        addView(
            HorizontalScrollView(context).apply {
                isFillViewport = true
                isHorizontalScrollBarEnabled = false
                addView(table, frame(height = WRAP))
            },
            frame(height = WRAP),
        )
    }

    /** Only cells that changed are set: a table grows by a word at a time. */
    fun bind(row: ChatRow.Table) {
        setPlace(row.place)
        val rows = listOf(row.block.header) + row.block.rows
        if (rows.first().size != shown.firstOrNull()?.size) {
            table.removeAllViews()
            shown = emptyList()
        }
        while (table.childCount > rows.size) table.removeViewAt(table.childCount - 1)
        rows.forEachIndexed { index, cells ->
            val line = table.getChildAt(index) as? TableRow ?: tableRow(cells.size, isHeader = index == 0).also(table::addView)
            cells.forEachIndexed { column, runs ->
                if (shown.getOrNull(index)?.getOrNull(column) != runs) (line.getChildAt(column) as TextView).text = styled(runs, links)
            }
        }
        shown = rows
    }

    private fun tableRow(columns: Int, isHeader: Boolean) = TableRow(context).apply {
        background = BottomLine(context)
        repeat(columns) { column ->
            addView(
                TextView(context).apply {
                    font(16f, if (isHeader) 600 else 400)
                    setTextColor(if (isHeader) ChatColors.STRONG else ChatColors.TEXT)
                    setLinkTextColor(ChatColors.LINK)
                    movementMethod = LinkMovementMethod.getInstance()
                    maxWidth = dp(240)
                    setPaddingRelative(if (column == 0) 0 else dp(12), dp(10), dp(12), dp(10))
                },
                TableRow.LayoutParams(WRAP, WRAP),
            )
        }
    }
}

private class BottomLine(context: Context) : android.graphics.drawable.ColorDrawable(Color.TRANSPARENT) {
    private val height = max(1f, context.dp(0.5f))
    private val paint = Paint().apply { color = ChatColors.LINE }

    override fun draw(canvas: Canvas) {
        canvas.drawRect(bounds.left.toFloat(), bounds.bottom - height, bounds.right.toFloat(), bounds.bottom.toFloat(), paint)
    }
}

internal class RuleCell(context: Context) : BlockCell(context) {
    init {
        addView(View(context).apply { setBackgroundColor(ChatColors.LINE) }, frame(height = max(1, dp(0.5f).toInt())).apply {
            topMargin = dp(8)
            bottomMargin = dp(8)
        })
    }

    fun bind(row: ChatRow.Rule) = setPlace(row.place)
}

/** A dot that breathes until the first words come. */
internal class WaitingCell(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ChatColors.TEXT }

    init {
        contentDescription = context.getString(R.string.oa_browser_max_preview_loading)
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) = setMeasuredDimension(MeasureSpec.getSize(widthSpec), dp(22 + 24))

    override fun onDraw(canvas: Canvas) {
        val time = android.os.SystemClock.uptimeMillis() % 1700 / 1700f
        val share = if (Motion.isOn) ((sin(time * 2 * PI) + 1) / 2).toFloat() else 0f
        paint.alpha = ((1 - 0.65f * share) * 0xCC).toInt()
        val radius = dp(6f) * (1 - 0.34f * share)
        canvas.drawCircle(if (isRtl) width - dp(6f) else dp(6f), dp(22f) + dp(12f), radius, paint)
        if (Motion.isOn) postInvalidateOnAnimation()
    }
}

/** Why the answer ended early, with the step that helps. */
internal class NoteCell(context: Context) : LinearLayout(context) {
    private val label = context.text(TextStyle.SUBHEADLINE) { ChatColors.MUTED }
    private val button = context.text(TextStyle.SUBHEADLINE) { ChatColors.STRONG }.apply {
        font(TextStyle.SUBHEADLINE.size, 600)
        gravity = Gravity.CENTER
        minimumHeight = dp(40)
        padding(dp(16), dp(8))
        background = rounded(ChatColors.BUBBLE, dp(20f))
        asButton()
        PressFeedback(this, 0.96f)
    }

    init {
        orientation = VERTICAL
        setPadding(0, dp(12), 0, 0)
        addView(label, linear())
        addView(button, linear(WRAP, WRAP).apply { topMargin = dp(10) })
    }

    fun bind(text: CharSequence, step: CharSequence?, onStep: () -> Unit) {
        label.text = text
        button.isVisible = step != null
        button.text = step
        button.setOnClickListener { onStep() }
    }
}

internal class ActionsCell(context: Context) : LinearLayout(context) {
    private val copy = CopyButton(context)
    private val report = context.reportButton()
    private val retry = context.row {
        minimumHeight = dp(48)
        padding(dp(12))
        addView(ImageView(context).apply {
            setImageDrawable(Symbols.drawable(context, "arrow.clockwise", 16f, SymbolWeight.MEDIUM))
            imageTintList = tintOf(ChatColors.MUTED)
        })
        addView(context.text(TextStyle.FOOTNOTE, context.getString(R.string.oa_retry)) { ChatColors.MUTED }, linear(WRAP, WRAP).apply { marginStart = dp(6) })
        contentDescription = context.getString(R.string.oa_retry)
        asButton()
        PressFeedback(this, 0.92f)
    }

    init {
        orientation = HORIZONTAL
        // The glyphs line up with the text, their targets hang over.
        setPaddingRelative(0, dp(2), 0, 0)
        addView(copy, linear(dp(48), dp(48)).apply { marginStart = -dp(14) })
        addView(report, linear(dp(48), dp(48)))
        addView(retry, linear(WRAP, WRAP))
        clipToPadding = false
        clipChildren = false
    }

    fun bind(row: ChatRow.Actions, onReport: () -> Unit, onRetry: () -> Unit) {
        copy.isVisible = row.answer.isNotEmpty()
        copy.text = { row.answer }
        report.isVisible = copy.isVisible
        report.setOnClickListener { onReport() }
        retry.isVisible = row.isLast
        (retry.layoutParams as LayoutParams).marginStart = if (copy.isVisible) 0 else -dp(12)
        retry.setOnClickListener { onRetry() }
    }
}
