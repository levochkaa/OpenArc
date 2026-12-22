package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.RectF
import android.view.View
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.shell.BarPanel
import com.levochkaa.openarc.ui.shell.SearchHost

/** Search over the bar: the address field and its suggestions. One per window. */
@SuppressLint("ViewConstructor")
class SearchPanel(context: Context, private val shell: Shell) : FrameLayout(context), BarPanel {
    override val view: View get() = this

    var host: SearchHost? = null

    /** What the person typed, without the part the field filled in. */
    val typedText: String get() = ""

    fun prepare(text: String, replacesPage: Boolean, isPrivate: Boolean) {}

    fun focus() {}

    fun startDictation() {}

    override fun setCapsule(frame: RectF, isBarDark: Boolean) {}

    override fun setShare(share: Float) {}

    override fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean): Boolean = true

    override fun onClosed() {}
}
