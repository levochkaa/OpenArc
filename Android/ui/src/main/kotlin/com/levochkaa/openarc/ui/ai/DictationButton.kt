package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.widget.EditText
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.Shell

/** The microphone of a text field, 48 dp: what is heard goes after what was typed, and typing stops it. */
@SuppressLint("ViewConstructor")
class DictationButton(
    context: Context,
    private val shell: Shell,
    private val field: EditText,
    /** A short reason to show, such as a key OpenAI refused. */
    private val onError: (String) -> Unit,
) : FrameLayout(context) {
    val isListening: Boolean get() = false

    /** Runs when listening starts and ends. */
    var onListening: ((Boolean) -> Unit)? = null

    fun start() {}

    /** Ends at once; the words heard so far stay in the field. */
    fun stop() {}
}
