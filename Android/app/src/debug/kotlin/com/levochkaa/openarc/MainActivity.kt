package com.levochkaa.openarc

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.browser.BrowserSession
import com.levochkaa.openarc.check.AppCheck

class MainActivity : ComponentActivity() {
    private var session: BrowserSession? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (BrowserSession.movesToOwnTask(this)) return
        val process = (application as OpenArcApplication).process
        AppCheck.prepare(intent, process.services.settings.preferences)
        val session = BrowserSession.create(this, process, savedInstanceState)
        this.session = session
        setContentView(session.view)
        AppCheck.start(this, session.workspace)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        session?.onNewIntent(intent)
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

    override fun onDestroy() {
        session?.onDestroy()
        super.onDestroy()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        session?.onConfigurationChanged()
        super.onConfigurationChanged(newConfig)
    }
}
