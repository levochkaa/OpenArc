package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.data.downloads.DownloadService
import com.levochkaa.openarc.data.updates.UpdateInstall
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.Symbols
import kotlin.math.min

private fun violet(top: Int, bottom: Int, radius: Float) =
    GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, intArrayOf(top, bottom)).apply { cornerRadius = radius }

/** The violet tiles glow in their own color. */
private fun View.glow(size: Float) {
    elevation = dp(size)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        outlineAmbientShadowColor = 0xFF3C46FF.toInt()
        outlineSpotShadowColor = 0xFF3C46FF.toInt()
    }
}

/** A short message in a blue tile above the bar. It pops in, stays a little under three seconds and drops into the bar. */
@SuppressLint("ViewConstructor")
internal class ToastView(
    context: Context,
    text: String,
    symbol: String?,
    private val action: ToastAction?,
    /** Milliseconds it stays for. */
    stay: Int = if (action == null) 2800 else 4500,
) : LinearLayout(context) {
    private val share = SpringValue(0f) {
        alpha = it.coerceIn(0f, 1f)
        scaleX = lerp(0.6f, 1f, it)
        scaleY = scaleX
        place(dp(18f) * (1 - it))
    }
    private var drop = 0f

    /** How far below its new place it still is. */
    private val way = SpringValue(0f) { place(drop) }
    private var isHiding = false

    /** The button was pressed, or the time for that is over. */
    private var isOver = false
    private val leave = Runnable { hide() }

    init {
        gravity = Gravity.CENTER_VERTICAL
        checkId = "browser.toast"
        minimumHeight = dp(49)
        background = violet(0xFF4A54FF.toInt(), 0xFF2E34CD.toInt(), dp(14f))
        glow(10f)
        padding(dp(15), dp(6))
        symbol?.let { addView(context.symbol(it, 16f, SymbolWeight.SEMIBOLD) { Color.WHITE }, linear(WRAP).apply { marginEnd = dp(8) }) }
        addView(TextView(context).apply {
            this.text = text
            themed { font(17f, 500) }
            setTextColor(Color.WHITE)
            gravity = if (action == null) Gravity.CENTER else Gravity.START
            maxLines = if (action == null) 3 else 6
            ellipsize = TextUtils.TruncateAt.END
        }, linear(WRAP, WRAP, 1f))
        action?.let {
            addView(TextView(context).apply {
                this.text = it.title
                themed { font(17f, 700) }
                setTextColor(Color.WHITE)
                gravity = Gravity.CENTER
                minHeight = dp(48)
                padding(dp(12))
                asButton()
                checkId = "browser.toast.action"
                setOnClickListener { _ ->
                    if (isOver) return@setOnClickListener
                    isOver = true
                    hide()
                    it.run()
                }
            }, linear(WRAP).apply { marginEnd = -dp(12) })
        }
        accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
        // A person who needs longer to read or to reach a button sets how much in the system's settings.
        val content = AccessibilityManager.FLAG_CONTENT_TEXT or if (action == null) 0 else AccessibilityManager.FLAG_CONTENT_CONTROLS
        val asked = context.getSystemService(AccessibilityManager::class.java).getRecommendedTimeoutMillis(stay, content)
        share.snapTo(0f)
        post {
            share.animateTo(1f, Spring(0.3f, 0.25f), threshold = 0.002f)
            postDelayed(leave, asked.toLong())
        }
    }

    private fun place(drop: Float) {
        this.drop = drop
        translationY = drop + way.value
    }

    /** Glides up when something rises under it: the keyboard, or a panel out of the bar. It never comes down again. */
    fun rise(bottom: Int) {
        val params = layoutParams as? ViewGroup.MarginLayoutParams ?: return
        val step = bottom - params.bottomMargin
        if (step <= 0 || isHiding) return
        params.bottomMargin = bottom
        layoutParams = params
        way.snapTo(way.value + step)
        way.animateTo(0f, Spring(0.3f), threshold = 0.5f)
    }

    private fun end() {
        if (isOver) return
        isOver = true
        action?.onLeave?.invoke()
    }

    /** The window goes with the toast in it. */
    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        end()
    }

    fun hide() {
        if (isHiding) return
        isHiding = true
        end()
        removeCallbacks(leave)
        share.stop()
        val from = alpha
        animate(0.12f, Curves.easeIn, onEnd = { (parent as? ViewGroup)?.removeView(this) }) {
            alpha = from * (1 - it)
            scaleX = 1 - 0.1f * it
            scaleY = scaleX
            place(dp(16f) * it)
        }
    }
}

/** One row per download this window started and one for the app's update, the newest on top, above the bar until closed. */
@SuppressLint("ViewConstructor")
internal class DownloadToasts(context: Context, private val open: (Download) -> Unit, private val close: (Download) -> Unit) :
    FrameLayout(context) {
    private class Row(val view: View, val mark: ImageView, val title: TextView, val subtitle: TextView, val cross: View)

    private val rows = mutableListOf<Row>()
    private val pill = context.column { background = violet(0xFF5B63FF.toInt(), 0xFF3B38D6.toInt(), dp(16f)) }
    private var shown = emptyList<Download>()

    val count: Int get() = shown.size

    /** Only the page has toasts: over the other surfaces they fade out and take no touches. */
    var isAway = false
        set(value) {
            if (field == value) return
            field = value
            importantForAccessibility = if (value) IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS else IMPORTANT_FOR_ACCESSIBILITY_AUTO
            val from = alpha
            val target = if (value) 0f else 1f
            animate(if (value) 0.1f else 0.2f) { if (isAway == value) alpha = lerp(from, target, it) }
        }

    init {
        pill.roundCorners(dp(16f))
        pill.glow(8f)
        addView(pill, frame(height = WRAP))
        clipToPadding = false
        visibility = GONE
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean = !isAway && super.dispatchTouchEvent(event)

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = min(context.window.edges.columnEnd(MeasureSpec.getSize(widthSpec)) - dp(40), dp(362))
        super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightSpec)
    }

    fun show(downloads: List<Download>) {
        if (downloads == shown) return
        shown = downloads
        while (rows.size > downloads.size) pill.removeView(rows.removeAt(rows.lastIndex).view)
        while (rows.size < downloads.size) rows += makeRow().also { pill.addView(it.view, linear()) }
        for ((row, download) in rows.zip(downloads)) {
            val symbol = when (download.status) {
                Download.Status.DOWNLOADING, Download.Status.PAUSED -> "arrow.down.circle.fill"
                Download.Status.SAVING, Download.Status.COMPLETED -> "checkmark.circle.fill"
                Download.Status.CANCELLED, Download.Status.FAILED -> "xmark.circle.fill"
            }
            row.mark.setImageDrawable(Symbols.drawable(context, symbol, 17f))
            row.title.text = download.fileName
            row.subtitle.text = subtitle(context, download)
            row.subtitle.maxLines = if (download.error == null) 1 else 3
            row.view.contentDescription = "${download.fileName}, ${row.subtitle.text}"
            row.view.setOnClickListener { open(download) }
            row.cross.setOnClickListener { close(download) }
        }
        visibility = if (downloads.isEmpty()) GONE else VISIBLE
    }

    private fun makeRow(): Row {
        val mark = ImageView(context).apply {
            imageTintList = com.levochkaa.openarc.ui.kit.tintOf(0xB3FFFFFF.toInt())
            scaleType = ImageView.ScaleType.CENTER
        }
        val title = line(17f, 600, Color.WHITE).apply { ellipsize = TextUtils.TruncateAt.MIDDLE }
        val subtitle = line(15f, 400, 0x99FFFFFF.toInt()).apply { ellipsize = TextUtils.TruncateAt.END }
        val cross = FrameLayout(context).apply {
            addView(View(context).apply { background = violet(0x26FFFFFF, 0x26FFFFFF, dp(10f)) }, frame(dp(36), dp(36), Gravity.CENTER))
            addView(context.symbol("xmark", 15f, SymbolWeight.BOLD) { Color.WHITE }, frame(MATCH, MATCH, Gravity.CENTER))
            contentDescription = context.getString(R.string.oa_close)
            asButton()
        }
        val view = context.row {
            checkId = "browser.downloads.toast"
            minimumHeight = dp(51)
            setPaddingRelative(dp(14), 0, dp(2), 0)
            addView(mark, linear(dp(24), dp(24)))
            addView(context.column {
                padding(0, dp(5))
                addView(title, linear())
                addView(subtitle, linear())
            }, linear(0, WRAP, 1f).apply { marginStart = dp(4) })
            addView(cross, linear(dp(48), dp(48)))
            asButton()
        }
        return Row(view, mark, title, subtitle, cross)
    }

    private fun line(size: Float, weight: Int, color: Int) = TextView(context).apply {
        themed { font(size, weight) }
        setTextColor(color)
        includeFontPadding = false
        maxLines = 1
    }

    companion object {
        /** What becomes of [download], and what a tap does next. */
        fun subtitle(context: Context, download: Download): String = when (download.status) {
            Download.Status.COMPLETED if download.id == UpdateInstall.ID -> context.getString(R.string.oa_browser_web_app_install_prompt_install)
            Download.Status.SAVING if download.id == UpdateInstall.ID -> context.getString(R.string.oa_browser_chat_install_installing)
            Download.Status.COMPLETED, Download.Status.SAVING -> context.getString(R.string.oa_downloads_toast_open)
            Download.Status.CANCELLED -> context.getString(R.string.oa_downloads_toast_cancelled)
            Download.Status.FAILED -> download.error ?: context.getString(R.string.oa_downloads_error_transfer)
            else -> DownloadService.progress(context, download)
        }
    }
}
