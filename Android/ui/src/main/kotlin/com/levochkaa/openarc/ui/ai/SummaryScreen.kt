package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.AbsoluteSizeSpan
import android.text.style.ForegroundColorSpan
import android.text.style.LineHeightSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.ai.AiException
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.AiPage
import com.levochkaa.openarc.data.ai.SummaryParagraph
import com.levochkaa.openarc.data.ai.summaryParagraphs
import com.levochkaa.openarc.ui.kit.alongRow
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.sp
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.tintOf
import java.net.URI
import java.net.URISyntaxException
import kotlin.coroutines.resume
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull

/** The selected page's summary over the page. It covers the window by itself, without a sheet. */
class SummaryScreen(private val context: Context, private val shell: Shell) {
    fun show() {
        val tab = shell.workspace.state.value.selectedTab ?: return
        context.activity.lifecycleScope.launch {
            // A page that cannot give its picture in time shrinks as a plain card.
            val picture = withTimeoutOrNull(300) {
                suspendCancellableCoroutine { next ->
                    shell.workspace.snapshot(tab.id, null, shell.pageFrame.width()) { if (next.isActive) next.resume(it) }
                }
            }
            SummaryView(context, shell, tab, picture).show()
        }
    }
}

@SuppressLint("ViewConstructor")
private class SummaryView(context: Context, private val shell: Shell, private val tab: Tab, picture: Bitmap?) :
    AnswerOverlay(context, context.getString(R.string.oa_summary)) {
    private val ai = shell.services.ai

    /** Flies between the page's place and [thumbnail], which shows the same picture and scrolls. */
    private val flight = PagePicture(getContext(), picture)
    private val thumbnail = PagePicture(getContext(), picture).apply { visibility = INVISIBLE }
    private val metadata = getContext().column()
    private val answer = getContext().text(TextStyle.BODY).apply {
        setTextIsSelectable(true)
        setLineSpacing(dp(1f), 1.08f)
    }
    private val progress = ProgressBar(getContext()).apply { indeterminateTintList = tintOf(0xCCFFFFFF.toInt()) }
    private val step = getContext().text(TextStyle.SUBHEADLINE).apply {
        font(TextStyle.SUBHEADLINE.size, 600)
        gravity = Gravity.CENTER
        minimumHeight = dp(48)
        padding(dp(18))
        background = rounded(ChatColors.BUBBLE, dp(24f))
        asButton()
    }
    private val report = getContext().reportButton().apply { isVisible = false }
    private val provider = getContext().text(TextStyle.FOOTNOTE) { it.secondaryLabel }
    private val settings = getContext().row {
        minimumHeight = dp(48)
        addView(getContext().symbol("gearshape", 14f) { it.secondaryLabel })
        addView(provider.alongRow(), linear(0, WRAP, 1f).apply { marginStart = dp(8) })
        background = pressable(ChatColors.LINE)
        asButton()
        setOnClickListener { chooseModel() }
    }
    private val announcer = Announcer(getContext())
    private val content = SummaryContent(getContext())
    private val scroll = ScrollView(getContext()).apply {
        isVerticalScrollBarEnabled = false
        isVerticalFadingEdgeEnabled = true
        setFadingEdgeLength(dp(14))
        addView(content, frame(height = WRAP))
    }
    private var work: Job? = null
    private var page: AiPage? = null

    override val appearing: List<View> get() = listOf(scroll)

    init {
        val host = host(tab.url)
        val title = tab.title.ifEmpty { host }
        metadata.addView(getContext().text(TextStyle.HEADLINE, title).apply {
            textAlignment = TEXT_ALIGNMENT_VIEW_START
            maxLines = 3
            ellipsize = TextUtils.TruncateAt.END
        })
        if (title != host) {
            metadata.addView(
                getContext().text(TextStyle.SUBHEADLINE, host) { it.secondaryLabel }.apply {
                    textAlignment = TEXT_ALIGNMENT_VIEW_START
                    isSingleLine = true
                    ellipsize = TextUtils.TruncateAt.MIDDLE
                },
                linear().apply { topMargin = dp(4) },
            )
        }
        for (child in listOf(thumbnail, metadata, progress, answer, step, report, settings)) content.addView(child)
        addView(announcer, frame(1, 1))
        addView(scroll)
        addView(heading)
        addView(closeButton)
        addView(flight, frame())
        flight.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        thumbnail.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        waiting()
        updateProvider()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        shell.workspace.engine.readableText(tab.pageId, PAGE_LIMIT) { text ->
            page = AiPage(tab.title, tab.url, text.orEmpty(), tab.isPrivate)
            summarize()
        }
    }

    // The summary

    private fun summarize() {
        val page = page ?: return
        if (isClosing) return
        work?.cancel()
        waiting()
        work = context.activity.lifecycleScope.launch {
            try {
                var last = ""
                ai.summaries.summarize(page).conflate().collect {
                    last = it
                    display(it)
                    delay(100)
                }
                announcer.say(summaryParagraphs(last).joinToString("\n") { it.text })
                val author = ai.summaries.answeredBy(page)
                report.isVisible = true
                report.setOnClickListener { ReportScreen.show(context, shell, last, author) }
            } catch (error: AiException) {
                explain(error.failure)
            }
        }
    }

    private fun waiting() {
        progress.isVisible = true
        step.isVisible = false
        report.isVisible = false
        answer.text = context.getString(R.string.oa_summarizing)
    }

    private fun display(text: String) {
        val summary = formatted(context, summaryParagraphs(text))
        if (summary.isEmpty()) return
        progress.isVisible = false
        answer.text = summary
    }

    private fun explain(failure: AiFailure) {
        val problem = AiProblem.of(context, failure, ai.summaries.provider(page ?: return).kind, ai, tab.isPrivate)
        progress.isVisible = false
        answer.text = problem.text
        announcer.say(problem.text)
        step.isVisible = problem.step != AiProblem.Step.NONE
        step.text = context.getString(
            when (problem.step) {
                AiProblem.Step.SIGN_IN -> R.string.oa_sign_in
                AiProblem.Step.SET_UP -> R.string.oa_choose_a_model
                else -> R.string.oa_retry
            },
        )
        step.setOnClickListener { if (problem.step == AiProblem.Step.RETRY) summarize() else chooseModel() }
    }

    private fun updateProvider() {
        val kind = ai.summaries.provider(AiPage("", "", "", tab.isPrivate)).kind
        provider.text = context.getString(R.string.oa_page_summaries).let { "${kind.title} · $it" }
    }

    private fun chooseModel() {
        work?.cancel()
        // OpenAI's page takes the summary's place, and the summary comes back after it.
        val screen = AiProvidersScreen(context.activity, shell, onSummaryReady = { shell.show(ShellScreen.Summary) })
        Sheet.show(context.activity, screen) {
            updateProvider()
            summarize()
        }
    }

    override fun onClosing() {
        work?.cancel()
        if (isForPage) return
        flight.rect.set(slot())
        flight.radius = dp(20f)
        from.set(flight.rect)
        flight.isVisible = true
        thumbnail.visibility = INVISIBLE
    }

    // The picture

    private val from = RectF()

    private fun slot(): RectF {
        val at = IntArray(2)
        val here = IntArray(2)
        thumbnail.getLocationInWindow(at)
        getLocationInWindow(here)
        val x = (at[0] - here[0]).toFloat()
        val y = (at[1] - here[1]).toFloat()
        return RectF(x, y, x + thumbnail.width, y + thumbnail.height)
    }

    override fun moveIn(share: Float) = flight.place(RectF(shell.pageFrame), slot(), share, dp(20f) * share)

    override fun moveOut(share: Float) = flight.place(from, RectF(shell.pageFrame), share, dp(20f) * (1 - share))

    override fun onOpened() {
        flight.isVisible = false
        thumbnail.visibility = VISIBLE
    }

    // Layout

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        super.onMeasure(widthSpec, heightSpec)
        val room = edges.columnEnd(width) - edges.bars.left
        heading.measure(exactly(room), exactly(dp(48)))
        closeButton.measure(exactly(dp(if (isLow) 48 else 112)), exactly(dp(48)))
        scroll.measure(exactly(room), exactly(height - edges.bars.top - dp(48) - edges.bars.bottom - if (isLow) 0 else dp(4 + 48 + 8)))
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        val x = edges.bars.left
        val headingTop = edges.bars.top
        heading.layout(x, headingTop, x + heading.measuredWidth, headingTop + heading.measuredHeight)
        val scrollTop = headingTop + heading.measuredHeight
        scroll.layout(x, scrollTop, x + scroll.measuredWidth, scrollTop + scroll.measuredHeight)
        val end = if (layoutDirection == LAYOUT_DIRECTION_RTL) dp(12) else scroll.measuredWidth - closeButton.measuredWidth - dp(12)
        val buttonLeft = x + if (isLow) end else (scroll.measuredWidth - closeButton.measuredWidth) / 2
        val buttonTop = if (isLow) headingTop else height - edges.bars.bottom - dp(4) - closeButton.measuredHeight
        closeButton.layout(buttonLeft, buttonTop, buttonLeft + closeButton.measuredWidth, buttonTop + closeButton.measuredHeight)
    }

    /** A phone on its side: the button goes up beside the title and the picture shrinks, so the text has room. */
    private val isLow get() = measuredHeight < dp(480)

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(max(0, size), MeasureSpec.EXACTLY)

    /** The picture beside the title, the text under them and the provider at the end; 640 dp wide at most. */
    private inner class SummaryContent(context: Context) : FrameLayout(context) {
        override fun onMeasure(widthSpec: Int, heightSpec: Int) = setMeasuredDimension(
            MeasureSpec.getSize(widthSpec), arrange(MeasureSpec.getSize(widthSpec), isLayout = false),
        )

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            arrange(right - left, isLayout = true)
        }

        private fun arrange(total: Int, isLayout: Boolean): Int {
            val width = min(dp(640), max(1, total - dp(40)))
            val start = (total - width) / 2
            fun put(view: View, x: Int, y: Int, wide: Int, high: Int = 0): Int {
                val height = if (high > 0) exactly(high) else MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
                if (!isLayout) view.measure(exactly(wide), height)
                if (isLayout) {
                    val left = if (layoutDirection == LAYOUT_DIRECTION_RTL) total - start - x - wide else start + x
                    view.layout(left, y, left + wide, y + view.measuredHeight)
                }
                return view.measuredHeight
            }
            val side = min((width * 0.29f).toInt(), dp(if (isLow) 72 else 146))
            val labels = width - side - dp(16)
            if (!isLayout) metadata.measure(exactly(labels), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
            val card = side * 5 / 4
            val high = max(metadata.measuredHeight, card)
            put(thumbnail, 0, dp(8), side, card)
            put(metadata, side + dp(16), dp(8) + (high - metadata.measuredHeight) / 2, labels)
            var y = high + dp(32)
            val lead = if (progress.isVisible) dp(30) else 0
            if (progress.isVisible) put(progress, 0, y + dp(1), dp(20), dp(20))
            y += put(answer, lead, y, width - lead) + dp(14)
            if (step.isVisible) y += put(step, 0, y, min(width, dp(220))) + dp(6)
            // The glyph lines up with the text, its target hangs over.
            if (report.isVisible) y += put(report, -dp(14), y - dp(8), dp(48), dp(48)) - dp(8)
            y += put(settings, 0, y, width)
            return y + dp(12)
        }
    }

    private companion object {
        /** No provider reads more. */
        const val PAGE_LIMIT = 32000

        fun host(url: String): String = try {
            URI(url).host.orEmpty().removePrefix("www.")
        } catch (_: URISyntaxException) {
            ""
        }

        fun formatted(context: Context, paragraphs: List<SummaryParagraph>): CharSequence {
            val text = SpannableStringBuilder()
            for (paragraph in paragraphs) {
                if (text.isNotEmpty()) text.append("\n")
                val start = text.length
                text.append(paragraph.text)
                fun set(span: Any) = text.setSpan(span, start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                val isStrong = paragraph.kind != SummaryParagraph.Kind.BODY
                set(ForegroundColorSpan(if (isStrong) ChatColors.STRONG else ChatColors.TEXT))
                when (paragraph.kind) {
                    SummaryParagraph.Kind.LEAD -> set(AbsoluteSizeSpan(context.sp(TextStyle.TITLE3.size).toInt()))
                    SummaryParagraph.Kind.HEADING -> set(StyleSpan(Typeface.BOLD))
                    SummaryParagraph.Kind.BODY -> {}
                }
                if (start > 0) {
                    val room = context.dp(if (paragraph.kind == SummaryParagraph.Kind.HEADING) 18 else 3)
                    set(SpaceBefore(start, room))
                }
            }
            return text
        }
    }
}

/** Room above a paragraph's first line. */
private class SpaceBefore(private val paragraph: Int, private val room: Int) : LineHeightSpan {
    override fun chooseHeight(
        text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, metrics: Paint.FontMetricsInt,
    ) {
        if (start != paragraph) return
        metrics.ascent -= room
        metrics.top -= room
    }
}

/** The page's picture in [rect] with round corners, filled from its top. */
private class PagePicture(context: Context, private val picture: Bitmap?) : View(context) {
    val rect = RectF()
    var radius = context.dp(20f)
    private val clip = Path()
    private val matrix = Matrix()
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)

    fun place(from: RectF, to: RectF, share: Float, radius: Float) {
        rect.set(
            lerp(from.left, to.left, share), lerp(from.top, to.top, share),
            lerp(from.right, to.right, share), lerp(from.bottom, to.bottom, share),
        )
        this.radius = radius
        invalidate()
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) = rect.set(0f, 0f, width.toFloat(), height.toFloat())

    override fun onDraw(canvas: Canvas) {
        clip.rewind()
        clip.addRoundRect(rect, radius, radius, Path.Direction.CW)
        canvas.save()
        canvas.clipPath(clip)
        canvas.drawColor(0xFF2C2C2E.toInt())
        if (picture != null) {
            val scale = max(rect.width() / picture.width, rect.height() / picture.height)
            matrix.setScale(scale, scale)
            matrix.postTranslate(rect.centerX() - picture.width * scale / 2, rect.top)
            canvas.drawBitmap(picture, matrix, paint)
        }
        canvas.restore()
    }
}
