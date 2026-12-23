package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.view.View
import android.view.ViewGroup
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.window
import kotlin.math.max

/**
 * The Spaces sheet's pages with the glass strip floating over their end, or standing as a rail at their side on a phone
 * that unfolds like a passport ([com.levochkaa.openarc.ui.kit.isPassportShaped]). The pages fill the view and scroll under the bars; [setInsets] tells
 * them what is covered.
 */
@SuppressLint("ViewConstructor")
internal class SpacesLayout(
    context: Context,
    pages: View,
    makeStrip: (GlassBackdrop) -> SpaceStrip,
    private val setInsets: (top: Int, bottom: Int, end: Int) -> Unit,
    /** The strip became a rail or lies down again; called while the view measures itself. */
    private val onRail: (Boolean) -> Unit,
) : ViewGroup(context) {
    private val backdrop = GlassBackdrop(context).apply { addView(pages, frame()) }
    private val strip = makeStrip(backdrop)
    private var topInset = 0
    private var bottomInset = 0

    init {
        clipChildren = false
        addView(backdrop)
        addView(strip)
    }

    /** From the sheet's end to the strip, clear of the system's own bar or the keyboard. */
    private val margin get() = max(dp(if (strip.isRail) 20 else 15), bottomInset + dp(4))

    /** Again after the strip shows or hides, or the pages have a new part. */
    fun updateInsets() {
        val isUnder = strip.isVisible && !strip.isRail
        setInsets(
            topInset,
            if (isUnder) dp(SpaceStrip.HEIGHT).toInt() + margin + dp(18) else bottomInset + dp(24),
            if (strip.isVisible && strip.isRail) dp(SpaceStrip.RAIL_WIDTH).toInt() else 0,
        )
    }

    /** The sheet's bar and the keyboard or the system's bar. */
    override fun setPadding(left: Int, top: Int, right: Int, bottom: Int) {
        topInset = top
        bottomInset = bottom
        updateInsets()
        requestLayout()
    }

    override fun getPaddingTop() = topInset

    override fun getPaddingBottom() = bottomInset

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val isRail = context.window.isPassport && width >= dp(480)
        if (isRail != strip.isRail) {
            strip.isRail = isRail
            updateInsets()
            onRail(isRail)
        }
        backdrop.measure(exactly(width), exactly(height))
        if (isRail) {
            strip.measure(exactly(dp(SpaceStrip.RAIL_WIDTH).toInt()), exactly(height - topInset - dp(16) - margin))
        } else {
            strip.measure(exactly(width - dp(32)), exactly(dp(SpaceStrip.HEIGHT).toInt()))
        }
    }

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(max(0, size), MeasureSpec.EXACTLY)

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        backdrop.layout(0, 0, width, height)
        val x = if (!strip.isRail) dp(16) else if (isRtl) 0 else width - strip.measuredWidth
        val end = height - margin
        strip.layout(x, end - strip.measuredHeight, x + strip.measuredWidth, end)
    }
}
