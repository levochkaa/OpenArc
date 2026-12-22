package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.Shell

/** Find on Page, in the bar's place and above the keyboard. */
@SuppressLint("ViewConstructor")
class FindBar(context: Context, private val shell: Shell) : FrameLayout(context) {
    var onClosed: (() -> Unit)? = null

    fun open() {}

    fun close() {}
}
