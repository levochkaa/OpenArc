package com.levochkaa.openarc.ui.extensions

import android.annotation.SuppressLint
import android.content.Context
import android.view.View
import android.widget.FrameLayout
import androidx.core.view.ViewCompat
import com.levochkaa.openarc.ui.kit.blockTouches
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import kotlin.math.max
import kotlin.math.min

/** A card over the control it belongs to, for a wide window where a phone's has a sheet. */
@SuppressLint("ViewConstructor")
internal class Popover(
    context: Context,
    private val anchor: View,
    title: CharSequence,
    content: View,
    /** The most it takes, dp. */
    private val width: Int,
    private val height: Int,
    /** False makes it as small as its content. */
    private val isFixed: Boolean,
    private val onDismiss: () -> Unit = {},
) : FrameLayout(context), WindowView.Overlay {
    private val window = context.window
    private val pane = FrameLayout(context).apply {
        themed { setBackgroundColor(it.groupedBackground) }
        roundCorners(dp(20f))
        elevation = dp(16f)
        blockTouches()
        addView(content, frame(if (isFixed) MATCH_PARENT else WRAP, if (isFixed) MATCH_PARENT else WRAP))
    }
    override var isClosing = false
        private set
    private var afterClose: (() -> Unit)? = null
    private val growth = SpringValue(0f) {
        pane.scaleX = lerp(0.6f, 1f, it)
        pane.scaleY = lerp(0.6f, 1f, it)
        pane.alpha = (it * 1.5f).coerceIn(0f, 1f)
    }

    override val view: View get() = this

    init {
        setOnClickListener { dismiss() }
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        ViewCompat.setAccessibilityPaneTitle(pane, title)
        addView(pane)
        window.onEdges(this) { requestLayout() }
        growth.snapTo(0f)
    }

    fun show() = apply {
        window.show(this)
        window.hideKeyboard()
        post { growth.animateTo(1f, Spring(0.32f), threshold = 0.001f) }
    }

    fun dismiss(onEnd: () -> Unit = {}) {
        if (isClosing) return
        isClosing = true
        afterClose = onEnd
        growth.animateTo(0f, Spring(0.22f), threshold = 0.01f) {
            window.remove(this)
            onDismiss()
            afterClose?.invoke()
        }
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val across = MeasureSpec.getSize(widthSpec)
        val down = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(across, down)
        val mode = if (isFixed) MeasureSpec.EXACTLY else MeasureSpec.AT_MOST
        val edges = window.edges
        val room = down - max(edges.bottom, down - anchorTop()) - edges.bars.top - dp(20)
        pane.measure(
            MeasureSpec.makeMeasureSpec(min(dp(width), across - dp(24)), mode),
            MeasureSpec.makeMeasureSpec(max(0, min(dp(height), room)), mode),
        )
    }

    private val at = IntArray(2)

    private fun anchorTop(): Int {
        anchor.getLocationInWindow(at)
        return at[1]
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val lowest = min(anchorTop(), getHeight() - window.edges.bottom)
        val middle = at[0] + anchor.width / 2
        val edge = dp(12)
        val most = max(edge, getWidth() - window.edges.bars.right - edge - pane.measuredWidth)
        val x = (middle - pane.measuredWidth / 2).coerceIn(min(edge + window.edges.bars.left, most), most)
        val y = lowest - dp(8) - pane.measuredHeight
        pane.layout(x, y, x + pane.measuredWidth, y + pane.measuredHeight)
        pane.pivotX = (middle - x).toFloat()
        pane.pivotY = pane.measuredHeight.toFloat()
    }

    override fun onBack(): Boolean {
        dismiss()
        return true
    }

    override fun onShowPage() = dismiss()

    private companion object {
        const val MATCH_PARENT = -1
    }
}
