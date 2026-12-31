package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.text.TextPaint
import android.text.TextUtils
import android.view.View
import androidx.core.net.toUri
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.sp
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.shell.SiteName
import com.levochkaa.openarc.ui.shell.mix
import kotlin.math.min

/**
 * The address in the middle of the row. A site too long for it keeps its end, which names who owns it, and fades at its
 * start; an address without a site keeps its start.
 */
@SuppressLint("ViewConstructor")
internal class HostText(context: Context) : View(context) {
    private val name = SiteName(context)
    private val site = name.paint
    private val note = Paint(Paint.ANTI_ALIAS_FLAG)
    private var text = ""
    private var keepsEnd = false
    private var isInsecure = false

    /** 0: the name as in the bar, in a capsule [barWidth] wide; 1: as in the row. */
    private var share = 1f
    private var barWidth = 0f
    private var barInk = 0
    private var ink = 0

    init {
        themed { invalidate() }
    }

    /** [isScripted]: an empty page a site wrote into. It must not pass for the home. */
    fun show(url: String?, isScripted: Boolean) {
        text = if (isScripted) Tab.BLANK_URL else url?.let(PageCommands::displayAddress).orEmpty()
        keepsEnd = url != null && PageCommands.isWeb(url)
        isInsecure = url?.toUri()?.scheme.equals("http", ignoreCase = true)
        contentDescription = when {
            text.isEmpty() -> context.getString(R.string.oa_search_or_enter_address_2)
            isInsecure -> context.getString(R.string.oa_not_secure) + ", " + text
            else -> text
        }
        invalidate()
    }

    /** The site's color here and on the bar, and that of what stands before it. */
    fun setInk(name: Int, onBar: Int, before: Int) {
        ink = name
        barInk = onBar
        note.color = before
        invalidate()
    }

    fun setShare(share: Float, wide: Float) {
        if (share == this.share && wide == barWidth) return
        this.share = share
        barWidth = wide
        invalidate()
    }

    fun goesOn(title: String?, wide: Float): Boolean {
        if (title != text || text.isEmpty() || isInsecure) return false
        // The bar always keeps the end of a long one.
        if (keepsEnd) return true
        val room = name.barRoom(wide, isInsecure)
        site.textSize = name.barSize(text, room)
        return site.measureText(text) <= room
    }

    /** For the field that takes the [row]'s place; [left] is this view's in the panel. */
    fun origin(row: RectF, left: Float, fill: Int, border: Int, ink: Int): RowOrigin {
        val prefix = fit()
        val room = width - note.measureText(prefix)
        val length = site.measureText(text)
        // After what says that the site is not secure.
        val middle = if (length <= room) width - room / 2 else if (keepsEnd) width - length / 2 else width - room + length / 2
        return RowOrigin(row, text, left + middle, site.textSize, room, keepsEnd, fill, border, ink)
    }

    /** [scale] is that of the system's font size. */
    private fun setSizes(scale: Float) {
        site.textSize = dp(17f) * scale
        note.textSize = dp(16f) * scale
    }

    /** Sizes the row's text, and returns what stands before the site. */
    private fun fit(): String {
        val large = context.sp(1f) / dp(1f)
        setSizes(large)
        // Before the site in every language, so its end faces the site.
        val prefix = if (isInsecure) "\u200E" + context.getString(R.string.oa_not_secure) + " - " else ""
        // The site matters more than its size: large type gives way to fit it, down to the normal one.
        val total = note.measureText(prefix) + site.measureText(text)
        if (large > 1 && text.isNotEmpty() && total > width) setSizes((large * width / total).coerceAtLeast(1f))
        return prefix
    }

    override fun onDraw(canvas: Canvas) {
        val prefix = fit()
        val middle = height / 2f
        val baseline = middle - (site.ascent() + site.descent()) / 2
        if (text.isEmpty()) {
            val hint = TextUtils.ellipsize(context.getString(R.string.oa_search_or_enter_address_2), TextPaint(note), width.toFloat(), TextUtils.TruncateAt.END)
            canvas.drawText(hint, 0, hint.length, (width - note.measureText(hint, 0, hint.length)) / 2, baseline, note)
            return
        }
        val prefixWidth = note.measureText(prefix)
        var room = width - prefixWidth
        if (share < 1) {
            // From the bar's size and room into the row's, all the way with the capsule.
            val barRoom = name.barRoom(barWidth, isInsecure)
            val own = site.textSize
            site.textSize = lerp(name.barSize(text, barRoom), own, share)
            room = lerp(barRoom, room, share)
        }
        val length = min(site.measureText(text), room)
        val left = (width - prefixWidth - length) / 2
        canvas.drawText(prefix, left, baseline, note)
        site.color = mix(barInk, ink, share.coerceIn(0f, 1f))
        name.draw(canvas, text, left + prefixWidth, length, middle, keepsEnd)
    }
}
