package com.levochkaa.openarc.engine.webview

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import androidx.core.net.toUri
import com.levochkaa.openarc.engine.page.PageTexts
import java.net.URISyntaxException

/** Addresses no page can show, such as `tel:` or `intent://`: they go to the app that registered them. */
internal class OtherApps(private val activity: Activity, private val texts: PageTexts) {
    /** Whether the address opens without a question: a tap on a call, mail or message link. */
    fun opensWithoutAsking(url: String, isUserAction: Boolean) = isUserAction && scheme(url) in TAP_OPENS

    /** Names the app when the system tells which one it is. */
    fun question(url: String): String {
        val manager = activity.packageManager
        val name = intent(url)?.let { manager.resolveActivity(it, 0) }
            ?.takeUnless { it.activityInfo.packageName == "android" }?.loadLabel(manager)
        return if (name.isNullOrBlank()) texts.openInAnotherApp else texts.openInApp(name.toString())
    }

    /** The web address to load when no app took this one, if the page gave one. */
    fun open(url: String): String? {
        val intent = intent(url) ?: return null
        try {
            activity.startActivity(intent)
            return null
        } catch (_: ActivityNotFoundException) {
        } catch (_: SecurityException) {
        }
        return intent.getStringExtra("browser_fallback_url")?.takeIf { scheme(it) == "https" || scheme(it) == "http" }
    }

    /** A page may name an app, never one of its private parts. */
    private fun intent(url: String): Intent? {
        val intent = try {
            if (scheme(url) == "intent") Intent.parseUri(url, Intent.URI_INTENT_SCHEME) else Intent(Intent.ACTION_VIEW, url.toUri())
        } catch (_: URISyntaxException) {
            return null
        }
        return intent.apply {
            addCategory(Intent.CATEGORY_BROWSABLE)
            component = null
            selector = null
            flags = Intent.FLAG_ACTIVITY_NEW_TASK
        }
    }

    companion object {
        private val TAP_OPENS = setOf("tel", "mailto", "sms", "smsto")

        /** Schemes the engine loads itself or refuses outright. */
        private val BROWSER = setOf(
            "http", "https", "about", "data", "blob", "file", "javascript", "ftp", "ws", "wss", "view-source", "content",
        )

        fun scheme(url: String): String = url.substringBefore(':', "").lowercase()

        fun matches(url: String): Boolean = scheme(url).let { it.isNotEmpty() && it !in BROWSER }
    }
}
