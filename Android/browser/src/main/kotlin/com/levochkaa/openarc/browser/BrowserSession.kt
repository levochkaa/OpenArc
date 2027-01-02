package com.levochkaa.openarc.browser

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.data.workspace.BrowserWorkspace
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.settings.AppLanguage
import com.levochkaa.openarc.ui.shell.BrowserWindow
import com.levochkaa.openarc.ui.system.Review
import com.levochkaa.openarc.ui.system.Shortcuts
import com.levochkaa.openarc.ui.system.WebAppIcons
import java.io.IOException
import kotlinx.coroutines.async
import kotlinx.coroutines.launch

/**
 * One browser window. Several share the process's services and one profile, each with its own tabs. Its activity is the
 * engine's own kind and passes its events on.
 */
class BrowserSession private constructor(
    private val activity: ComponentActivity,
    private val process: BrowserProcess,
    val workspace: BrowserWorkspace,
) {
    private val window = BrowserWindow(activity, process.services, workspace)

    /** Fills the activity. */
    val view: View get() = window.view

    private fun start(savedInstanceState: Bundle?) {
        savedInstanceState?.let(window::restore)
        // A window that comes back must not open its first link again.
        val flags = activity.intent.flags
        val isBack = savedInstanceState != null || flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (!isBack) handle(activity.intent)
        activity.lifecycleScope.launch {
            process.services.privacy.awaitPrivateSites()
            workspace.restore()
        }
        // Once the window has nothing better to do.
        Looper.myQueue().addIdleHandler {
            Shortcuts.publish(activity)
            process.scope.launch { WebAppIcons(activity.applicationContext).clean() }
            false
        }
    }

    fun onNewIntent(intent: Intent) {
        // Leaving the app depends on what started it last.
        activity.intent = intent
        handle(intent)
    }

    private fun handle(intent: Intent) {
        when (val request = AppRequest.from(intent)) {
            is AppRequest.Link -> workspace.openLinkFromAnotherApp(request.url, request.isForBrowser)
            is AppRequest.File -> openFile(request)
            is AppRequest.Search -> window.search(request.text)
            is AppRequest.Action -> window.open(request.link)
            is AppRequest.SignIn -> activity.lifecycleScope.launch { finishSignIn(request.callback) }
            AppRequest.Downloads -> window.showDownloads()
            null -> {}
        }
    }

    private fun openFile(request: AppRequest.File) {
        // The right to read the file ends with this activity.
        activity.lifecycleScope.launch {
            try {
                workspace.openLinkFromAnotherApp(OpenedFiles(activity).take(request.uri, request.type))
            } catch (_: IOException) {
                window.toast(activity.getString(R.string.oa_this_file_cant_be_opened), "exclamationmark.triangle")
            }
        }
    }

    private suspend fun finishSignIn(callback: String) {
        val account = process.services.account
        // Leaving the window does not stop it. Any app can send a callback; one nobody waits for changes nothing.
        if (process.scope.async { account.finishWebSignIn(callback) }.await()) window.endSignIn()
    }

    fun onStart() {
        workspace.setActive(true)
        process.services.updates.appeared()
        process.services.usageMarks.appeared()
        Review(activity, process.services.settings).recordActiveDay()
    }

    fun onStop() {
        workspace.setActive(false)
        process.services.usageMarks.left()
        process.scope.launch { workspace.flush() }
    }

    fun onSaveInstanceState(outState: Bundle) {
        workspace.save(outState)
        window.save(outState)
    }

    fun onDestroy() = workspace.shutdown()

    /** Before the activity passes the change on. */
    fun onConfigurationChanged() {
        AppLanguage.apply(activity, process.services.settings)
        // The activity stays, so its theme must read the new night mode itself.
        activity.theme.rebase()
    }

    companion object {
        fun create(activity: ComponentActivity, process: BrowserProcess, savedInstanceState: Bundle?): BrowserSession {
            val services = process.services
            AppLanguage.apply(activity, services.settings)
            val workspace = BrowserWorkspace.create(
                activity, savedInstanceState, services.engine, services.settings, services.privacy::opensPrivately,
            )
            return BrowserSession(activity, process, workspace).apply { start(savedInstanceState) }
        }

        /**
         * Before Android 12 the system does not know the launch mode that keeps one window per task, and puts a link's
         * window into the task of the app it came from or over the browser's own window. True when [activity] is such a
         * window: it has finished, and one in the right task opens.
         */
        fun movesToOwnTask(activity: ComponentActivity): Boolean {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S || activity.isTaskRoot) return false
            activity.finish()
            val flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
            activity.startActivity(Intent(activity.intent).setClass(activity, activity.javaClass).setFlags(flags))
            return true
        }
    }
}
