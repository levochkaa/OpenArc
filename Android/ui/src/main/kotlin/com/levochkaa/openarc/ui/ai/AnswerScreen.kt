package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.view.Gravity
import android.view.View
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.window

/** An answer to one question over the page, gone when it closes. It covers the window by itself, without a sheet. */
class AnswerScreen(private val context: Context, private val shell: Shell, private val question: String) {
    fun show() = AnswerView(context, shell, question).show()
}

@SuppressLint("ViewConstructor")
private class AnswerView(context: Context, private val shell: Shell, question: String) :
    AnswerOverlay(context, context.getString(R.string.oa_browser_settings_chat_section)) {
    private val chat = ChatView(
        context, shell, shell.services.ai.chats.newId(), shell.workspace.state.value.selectedTab?.isPrivate == true,
    ).apply { setBackgroundColor(Color.TRANSPARENT) }

    override val appearing: List<View> = listOf(chat)

    init {
        addView(chat, frame())
        addView(closeButton, frame(dp(48), dp(48), Gravity.TOP or Gravity.END))
        window.onEdges(this) {
            (closeButton.layoutParams as LayoutParams).apply {
                topMargin = maxOf(dp(10), it.bars.top)
                marginEnd = dp(12) + if (layoutDirection == LAYOUT_DIRECTION_RTL) it.bars.left else it.bars.right
            }
            closeButton.requestLayout()
        }
        chat.ask(question)
    }

    override fun onClosing() = chat.onHide()

    override fun onClosed() = shell.services.ai.chats.discard(chat.chatId)
}
