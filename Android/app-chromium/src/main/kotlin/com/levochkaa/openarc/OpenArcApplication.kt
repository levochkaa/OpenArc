package com.levochkaa.openarc

import com.levochkaa.openarc.browser.BrowserProcess
import com.levochkaa.openarc.engine.chromium.ChromiumEngine
import org.chromium.chrome.browser.base.SplitCompatApplication.isBrowserProcess
import org.chromium.chrome.browser.base.SplitChromeApplication

class OpenArcApplication : SplitChromeApplication() {
    lateinit var process: BrowserProcess
        private set

    override fun onCreate() {
        super.onCreate()
        // Chromium's page and helper processes start this class too.
        if (isBrowserProcess()) process = BrowserProcess(this) { ChromiumEngine(this, it) }
    }
}
