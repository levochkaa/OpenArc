package com.levochkaa.openarc.ui.system

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.core.net.toUri

/**
 * Android gives a website's passkeys only to browsers Google has on its list, and the account's page needs them: signing
 * in with an iPhone is one. So another browser shows that page over the app, in a tab of its own that returns here.
 */
internal object SignInBrowser {
    private const val SERVICE = "android.support.customtabs.action.CustomTabsService"

    /** An empty session is what makes a link a tab over the app. */
    private const val SESSION = "android.support.customtabs.extra.SESSION"

    /** The ones on Google's list, the most used first. */
    private val known = listOf(
        "com.android.chrome", "com.sec.android.app.sbrowser", "com.microsoft.emmx", "com.brave.browser", "com.vivaldi.browser",
        "com.opera.browser", "org.mozilla.firefox", "com.duckduckgo.mobile.android",
    )

    /** False when no such browser is here, and the page has to open in the app. */
    fun open(context: Context, url: String): Boolean {
        val packages = context.packageManager
        val installed = packages.queryIntentServices(Intent(SERVICE), 0).mapTo(HashSet()) { it.serviceInfo.packageName }
        val browser = known.firstOrNull(installed::contains) ?: return false
        val intent = Intent(Intent.ACTION_VIEW, url.toUri()).setPackage(browser)
            // In a task of its own: coming back by the app's icon clears what stands over the window in the app's.
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            .putExtras(Bundle().apply { putBinder(SESSION, null) })
        return try {
            context.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }
}
