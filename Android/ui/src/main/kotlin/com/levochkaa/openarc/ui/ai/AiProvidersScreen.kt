package com.levochkaa.openarc.ui.ai

import android.content.Context
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListScreen

/** Who answers summaries and chats, and what each of them needs. */
class AiProvidersScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    override fun ListBuilder.build() {}
}

/** The OpenAI key that turns dictation over to Whisper. */
class WhisperKeyScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    override fun ListBuilder.build() {}
}

object AiSetup {
    /** Runs [then] once the provider chosen for chats can answer; until then the person sets it up. */
    fun whenChatReady(context: Context, shell: Shell, then: () -> Unit) {}
}
