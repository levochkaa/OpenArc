package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Switch
import androidx.core.graphics.ColorUtils

/** The on-off switch, 51 by 31 dp. Its row handles the touch; it shows the state. */
class Toggle(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private var off = 0
    private var on = 0
    private var share = 0f
    private val motion = SpringValue(0f) {
        share = it
        invalidate()
    }

    var isOn = false
        private set

    init {
        themed {
            off = it.secondaryFill
            on = it.green
            invalidate()
        }
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun set(isOn: Boolean, animated: Boolean) {
        this.isOn = isOn
        val target = if (isOn) 1f else 0f
        if (animated && isAttachedToWindow) motion.animateTo(target, Spring(0.28f), threshold = 0.002f) else motion.snapTo(target)
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) = setMeasuredDimension(dp(51), dp(31))

    override fun onDraw(canvas: Canvas) {
        val radius = height / 2f
        paint.color = ColorUtils.blendARGB(off, on, share.coerceIn(0f, 1f))
        paint.clearShadowLayer()
        canvas.drawRoundRect(0f, 0f, width.toFloat(), height.toFloat(), radius, radius, paint)
        val place = if (isRtl) 1 - share else share
        paint.color = 0xFFFFFFFF.toInt()
        paint.setShadowLayer(dp(3f), 0f, dp(1.5f), 0x26000000)
        canvas.drawCircle(lerp(radius, width - radius, place), radius, radius - dp(2f), paint)
    }

    companion object {
        /** Makes a row read as a switch. */
        fun describe(info: AccessibilityNodeInfo, isOn: Boolean) {
            info.className = Switch::class.java.name
            info.isCheckable = true
            @Suppress("DEPRECATION")
            info.isChecked = isOn
        }
    }
}
