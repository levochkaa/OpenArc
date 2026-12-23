package com.levochkaa.openarc.ui.ai

import android.content.Context
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.ai.AiException
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.AiProviderKind
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.activity
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

object AiSetup {
    private var signInTab: String? = null

    /** Runs [then] once the provider chosen for chats can answer; until then the person sets it up. */
    fun whenChatReady(context: Context, shell: Shell, then: () -> Unit) {
        val ai = shell.services.ai
        context.activity.lifecycleScope.launch {
            if (ai.provider(ai.chatKind).isReady()) {
                then()
            } else {
                Sheet.show(context.activity, AiProvidersScreen(context.activity, shell, onChatReady = then))
            }
        }
    }

    /**
     * OpenAI's sign-in in a tab of this window. The tab closes when it is done, and closing it ends the sign-in.
     * [onDone] runs only after a sign-in.
     */
    fun signIn(context: Context, shell: Shell, anotherAccount: Boolean = false, onDone: () -> Unit) {
        val account = shell.services.ai.chatGpt.account
        val workspace = shell.workspace
        if (account.state.value.isSigningIn) {
            // OpenAI's page is still open: the person meant to go on with it.
            val open = signInTab?.takeIf { id -> workspace.state.value.tabs.any { it.id == id } } ?: return
            shell.showPage()
            workspace.selectTab(open)
            return
        }
        val scope = context.activity.lifecycleScope
        var tabId: String? = null
        var watch: Job? = null
        fun closeTab() {
            watch?.cancel()
            tabId?.let(workspace::closeTab)
        }
        val login = scope.launch {
            try {
                account.signIn(context.getString(R.string.oa_browser_chat_sign_in_callback_page), anotherAccount) { url ->
                    shell.open(url)
                    tabId = workspace.state.value.selectedTabId
                    signInTab = tabId
                }
            } catch (error: AiException) {
                closeTab()
                fail(context, shell, error.failure)
                return@launch
            }
            closeTab()
            onDone()
        }
        watch = scope.launch {
            workspace.state.first { state -> tabId != null && state.tabs.none { it.id == tabId } }
            login.cancel()
        }
    }

    internal fun fail(context: Context, shell: Shell, failure: AiFailure) {
        val problem = AiProblem.of(context, failure, AiProviderKind.CHATGPT, shell.services.ai, isPrivate = false)
        Alert(
            context.activity, context.getString(R.string.oa_couldnt_update_chatgpt_sign_in), problem.text,
            actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
        ).show()
    }
}
