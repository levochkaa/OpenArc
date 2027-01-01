package com.levochkaa.openarc.browser

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.BadParcelableException
import androidx.browser.customtabs.CustomTabsIntent

/** A web link another app sends: for a window over that app (a Custom Tab), or for a tab of the browser. */
internal class LinkRequest(val url: String, val isOverApp: Boolean, val client: String?) {
    /** Starts from the activity the link came to. The window goes into that one's task, so closing it leads back to the app. */
    fun intent(context: Context): Intent {
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
        if (!isOverApp) return intent.setClassName(context, BROWSER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        // An app that waits for a result gets it when the window closes, not now.
        return intent.setClassName(context, WINDOW).putExtra(CLIENT, client).addFlags(Intent.FLAG_ACTIVITY_FORWARD_RESULT)
    }

    companion object {
        private const val BROWSER = "com.levochkaa.openarc.MainActivity"
        private const val WINDOW = "com.levochkaa.openarc.LinkActivity"
        private const val CLIENT = "client"
        private val WEB = setOf("http", "https")

        /** [referrer] is the system's word for who sent the [intent]; null for one without a web address. */
        fun from(intent: Intent, referrer: Uri?): LinkRequest? {
            val url = intent.dataString?.takeIf { intent.scheme?.lowercase() in WEB } ?: return null
            return LinkRequest(url, isForWindow(intent), referrer?.takeIf { it.scheme == "android-app" }?.host)
        }

        /** An extra of a class this app does not have fails when any of them is read. */
        private fun isForWindow(intent: Intent) = try {
            intent.hasExtra(CustomTabsIntent.EXTRA_SESSION) && !CustomTabsIntent.shouldAlwaysUseBrowserUI(intent)
        } catch (_: BadParcelableException) {
            false
        }

        /** The app [intent], one of [LinkRequest.intent]'s, came from. */
        fun client(intent: Intent): String? = intent.getStringExtra(CLIENT)
    }
}
