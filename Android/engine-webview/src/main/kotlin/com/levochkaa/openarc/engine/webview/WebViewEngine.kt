package com.levochkaa.openarc.engine.webview

import android.app.Activity
import android.content.Context
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import androidx.webkit.WebViewCompat
import com.levochkaa.openarc.engine.AdaptiveDarkMode
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.EngineCapability
import com.levochkaa.openarc.engine.EngineDownloads
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.page.PageScripts
import com.levochkaa.openarc.engine.page.PageTexts

/**
 * The browser's engine on the system's WebView, to run the UI without Chromium in debug builds
 * (docs/android-engine-webview.md). [hasFakeExtensions] lists made-up extensions, so their screens have something to show.
 */
class WebViewEngine(
    context: Context,
    internal val texts: PageTexts,
    hasFakeExtensions: Boolean = false,
) : BrowserEngine {
    private val context = context.applicationContext
    private val sitePermissions = SitePermissions(this.context)
    private val pageEngines = mutableSetOf<WebViewPageEngine>()

    internal val scripts = PageScripts(this.context.assets)
    internal val blocker = WebViewBlocker()
    internal val privateProfile = PrivateProfile()
    internal var darkMode = AdaptiveDarkMode(false, emptySet())
        private set
    internal var allowsElementFullscreen = true
        private set
    internal val userAgents by lazy { UserAgents(WebSettings.getDefaultUserAgent(this.context)) }

    override val capabilities =
        if (hasFakeExtensions) setOf(EngineCapability.OVERSCROLL, EngineCapability.EXTENSIONS)
        else setOf(EngineCapability.OVERSCROLL)

    override val versionName: String
        get() = "Android WebView ${WebViewCompat.getCurrentWebViewPackage(context)?.versionName.orEmpty()}".trim()

    override val downloads: EngineDownloads = WebViewDownloads(this.context) { url, isPrivate ->
        listOfNotNull(
            "User-Agent" to userAgents.mobile,
            (if (isPrivate) privateProfile.cookies else CookieManager.getInstance()).getCookie(url)?.let { "Cookie" to it },
        ).toMap()
    }

    override val extensions: EngineExtensions? = if (hasFakeExtensions) FakeExtensions(this.context) else null

    init {
        WebView.setWebContentsDebuggingEnabled(true)
    }

    override fun createPageEngine(activity: Activity): PageEngine =
        WebViewPageEngine(this, activity).also { pageEngines += it }

    internal fun onShutdown(pageEngine: WebViewPageEngine) {
        pageEngines -= pageEngine
    }

    override fun setContentBlocking(rules: ContentBlockingRules) = blocker.setRules(rules)

    override fun setAdaptiveDarkMode(settings: AdaptiveDarkMode) {
        darkMode = settings
        pageEngines.forEach { it.applyDarkMode() }
    }

    override fun setElementFullscreenAllowed(allowed: Boolean) {
        allowsElementFullscreen = allowed
    }

    override fun clearWebsiteData(completion: () -> Unit) {
        GeolocationPermissions.getInstance().clearAll()
        WebStorage.getInstance().deleteAllData()
        pageEngines.forEach { it.clearCache() }
        CookieManager.getInstance().removeAllCookies { completion() }
    }

    override fun permissions(origin: String): Map<PagePermission, Boolean> = sitePermissions.of(origin)

    override fun setPermission(origin: String, permission: PagePermission, allowed: Boolean?) =
        sitePermissions.set(origin, permission, allowed)
}

/** A WebView names itself in the user agent, and sites give it other pages than Chrome. */
internal class UserAgents(default: String) {
    val mobile = default.replace("; wv", "").replace("Version/4.0 ", "").replace(Regex(" Build/[^;)]*"), "")
    val desktop = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) " +
        "Chrome/${Regex("""Chrome/(\d+)""").find(default)?.groupValues?.get(1) ?: "145"}.0.0.0 Safari/537.36"
}
