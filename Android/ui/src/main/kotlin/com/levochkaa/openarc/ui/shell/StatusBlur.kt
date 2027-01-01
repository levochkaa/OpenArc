package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GradedBlur
import com.levochkaa.openarc.ui.kit.GradedBlur.Step
import com.levochkaa.openarc.ui.kit.GradedBlur.Wash
import com.levochkaa.openarc.ui.kit.frame

/**
 * The page under the clock, as iOS has it on an iPad, whose status bar is as low as Android's. A near blur keeps the shapes
 * of the page and weakens toward the lower edge. A wide one lies half over it.
 */
@SuppressLint("ViewConstructor")
internal class StatusBlur(context: Context, backdrop: GlassBackdrop) : FrameLayout(context) {
    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        addView(GradedBlur(context, backdrop, NEAR), frame())
        addView(GradedBlur(context, backdrop, WIDE, TINT, strength = 0.57f), frame())
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        for (index in 0 until childCount) {
            val blur = getChildAt(index)
            blur.measure(
                MeasureSpec.makeMeasureSpec(right - left, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(bottom - top, MeasureSpec.EXACTLY),
            )
            blur.layout(0, 0, right - left, bottom - top)
        }
    }

    private companion object {
        /**
         * Fitted to a hard edge under iOS's band: deviations of 1.4, 3.2 and 5.5 points near and 34 wide, and a tint under
         * which black turns to 11 of 255 and white to 254.
         */
        val NEAR = listOf(Step(2.1f, 0.9f, 0.72f), Step(5.2f, 0.72f, 0.5f), Step(9.2f, 0.5f, 0.3f))
        val WIDE = listOf(Step(58.5f, 0.9f, 0.35f))
        val TINT = Wash(0x0CEAEAEA, 0.9f, 0.35f)
    }
}
