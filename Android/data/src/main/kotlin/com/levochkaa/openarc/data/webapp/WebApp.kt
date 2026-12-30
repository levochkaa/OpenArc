package com.levochkaa.openarc.data.webapp

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import androidx.core.net.toUri
import com.levochkaa.openarc.data.profile.TabAddress
import com.levochkaa.openarc.engine.PageDisplay
import uniffi.openarc_core.CoreWebAppDisplayMode
import uniffi.openarc_core.CoreWebAppInstallMetadata
import uniffi.openarc_core.coreWebAppInstallMetadata
import uniffi.openarc_core.coreWebAppSameOrigin
import uniffi.openarc_core.coreWebAppStableIdentifier
import uniffi.openarc_core.coreWebAppSuggestedName

/**
 * A site on the Home Screen as an app of its own. The launcher's shortcut keeps all of it in its intent, so the browser
 * has no list of them that could tell something else than the Home Screen.
 */
data class WebApp(
    /** The same for the same app, whichever of its pages it was added from. */
    val id: String,
    val name: String,
    val startUrl: String,
    /** The addresses under this one are the app; at others its window says where the person is. */
    val scopeUrl: String,
    val display: PageDisplay,
    val themeColor: Int? = null,
    val backgroundColor: Int? = null,
) {
    /** Whether [url] is a page of the app. The empty page a window starts with is nobody else's. */
    fun contains(url: String): Boolean {
        if (url == "about:blank") return true
        val path = url.toUri().encodedPath.orEmpty().ifEmpty { "/" }
        return coreWebAppSameOrigin(url, scopeUrl) && path.startsWith(scopeUrl.toUri().encodedPath.orEmpty())
    }

    /** Opens the app's window, or shows the one it has: Android tells its tasks apart by the address. */
    fun intent(context: Context, page: String? = null): Intent = Intent(Intent.ACTION_VIEW, Uri.fromParts(SCHEME, id, null))
        .setClassName(context, ACTIVITY)
        .putExtra(NAME, name).putExtra(START, startUrl).putExtra(SCOPE, scopeUrl).putExtra(DISPLAY, display.name)
        .apply {
            page?.let { putExtra(PAGE, it) }
            themeColor?.let { putExtra(THEME, it) }
            backgroundColor?.let { putExtra(BACKGROUND, it) }
        }

    companion object {
        const val ACTIVITY = "com.levochkaa.openarc.WebAppActivity"
        private const val SCHEME = "openarc-app"
        private const val NAME = "name"
        private const val START = "start"
        private const val SCOPE = "scope"
        private const val DISPLAY = "display"
        private const val THEME = "theme"
        private const val BACKGROUND = "background"
        private const val PAGE = "page"

        fun from(intent: Intent): WebApp? {
            val app = WebApp(
                id = intent.data?.takeIf { it.scheme == SCHEME }?.schemeSpecificPart ?: return null,
                name = intent.getStringExtra(NAME) ?: return null,
                startUrl = intent.getStringExtra(START) ?: return null,
                scopeUrl = intent.getStringExtra(SCOPE) ?: return null,
                display = PageDisplay.entries.firstOrNull { it.name == intent.getStringExtra(DISPLAY) } ?: PageDisplay.STANDALONE,
                themeColor = intent.color(THEME),
                backgroundColor = intent.color(BACKGROUND),
            )
            return app.takeIf { TabAddress.isWeb(it.startUrl) }
        }

        /** The page to show in the app's window; the shortcut has none, and the app starts at its start. */
        fun page(intent: Intent): String? = intent.getStringExtra(PAGE)

        private fun Intent.color(name: String): Int? = if (hasExtra(name)) getIntExtra(name, 0) else null
    }
}

/** A page's site as an app that can be added. */
class WebAppOffer internal constructor(val app: WebApp, val iconUrl: String?) {
    companion object {
        /**
         * [payload] is what the engine read in the page at [url] ([com.levochkaa.openarc.engine.PageEngine.webApp]). Null
         * for a site that does not ask for a window of its own, and for one without HTTPS: that window has no address bar
         * to warn of it.
         */
        fun from(payload: String?, url: String, title: String): WebAppOffer? {
            if (payload == null || !isSecure(url)) return null
            val site = coreWebAppInstallMetadata(payload, url, null)
            if (site.manifestUrl == null) return null
            val display = when (site.displayMode) {
                null, CoreWebAppDisplayMode.BROWSER -> return null
                CoreWebAppDisplayMode.FULLSCREEN -> PageDisplay.FULLSCREEN
                // The system has Back, all that a minimal interface adds.
                else -> PageDisplay.STANDALONE
            }
            val app = WebApp(
                id = coreWebAppStableIdentifier(site.startUrl, "", site.applicationIdUrl) ?: return null,
                name = name(site, title, url),
                startUrl = site.startUrl,
                scopeUrl = site.scopeUrl,
                display = display,
                themeColor = color(site.themeColor),
                backgroundColor = color(site.backgroundColor),
            )
            return WebAppOffer(app, site.iconUrl)
        }

        /** The short name goes first: a launcher has room for about twelve letters. */
        private fun name(site: CoreWebAppInstallMetadata, title: String, url: String) =
            site.shortName ?: site.name ?: coreWebAppSuggestedName(title, url) ?: url.toUri().host.orEmpty()

        private fun isSecure(url: String): Boolean {
            val uri = url.toUri()
            val host = uri.host.orEmpty().lowercase()
            return uri.scheme.equals("https", ignoreCase = true) ||
                host == "localhost" || host.endsWith(".localhost") || host == "127.0.0.1"
        }

        /** An opaque CSS color in the forms manifests use: hexadecimal and names. */
        internal fun color(text: String?): Int? {
            val value = text?.trim()?.lowercase()?.ifEmpty { null } ?: return null
            val digits = value.removePrefix("#")
            val hex = when {
                digits == value -> return try {
                    Color.parseColor(value).takeIf { Color.alpha(it) == 255 }
                } catch (_: IllegalArgumentException) {
                    null
                }
                digits.length == 3 || digits.length == 4 -> digits.map { "$it$it" }.joinToString("")
                else -> digits
            }
            if (hex.length != 6 && !(hex.length == 8 && hex.endsWith("ff"))) return null
            return hex.take(6).toIntOrNull(16)?.or(0xFF shl 24)
        }
    }
}
