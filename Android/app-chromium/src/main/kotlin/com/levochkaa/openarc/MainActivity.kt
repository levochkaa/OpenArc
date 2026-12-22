package com.levochkaa.openarc

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import android.view.KeyEvent
import android.view.View
import com.levochkaa.openarc.browser.BrowserSession
import com.levochkaa.openarc.engine.chromium.ChromiumActivity
import com.levochkaa.openarc.engine.chromium.ChromiumEngine

/** The class name is the one the shared manifest declares. */
class MainActivity : ChromiumActivity() {
    private val process get() = (application as OpenArcApplication).process
    private var session: BrowserSession? = null

    override val engine get() = process.services.engine as ChromiumEngine

    override fun movesToOwnTask() = BrowserSession.movesToOwnTask(this)

    override fun createBrowserView(savedInstanceState: Bundle?): View =
        BrowserSession.create(this, process, savedInstanceState).also { session = it }.view

    override fun onNewIntent(newIntent: Intent, oldIntent: Intent) {
        super.onNewIntent(newIntent, oldIntent)
        session?.onNewIntent(newIntent)
    }

    override fun onStart() {
        super.onStart()
        session?.onStart()
    }

    override fun onStop() {
        super.onStop()
        session?.onStop()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        session?.onSaveInstanceState(outState)
    }

    override fun onWindowDestroyed() {
        session?.onDestroy()
    }

    override fun performOnConfigurationChanged(newConfig: Configuration) {
        session?.onConfigurationChanged()
        super.performOnConfigurationChanged(newConfig)
    }

    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean =
        session?.onKeyShortcut(keyCode, event) == true || super.onKeyShortcut(keyCode, event)
}
