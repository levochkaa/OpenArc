package com.levochkaa.openarc.engine.webview

import android.annotation.SuppressLint
import android.webkit.CookieManager
import android.webkit.WebView
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature

/**
 * The WebView profile all private pages share. Its files stay on the disk until the last private page closes, or until
 * the next start when the app was killed before that. A WebView without profiles gives private pages the others' data.
 */
@SuppressLint("RequiresFeature") // `profiles` is null without it.
internal class PrivateProfile {
    private val profiles by lazy {
        if (WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) ProfileStore.getInstance() else null
    }
    private var pageCount = 0
    private var hasDeletedLast = false

    /** Downloads read it on their own threads, where WebView refuses to look a profile up. */
    @Volatile private var ownCookies: CookieManager? = null

    val cookies: CookieManager get() = ownCookies ?: CookieManager.getInstance()

    /** Called before anything else happens to the page's WebView. */
    fun open(webView: WebView) {
        pageCount++
        val profiles = profiles ?: return
        if (!hasDeletedLast) {
            hasDeletedLast = true
            profiles.deleteProfile(NAME)
        }
        ownCookies = profiles.getOrCreateProfile(NAME).cookieManager
        WebViewCompat.setProfile(webView, NAME)
    }

    fun close() {
        if (--pageCount > 0) return
        // A profile in use cannot be deleted before the process ends.
        profiles?.getProfile(NAME)?.run {
            cookieManager.removeAllCookies(null)
            webStorage.deleteAllData()
            geolocationPermissions.clearAll()
        }
    }

    private companion object {
        const val NAME = "openarc-private"
    }
}
