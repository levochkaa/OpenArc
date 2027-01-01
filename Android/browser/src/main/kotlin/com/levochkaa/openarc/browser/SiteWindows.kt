package com.levochkaa.openarc.browser

import android.content.Context
import android.content.Intent
import androidx.core.net.toUri
import com.levochkaa.openarc.ui.system.HomeScreen

/** Leads an address to the window it belongs in, from anywhere in the process. */
internal class SiteWindows(private val context: Context) {
    /** [isOwn]: a site asks for a page of its own, which its app on the Home Screen shows. Anything else is a tab. */
    fun open(url: String, isOwn: Boolean) {
        val app = (if (isOwn) HomeScreen.app(context, url) else null) ?: return openTab(url)
        context.startActivity(app.intent(context, url).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    fun openTab(url: String) {
        val intent = Intent(Intent.ACTION_VIEW, url.toUri()).setPackage(context.packageName).setClassName(context, BROWSER)
        context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private companion object {
        const val BROWSER = "com.levochkaa.openarc.MainActivity"
    }
}
