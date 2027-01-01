package com.levochkaa.openarc

import android.content.res.Configuration
import android.os.Bundle
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.browser.LinkSession

class LinkActivity : ComponentActivity() {
    private var session: LinkSession? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val session = LinkSession.create(this, (application as OpenArcApplication).process, savedInstanceState)
        this.session = session
        setContentView(session.view)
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
