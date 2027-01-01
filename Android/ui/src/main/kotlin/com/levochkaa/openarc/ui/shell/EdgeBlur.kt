package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GradedBlur
import com.levochkaa.openarc.ui.kit.dp

/**
 * A blur of the page that grows from nothing to its full strength toward the window's bottom edge, under the floating
 * bar. Each of a few blurs is stronger than the last and starts lower.
 */
@SuppressLint("ViewConstructor")
internal class EdgeBlur(context: Context, backdrop: GlassBackdrop) : GradedBlur(context, backdrop, STEPS, wash(0f)) {
    /** 0 over a light page, 1 over a dark one. */
    var darkness = 0f
        set(value) {
            if (field == value) return
            field = value
            wash = wash(value)
        }

    /** The bar above it is down by [collapse]. One that [vanishes] leaves nothing, so the blur's reach goes along. */
    fun follow(collapse: Float, vanishes: Boolean) {
        translationY = if (vanishes) collapse * dp(REACH) else 0f
    }

    companion object {
        /** How far above the bar it begins, in dp. */
        const val REACH = 28f

        private val STEPS = listOf(Step(3f, 0f, 0.35f), Step(8f, 0.2f, 0.65f), Step(18f, 0.5f, 1f))

        private fun wash(darkness: Float) = Wash(mix(0x73FFFFFF, 0x59000000, darkness), 0.1f, 1f)
    }
}
