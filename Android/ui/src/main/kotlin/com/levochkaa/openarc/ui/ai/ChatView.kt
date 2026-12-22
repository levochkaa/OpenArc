package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.Shell

/** A chat in place of a tab's page. */
@SuppressLint("ViewConstructor")
class ChatView(context: Context, private val shell: Shell, val chatId: String) : FrameLayout(context) {
    /** Pixels the window's bar covers at the bottom. */
    var barHeight = 0

    val title: String get() = ""

    fun ask(question: String) {}

    /** Another tab shows: the keyboard and dictation end, the answer goes on. */
    fun onHide() {}
}
