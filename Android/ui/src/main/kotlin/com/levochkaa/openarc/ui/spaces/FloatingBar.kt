package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.view.View
import android.view.ViewGroup
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import kotlin.math.max

/**
 * A sheet's view with a glass bar floating over its end. The content fills the view and scrolls under the bars;
 * [setInsets] tells it what they cover at its top and bottom.
 */
@SuppressLint("ViewConstructor")
internal class FloatingBar(
    context: Context,
    content: View,
    private val height: Float,
    private val setInsets: (top: Int, bottom: Int) -> Unit,
    makeBar: (GlassBackdrop) -> View,
) : ViewGroup(context) {
    private val backdrop = GlassBackdrop(context).apply { addView(content, frame()) }
    private val bar = makeBar(backdrop)
    private var topInset = 0
    private var bottomInset = 0

    init {
        clipChildren = false
        addView(backdrop)
        addView(bar)
    }

    /** The bar over the sheet's end, clear of the system's own bar or the keyboard. */
    private val margin get() = max(dp(15), bottomInset + dp(4))

    /** Again after the bar shows or hides, or the content has a new part. */
    fun updateInsets() =
        setInsets(topInset, if (bar.isVisible) dp(height).toInt() + margin + dp(18) else bottomInset + dp(24))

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
        backdrop.measure(exactly(width), exactly(height))
        bar.measure(exactly(width - dp(32)), exactly(dp(this.height).toInt()))
    }

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(max(0, size), MeasureSpec.EXACTLY)

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        backdrop.layout(0, 0, width, getHeight())
        val end = getHeight() - margin
        bar.layout(dp(16), end - bar.measuredHeight, width - dp(16), end)
    }
}
