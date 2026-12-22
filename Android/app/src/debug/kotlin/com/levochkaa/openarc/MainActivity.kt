package com.levochkaa.openarc

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.browser.BrowserSession

class MainActivity : ComponentActivity() {
    private var session: BrowserSession? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (BrowserSession.movesToOwnTask(this)) return
        val session = BrowserSession.create(this, (application as OpenArcApplication).process, savedInstanceState)
        this.session = session
        setContentView(session.view)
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

    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean =
        session?.onKeyShortcut(keyCode, event) == true || super.onKeyShortcut(keyCode, event)
}
