package com.levochkaa.openarc

import android.content.Context
import com.levochkaa.openarc.browser.BrowserProcess
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.engine.chromium.ChromiumEngine
import com.levochkaa.openarc.engine.chromium.ChromiumLanguage
import org.chromium.chrome.browser.base.SplitCompatApplication.isBrowserProcess
import org.chromium.chrome.browser.base.SplitChromeApplication

class OpenArcApplication : SplitChromeApplication() {
    lateinit var process: BrowserProcess
        private set

    override fun attachBaseContext(base: Context) {
        if (isBrowserProcess()) ChromiumLanguage.set(base, Settings(base).appLanguage.value)
        super.attachBaseContext(base)
    }

    override fun onCreate() {
        super.onCreate()
        // Chromium's page and helper processes start this class too.
        if (isBrowserProcess()) process = BrowserProcess(this) { ChromiumEngine(this, it) }
    }
}
