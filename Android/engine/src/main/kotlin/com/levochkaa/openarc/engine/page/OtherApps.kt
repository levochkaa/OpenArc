package com.levochkaa.openarc.engine.page

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.net.Uri
import android.os.Build
import androidx.core.net.toUri

/** Which of a page's addresses go to other apps, and how: `tel:` or `intent://`, and web links an app claims. */
class OtherApps(private val context: Context, private val texts: PageTexts) {
    private val packages get() = context.packageManager

    /**
     * Whether the address opens without a question: a tap on a call, mail or message link, our own sign-in's return, or the
     * way back to [client], the app that opened the page's window.
     */
    fun opensWithoutAsking(url: String, isUserAction: Boolean, client: String? = null): Boolean {
        if (isUserAction && scheme(url) in TAP_OPENS) return true
        val app = intent(url)?.let(::resolve)?.activityInfo?.packageName ?: return false
        return app == client || app == context.packageName && scheme(url) != INTENT
    }

    /** Whether the address can be read at all and leads out of the browser. */
    fun isValid(url: String): Boolean = intent(url) != null

    /** Names the app when the system tells which one it is. */
    fun question(url: String): String {
        val name = intent(url)?.let(::resolve)?.takeUnless { it.activityInfo.packageName == "android" }?.loadLabel(packages)
        return if (name.isNullOrBlank()) texts.openInAnotherApp() else texts.openInApp(name.toString())
    }

    /** False when no app takes the address. */
    fun open(url: String): Boolean = intent(url)?.let(::start) == true

    /** The web page to load when no app takes the address, if it brings one. */
    fun fallback(url: String): String? {
        val intent = intent(url) ?: return null
        return listOf(intent.getStringExtra("browser_fallback_url"), intent.dataString).firstOrNull { it != null && isWeb(it) }
    }

    /** The page behind an address that needs no other app: a web link in an `intent:`, or one whose app is not here. */
    fun webPage(url: String): String? {
        val intent = intent(url) ?: return null
        val isPlainLink = intent.`package` == null && intent.dataString?.let(::isWeb) == true
        val hasNoApp = intent.action == Intent.ACTION_VIEW && resolve(intent) == null
        return if (isPlainLink || hasNoApp) fallback(url) else null
    }

    /** Opens a web address in the one app that claims its site. False when a browser would get it, or a list to choose from. */
    fun openWebLink(url: String): Boolean {
        val intent = view(url)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            intent.addFlags(Intent.FLAG_ACTIVITY_REQUIRE_NON_BROWSER or Intent.FLAG_ACTIVITY_REQUIRE_DEFAULT)
        } else {
            if (claimant(intent) == null) return false
        }
        return start(intent)
    }

    /** The name of the app [openWebLink] opens the address in, or null. */
    fun webLinkApp(url: String): String? = claimant(view(url))?.loadLabel(packages)?.toString()?.ifBlank { null }

    /** Whether one app claims both web addresses. */
    fun isSameApp(url: String, other: String): Boolean {
        val app = claimant(view(url))?.activityInfo?.packageName ?: return false
        return app == claimant(view(other))?.activityInfo?.packageName
    }

    /** The one app that takes a web address, unless it is a browser or the system's list to choose from. */
    private fun claimant(intent: Intent): ResolveInfo? {
        val app = resolve(intent) ?: return null
        fun takes(intent: Intent, flags: Int) =
            packages.queryIntentActivities(intent, flags).any { it.activityInfo.packageName == app.activityInfo.packageName }
        // The list is no app that takes the address, and a browser takes any host.
        return app.takeIf { takes(intent, PackageManager.MATCH_DEFAULT_ONLY) && !takes(view("https:"), PackageManager.MATCH_ALL) }
    }

    private fun start(intent: Intent): Boolean = try {
        context.startActivity(intent)
        true
    } catch (_: ActivityNotFoundException) {
        false
    } catch (_: SecurityException) {
        false
    }

    private fun resolve(intent: Intent): ResolveInfo? = packages.resolveActivity(intent, PackageManager.MATCH_DEFAULT_ONLY)

    private fun view(url: String) =
        Intent(Intent.ACTION_VIEW, url.toUri()).addCategory(Intent.CATEGORY_BROWSABLE).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    /**
     * A page may name an app, never one of its private parts: only what the app opened to the web counts. Null for an
     * address that is broken, leads to this phone's files or back into the browser.
     */
    private fun intent(url: String): Intent? {
        if (scheme(url) != INTENT) return view(url)
        val intent = try {
            Intent.parseUri(url, Intent.URI_INTENT_SCHEME)
        } catch (_: Exception) {
            // Not only the exception it declares: a number that is none in an extra or the flags throws its own.
            return null
        }
        if (intent.scheme?.lowercase() in LOCAL || intent.`package` == context.packageName) return null
        return intent.apply {
            categories?.toList()?.forEach(::removeCategory)
            addCategory(Intent.CATEGORY_BROWSABLE)
            component = null
            selector = null
            clipData = null
            flags = Intent.FLAG_ACTIVITY_NEW_TASK
        }
    }

    companion object {
        private const val INTENT = "intent"
        private val TAP_OPENS = setOf("tel", "mailto", "sms", "smsto")
        private val LOCAL = setOf("file", "content", "javascript", "data")

        /** Schemes the engine loads itself or refuses outright. */
        private val BROWSER = setOf(
            "http", "https", "about", "data", "blob", "file", "javascript", "ftp", "ws", "wss", "view-source", "content",
        )

        fun scheme(url: String): String = url.substringBefore(':', "").lowercase()

        fun matches(url: String): Boolean = scheme(url).let { it.isNotEmpty() && it !in BROWSER }

        private fun isWeb(url: String) = scheme(url).let { it == "https" || it == "http" }

        /**
         * Whether a web link may leave for the app that claims it: a tap or another app's link, with the redirects after
         * it ([LinkChain]), that leads to another site. Links within a site, typed addresses and pages that go by
         * themselves stay in the tab.
         */
        fun mayLeave(url: String, pageUrl: String?, isUserAction: Boolean, isMainFrame: Boolean): Boolean {
            if (!isUserAction || !isMainFrame || scheme(url) != "https") return false
            val host = host(url) ?: return false
            return host != pageUrl?.let(::host)
        }

        private fun host(url: String): String? = Uri.parse(url).host?.lowercase()?.ifEmpty { null }
    }
}
