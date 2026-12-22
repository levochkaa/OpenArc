package com.levochkaa.openarc

import android.app.Application
import com.levochkaa.openarc.browser.BrowserProcess
import com.levochkaa.openarc.engine.webview.WebViewEngine

class OpenArcApplication : Application() {
    lateinit var process: BrowserProcess
        private set

    override fun onCreate() {
        super.onCreate()
        // WebView's helper processes start this class too.
        if (getProcessName() == packageName) process = BrowserProcess(this) { WebViewEngine(this, it) }
    }
}
