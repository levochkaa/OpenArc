package com.levochkaa.openarc

import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.workspace.BrowserWorkspace
import com.levochkaa.openarc.ui.settings.AppLanguage
import com.levochkaa.openarc.ui.shell.BrowserWindow
import kotlinx.coroutines.launch

/** One browser window. Several share the process's services and one profile, each with its own tabs. */
class MainActivity : ComponentActivity() {
    private val app get() = application as OpenArcApplication
    private var workspace: BrowserWorkspace? = null
    private var window: BrowserWindow? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (movesToOwnTask()) return
        val services = app.services
        AppLanguage.apply(this, services.settings)
        val workspace = BrowserWorkspace.create(
            this, savedInstanceState, services.engine, services.settings, services.privacy::opensPrivately,
        )
        this.workspace = workspace
        val window = BrowserWindow(this, services, workspace)
        this.window = window
        setContentView(window.view)
        // A window that comes back must not open its first link again.
        val isBack = savedInstanceState != null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (!isBack) handle(intent)
        lifecycleScope.launch { workspace.restore() }
    }

    /**
     * Before Android 12 the system does not know the launch mode that keeps one window per task, and puts a link's
     * window into the task of the app it came from or over the browser's own window.
     */
    private fun movesToOwnTask(): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S || isTaskRoot) return false
        finish()
        val flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
        startActivity(Intent(intent).setClass(this, MainActivity::class.java).setFlags(flags))
        return true
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // Leaving the app depends on what started it last.
        setIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent) {
        val workspace = workspace ?: return
        val window = window ?: return
        when (val request = AppRequest.from(intent)) {
            is AppRequest.Link -> workspace.openLinkFromAnotherApp(request.url)
            is AppRequest.Search -> window.search(request.text)
            is AppRequest.Action -> window.open(request.link)
            is AppRequest.SignIn -> app.scope.launch { app.services.account.finishWebSignIn(request.callback) }
            AppRequest.Downloads -> window.showDownloads()
            null -> {}
        }
    }

    override fun onStart() {
        super.onStart()
        workspace?.setActive(true)
    }

    override fun onStop() {
        super.onStop()
        val workspace = workspace ?: return
        workspace.setActive(false)
        app.scope.launch { workspace.flush() }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        workspace?.save(outState)
    }

    override fun onDestroy() {
        workspace?.shutdown()
        super.onDestroy()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        AppLanguage.apply(this, app.services.settings)
        super.onConfigurationChanged(newConfig)
    }

    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean =
        event.hasModifiers(KeyEvent.META_CTRL_ON) && window?.onShortcut(keyCode) == true || super.onKeyShortcut(keyCode, event)
}
