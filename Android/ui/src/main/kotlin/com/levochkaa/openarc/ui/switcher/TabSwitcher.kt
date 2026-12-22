package com.levochkaa.openarc.ui.switcher

import android.annotation.SuppressLint
import android.content.Context
import android.view.View
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.shell.SwitcherStage

/** The tab switcher: a row of overlapping cards or a grid. The shell puts it under the bar for as long as it is open. */
@SuppressLint("ViewConstructor")
class TabSwitcher(context: Context, private val shell: Shell, private val thumbnails: Thumbnails) : View(context) {
    var stage: SwitcherStage? = null

    /** Cards are on their way in or out. */
    var isAnimating = false
        private set

    init {
        background = AppBackdrop()
    }

    /** The page shrinks into its card and the other tabs fly out of the bar's stack. */
    fun open() {}

    /** Goes back to the page of [tabId], or to the open tab. */
    fun close(tabId: String?) {
        stage?.willLand(tabId)
        closeInstantly()
    }

    fun closeInstantly() {
        stage?.didClose()
    }

    /** Two fingers on the page, before [open], or on the cards. The numbers are in this view's pixels. */
    fun beginPinch(x: Float, y: Float) {}

    fun pinch(scale: Float, x: Float, y: Float) {}

    fun endPinch(cancelled: Boolean) {}
}
