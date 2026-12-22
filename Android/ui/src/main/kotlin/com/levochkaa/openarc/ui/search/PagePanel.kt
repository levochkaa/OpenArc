package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.RectF
import android.view.View
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.shell.BarPanel

/** The page menu's contents. One per window. */
@SuppressLint("ViewConstructor")
class PagePanel(context: Context, private val shell: Shell) : FrameLayout(context), BarPanel {
    override val view: View get() = this

    /** Display Options opened or closed; the shell gives the panel its new [contentHeight]. */
    var onHeightChange: (() -> Unit)? = null

    fun contentHeight(width: Int): Int = 0

    override fun setCapsule(frame: RectF, isBarDark: Boolean) {}

    override fun setShare(share: Float) {}

    override fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean): Boolean = true

    override fun onClosed() {}
}
