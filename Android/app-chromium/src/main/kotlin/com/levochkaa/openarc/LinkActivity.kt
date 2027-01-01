package com.levochkaa.openarc

import android.content.res.Configuration
import android.os.Bundle
import android.view.View
import com.levochkaa.openarc.browser.LinkSession
import com.levochkaa.openarc.engine.chromium.ChromiumActivity
import com.levochkaa.openarc.engine.chromium.ChromiumEngine

/** The class name is the one the shared manifest declares. */
class LinkActivity : ChromiumActivity() {
    private val process get() = (application as OpenArcApplication).process
    private var session: LinkSession? = null

    override val engine get() = process.services.engine as ChromiumEngine

    override fun createBrowserView(savedInstanceState: Bundle?): View =
        LinkSession.create(this, process, savedInstanceState).also { session = it }.view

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
