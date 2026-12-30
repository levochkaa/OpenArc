package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.net.toUri
import androidx.core.view.ViewCompat
import androidx.core.view.isVisible
import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.centered
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import kotlin.math.asin
import kotlin.math.max
import kotlin.math.min

/** In place of a page that failed to load: a sad face and the error. Reloading stays in the page menu. */
class LoadErrorView(context: Context) : ScrollView(context) {
    private val face = LoadErrorFace(context)
    private val title = label(28f, 600) { if (it.isDark) 0xFFFEFEFE.toInt() else 0xFF0E115F.toInt() }
    private val message = label(20f, 400) { if (it.isDark) 0xFF898A89.toInt() else 0xFF898BA6.toInt() }
    /** Never translated: people send a picture of it, and it says what failed. */
    private val details = label(15f, 400) { if (it.isDark) 0xFF898A89.toInt() else 0xFF898BA6.toInt() }.apply {
        textDirection = TEXT_DIRECTION_LTR
        isVisible = false
    }
    private val words = context.column {
        gravity = Gravity.CENTER
        addView(face, linear(dp(LoadErrorFace.WIDTH).toInt(), dp(LoadErrorFace.HEIGHT).toInt()))
        addView(title, linear().apply { topMargin = dp(62) })
        addView(message, linear().apply { topMargin = dp(14) })
        addView(details, linear().apply { topMargin = dp(20) })
    }
    private val area = Rect()
    private var error: PageError? = null
    private var url: String? = null

    init {
        checkId = "browser.loadError"
        isFillViewport = true
        isVerticalScrollBarEnabled = false
        addView(words, frame())
        themed { setBackgroundColor(if (it.isDark) 0xFF000000.toInt() else BACKGROUND) }
        ViewCompat.setAccessibilityHeading(title, true)
        refreshTexts()
    }

    private fun label(size: Float, weight: Int, color: (Palette) -> Int) = TextView(context).apply {
        gravity = Gravity.CENTER
        themed {
            font(size, weight)
            setTextColor(color(it))
        }
    }

    fun refreshTexts() {
        title.setText(R.string.oa_loading_error)
        error?.let { setError(it, url) }
    }

    /** [url] is the page that failed: after a redirect not the address the person opened. */
    fun setError(error: PageError, url: String?) {
        this.error = error
        this.url = url
        details.text = details(error, url)
        details.isVisible = details.text.isNotEmpty()
        message.text = when (error.kind) {
            PageError.Kind.OFFLINE -> context.getString(R.string.oa_there_is_no_internet_connection)
            PageError.Kind.NAME_NOT_RESOLVED -> context.getString(R.string.oa_the_site_was_not_found_check_the_address)
            PageError.Kind.TIMED_OUT -> context.getString(R.string.oa_the_site_took_too_long_to_answer)
            PageError.Kind.CONNECTION -> context.getString(R.string.oa_couldnt_connect_to_the_site)
            PageError.Kind.CERTIFICATE ->
                context.getString(R.string.oa_the_sites_certificate_is_not_valid_so_the_page_was_not_opened)
            PageError.Kind.INSECURE -> context.getString(R.string.oa_the_site_does_not_support_https_to_open_it_turn_off_https_only_in_settin)
            PageError.Kind.UNSUPPORTED -> context.getString(R.string.oa_this_link_requires_an_unsupported_app_or_browser_page_open_another_web_a)
            PageError.Kind.CRASHED ->
                context.getString(R.string.oa_the_page_stopped_responding_tap_reload_to_try_again)
            // The engine's own name for a failure without words here; the browser's reason is words already.
            PageError.Kind.OTHER ->
                if (error.code == 0 && error.detail.isNotEmpty()) error.detail
                else listOf(context.getString(R.string.oa_page_could_not_load), error.detail).filter { it.isNotEmpty() }.joinToString("\n")
        }
    }

    fun setInsets(insets: Rect) {
        area.set(insets)
        applyInsets()
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        // Changing a child's padding needs another pass than this one.
        post(::applyInsets)
    }

    /**
     * The words center on the whole view, clear of the side insets, unless that leaves them narrower than 240 dp; then
     * they center in what the insets leave.
     */
    private fun applyInsets() {
        val side = dp(40)
        val even = max(side, max(area.left, area.right) + dp(16))
        val isEven = width - 2 * even >= dp(240)
        words.setPadding(if (isEven) even else area.left + side, area.top, if (isEven) even else area.right + side, area.bottom)
    }

    companion object {
        private const val BACKGROUND = 0xFFEAEBEE.toInt()

        private const val NAMES = 3

        /**
         * The site whose certificate failed, Chromium's name for the reason, whom the certificate is for and by, and the
         * server's addresses: a line each.
         */
        fun details(error: PageError, url: String?): String {
            if (error.kind != PageError.Kind.CERTIFICATE) return ""
            val certificate = error.certificate
            return listOf(
                url?.toUri()?.host.orEmpty(),
                error.detail.removePrefix("net::"),
                line("SAN", certificate?.names.orEmpty()),
                line("CA", listOfNotNull(certificate?.issuer)),
                line("IP", certificate?.addresses.orEmpty()),
            ).filter { it.isNotEmpty() }.joinToString("\n")
        }

        private fun line(label: String, values: List<String>): String {
            val known = values.filter { it.isNotEmpty() }
            if (known.isEmpty()) return ""
            val rest = known.size - NAMES
            return "$label: " + known.take(NAMES).joinToString() + if (rest > 0) " +$rest" else ""
        }
    }
}

/** Two crossed-out eyes over a frown, in thick round strokes. */
private class LoadErrorFace(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeWidth = 20f
    }
    private val path = Path().apply {
        for (x in listOf(28.5f, 104.5f)) {
            moveTo(x - EYE, 28.5f - EYE)
            lineTo(x + EYE, 28.5f + EYE)
            moveTo(x + EYE, 28.5f - EYE)
            lineTo(x - EYE, 28.5f + EYE)
        }
        val half = asin(MOUTH_HALF / MOUTH_RADIUS)
        val y = MOUTH_END + MOUTH_RADIUS * kotlin.math.cos(half)
        val degrees = Math.toDegrees(half.toDouble()).toFloat()
        addArc(
            WIDTH / 2 - MOUTH_RADIUS, y - MOUTH_RADIUS, WIDTH / 2 + MOUTH_RADIUS, y + MOUTH_RADIUS, -90 - degrees, 2 * degrees,
        )
    }

    init {
        themed {
            paint.color = if (it.isDark) 0xFF343434.toInt() else 0xFFBEC0D1.toInt()
            invalidate()
        }
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    override fun onDraw(canvas: Canvas) {
        val scale = min(width / WIDTH, height / HEIGHT)
        canvas.scale(scale, scale)
        canvas.drawPath(path, paint)
    }

    companion object {
        const val WIDTH = 133f
        const val HEIGHT = 142.3f
        private const val EYE = 18.5f
        private const val MOUTH_RADIUS = 103f
        private const val MOUTH_HALF = 51.85f
        private const val MOUTH_END = 132.3f
    }
}

/** A title, a few words and a button in the middle: while the tabs come back, and when they or the changes to them cannot. */
class NoticeView(context: Context) : ScrollView(context) {
    private val title = context.text(TextStyle.TITLE2)
    private val message = context.text(TextStyle.BODY) { it.secondaryLabel }
    private val action = context.text(TextStyle.HEADLINE) { it.blue }.apply {
        padding(dp(20), dp(12))
        minHeight = dp(48)
        gravity = Gravity.CENTER
        themed { background = rounded(it.blue and 0xFFFFFF or 0x26000000, dp(24f)) }
        asButton()
        PressFeedback(this, 0.95f)
    }
    private val words = context.column {
        gravity = Gravity.CENTER
        addView(title, linear())
        addView(message, linear().apply { topMargin = dp(12) })
        addView(action, LinearLayout.LayoutParams(WRAP, WRAP).apply { topMargin = dp(16) })
    }

    init {
        isFillViewport = true
        for (view in listOf(title, message)) view.centered()
        ViewCompat.setAccessibilityHeading(title, true)
        addView(words, frame())
        themed { setBackgroundColor(it.background) }
    }

    fun show(title: Int, message: CharSequence, action: Int?, onClick: () -> Unit) {
        this.title.setText(title)
        this.message.text = message
        action?.let(this.action::setText)
        this.action.visibility = if (action == null) GONE else VISIBLE
        this.action.setOnClickListener { onClick() }
        visibility = VISIBLE
    }

    fun setInsets(insets: Rect) =
        words.setPadding(insets.left + dp(24), insets.top, insets.right + dp(24), insets.bottom)
}

