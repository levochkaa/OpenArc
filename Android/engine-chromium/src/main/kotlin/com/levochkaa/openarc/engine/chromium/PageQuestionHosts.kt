package com.levochkaa.openarc.engine.chromium

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import org.chromium.chrome.browser.login.ChromeHttpAuthHandler
import org.chromium.chrome.browser.tab.Tab
import org.chromium.components.browser_ui.http_auth.LoginPrompt
import org.chromium.components.javascript_dialogs.JavascriptModalDialog
import org.chromium.url.GURL

/** Brings the dialogs and password requests Chromium shows itself to the window's [ChromiumPageEngine]. */
internal class PageQuestionHosts private constructor(private val engine: ChromiumEngine) :
    JavascriptModalDialog.Host, ChromeHttpAuthHandler.Host {
    private class Question(val pages: ChromiumPageEngine, val id: String)

    private val questions = HashMap<Any, Question>()

    override fun show(
        dialog: JavascriptModalDialog,
        context: Context,
        message: String,
        promptText: String?,
        hasCancel: Boolean,
        isBeforeUnload: Boolean,
    ): Boolean {
        val activity = activity(context)
        val pages = engine.pageEngines.firstOrNull { it.activity === activity } ?: return false
        val kind = when {
            isBeforeUnload -> PageDialog.Kind.BeforeUnload
            promptText != null -> PageDialog.Kind.Prompt(promptText)
            hasCancel -> PageDialog.Kind.Confirm
            else -> PageDialog.Kind.Alert
        }
        // Chromium holds the page's script until the answer, so it must not come from inside this call.
        val id = pages.askDialog(kind, message) { response ->
            questions.remove(dialog)
            pages.view.post { dialog.answer(response is PageDialogResponse.Accept, (response as? PageDialogResponse.Accept)?.text) }
        }
        if (id != null) questions[dialog] = Question(pages, id)
        return true
    }

    override fun dismiss(dialog: JavascriptModalDialog) = withdraw(dialog)

    override fun show(tab: Tab, challengerUrl: GURL, answer: LoginPrompt.Observer): Boolean {
        val pages = engine.pageEngines.firstOrNull { it.page(tab) != null } ?: return false
        val id = pages.askAuthentication(tab, challengerUrl.origin.spec.trimEnd('/')) { response ->
            questions.remove(answer)
            when (response) {
                is PageAuthenticationResponse.Credentials -> answer.proceed(response.username, response.password)
                PageAuthenticationResponse.Cancel -> answer.cancel()
            }
        }
        if (id != null) questions[answer] = Question(pages, id)
        return true
    }

    override fun dismiss(answer: LoginPrompt.Observer) = withdraw(answer)

    private fun withdraw(key: Any) {
        questions.remove(key)?.let { it.pages.questions.withdraw(it.id) }
    }

    companion object {
        fun install(engine: ChromiumEngine) {
            val hosts = PageQuestionHosts(engine)
            JavascriptModalDialog.setHost(hosts)
            ChromeHttpAuthHandler.setHost(hosts)
        }

        private tailrec fun activity(context: Context?): Activity? =
            context as? Activity ?: activity((context as? ContextWrapper)?.baseContext ?: return null)
    }
}
