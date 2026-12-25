package com.levochkaa.openarc.ui.extensions

import android.annotation.SuppressLint
import android.content.Context
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import com.levochkaa.openarc.engine.EngineExtensionPopup
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.roundCorners
import kotlin.math.min
import kotlin.math.max

/** An extension's popup in a sheet, in the middle under the sheet's bar. */
internal class ExtensionPopupScreen(context: Context, private val popup: EngineExtensionPopup, override val title: String) : Screen(context) {
    override fun createView(): View = ExtensionPopupFrame(context, popup.view.apply { roundCorners(dp(12f)) }, popup::setRoom)
}

/**
 * Holds an extension's popup, which asks for its size through its layout parameters whenever its page changes. One that
 * wants more than there is gets what there is and hears of it through [onRoom].
 */
@SuppressLint("ViewConstructor")
internal class ExtensionPopupFrame(
    context: Context,
    private val popup: View,
    private val onRoom: (width: Int, height: Int) -> Unit,
) : FrameLayout(context) {
    init {
        addView(popup, frame(WRAP, WRAP, Gravity.TOP or Gravity.CENTER_HORIZONTAL))
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val across = paddingLeft + paddingRight
        val down = paddingTop + paddingBottom
        val params = popup.layoutParams
        onRoom((MeasureSpec.getSize(widthSpec) - across).coerceAtLeast(0), (MeasureSpec.getSize(heightSpec) - down).coerceAtLeast(0))
        popup.measure(spec(params.width, MeasureSpec.getSize(widthSpec) - across), spec(params.height, MeasureSpec.getSize(heightSpec) - down))
        setMeasuredDimension(
            size(popup.measuredWidth + across, widthSpec),
            size(popup.measuredHeight + down, heightSpec),
        )
    }

    private fun spec(wanted: Int, room: Int): Int {
        val most = room.coerceAtLeast(0)
        return if (wanted > 0) MeasureSpec.makeMeasureSpec(min(wanted, most), MeasureSpec.EXACTLY)
        else MeasureSpec.makeMeasureSpec(most, MeasureSpec.AT_MOST)
    }

    private fun size(wanted: Int, spec: Int): Int =
        if (MeasureSpec.getMode(spec) == MeasureSpec.EXACTLY) MeasureSpec.getSize(spec) else min(wanted, MeasureSpec.getSize(spec))
}
