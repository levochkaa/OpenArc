package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.widget.FrameLayout
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.ui.Shell

/** The voice assistant over the window. */
@SuppressLint("ViewConstructor")
class VoiceAssistantView(context: Context, private val shell: Shell) : FrameLayout(context) {
    /** It ended by itself, by a tap or by handing a search over. */
    var onFinished: (() -> Unit)? = null

    fun start(page: Tab?) {}

    fun dismiss() {}
}
