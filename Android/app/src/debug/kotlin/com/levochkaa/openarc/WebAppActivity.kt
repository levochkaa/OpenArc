package com.levochkaa.openarc

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.browser.WebAppSession

class WebAppActivity : ComponentActivity() {
    private var session: WebAppSession? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = WebAppSession.app(this) ?: return
        val session = WebAppSession.create(this, (application as OpenArcApplication).process, app, savedInstanceState)
        this.session = session
        setContentView(session.view)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        session?.onNewIntent(intent)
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
