package com.levochkaa.openarc

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import android.view.View
import com.levochkaa.openarc.browser.WebAppSession
import com.levochkaa.openarc.data.webapp.WebApp
import com.levochkaa.openarc.engine.PageDisplay
import com.levochkaa.openarc.engine.chromium.ChromiumActivity
import com.levochkaa.openarc.engine.chromium.ChromiumEngine

/** The class name is the one the shared manifest declares. */
class WebAppActivity : ChromiumActivity() {
    private val process get() = (application as OpenArcApplication).process
    private var session: WebAppSession? = null
    private var app: WebApp? = null

    override val engine get() = process.services.engine as ChromiumEngine

    override val pageDisplay get() = app?.display ?: PageDisplay.STANDALONE

    /** The window has a task of its own already; without an app there is no window. */
    override fun movesToOwnTask(): Boolean {
        app = WebAppSession.app(this)
        return app == null
    }

    override fun createBrowserView(savedInstanceState: Bundle?): View =
        WebAppSession.create(this, process, checkNotNull(app), savedInstanceState).also { session = it }.view

    override fun onNewIntent(newIntent: Intent, oldIntent: Intent) {
        super.onNewIntent(newIntent, oldIntent)
        session?.onNewIntent(newIntent)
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
}
