package com.levochkaa.openarc.engine.webview

import android.os.Handler
import android.os.Looper
import android.util.Log
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import java.io.File
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import uniffi.openarc_core.CoreAllowedSites
import uniffi.openarc_core.CoreContentBlocker
import uniffi.openarc_core.CoreContentBlockingSettings
import uniffi.openarc_core.CoreFilterEngine
import uniffi.openarc_core.CoreFilterListKind

/** The core's blocker for WebView: it refuses requests and hides elements in the main document. */
internal class WebViewBlocker {
    private val blocker by lazy { CoreContentBlocker() }
    private val loader = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    /** The versions of the lists each kind was built from. Read and written on [loader]. */
    private val built = HashMap<Kind, List<String>>()

    /** Nothing asks the core before there are rules. */
    @Volatile private var isOn = false

    /** Open once the rules set last are in place: a page opened right after them must not load its ads. */
    @Volatile private var ready = CountDownLatch(0)

    fun setRules(rules: ContentBlockingRules) {
        val latch = CountDownLatch(1)
        ready = latch
        loader.execute {
            try {
                install(rules)
            } finally {
                latch.countDown()
            }
        }
    }

    private fun install(rules: ContentBlockingRules) {
        for (kind in Kind.entries) {
            val lists = rules.lists.filter { it.kind == kind }
            val versions = lists.map { "${it.id} ${it.version}" }
            if (built[kind].orEmpty() == versions) continue
            built[kind] = versions
            val text = lists.joinToString("\n") { list ->
                try {
                    File(list.path).readText()
                } catch (error: IOException) {
                    Log.w("OpenArc", "Filter list ${list.id} is not readable", error)
                    ""
                }
            }
            blocker.install(kind.core, if (lists.isEmpty()) null else CoreFilterEngine.fromText(text))
        }
        fun blocks(kind: Kind) = rules.lists.any { it.kind == kind }
        blocker.update(
            CoreContentBlockingSettings(
                blocksAds = blocks(Kind.ADS),
                blocksTrackers = blocks(Kind.TRACKERS),
                blocksCookieBanners = blocks(Kind.COOKIE_BANNERS),
                allowedSites = rules.allowedSites.toList(),
                allowedSitesByKind = rules.allowedSitesByKind.map { (kind, sites) ->
                    CoreAllowedSites(kind.settingsName, sites.toList())
                },
            ),
        )
        isOn = rules.lists.isNotEmpty()
    }

    /** An empty answer for a blocked request, null for one that may load. Called on WebView's own threads, which can wait. */
    fun response(request: WebResourceRequest, documentUrl: String?): WebResourceResponse? {
        if (request.isForMainFrame || documentUrl == null) return null
        ready.await()
        if (!isOn) return null
        val source = request.requestHeaders["Referer"] ?: documentUrl
        if (!blocker.shouldBlock(request.url.toString(), source, documentUrl, requestKind(request))) return null
        return WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), null)
    }

    /** Calls [run] on the main thread: at once, or when the rules are in place. */
    fun hidingScript(url: String, run: (String) -> Unit) {
        fun answer() {
            if (isOn) blocker.hidingScript(url, url, true)?.let(run)
        }
        if (ready.count == 0L) answer() else loader.execute { main.post(::answer) }
    }

    private val Kind.core
        get() = when (this) {
            Kind.ADS -> CoreFilterListKind.ADS
            Kind.TRACKERS -> CoreFilterListKind.TRACKERS
            Kind.COOKIE_BANNERS -> CoreFilterListKind.COOKIE_BANNERS
        }

    private val Kind.settingsName
        get() = when (this) {
            Kind.ADS -> "ads"
            Kind.TRACKERS -> "trackers"
            Kind.COOKIE_BANNERS -> "cookieBanners"
        }

    internal companion object {
        // The core's bits for a request's kind (`content_blocking::filters::types`).
        const val SCRIPT = 1 shl 0
        const val IMAGE = 1 shl 1
        const val STYLESHEET = 1 shl 2
        const val FETCH = 1 shl 4
        const val FRAME = 1 shl 5
        const val MEDIA = 1 shl 7
        const val FONT = 1 shl 8

        private val EXTENSIONS = mapOf(
            SCRIPT to setOf("js", "mjs"),
            IMAGE to setOf("png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "ico"),
            STYLESHEET to setOf("css"),
            MEDIA to setOf("mp4", "webm", "m4a", "mp3", "m3u8", "ts"),
            FONT to setOf("woff", "woff2", "ttf", "otf"),
        )

        /** WebView does not say what a request is for, so its Accept header and the address's ending tell. */
        fun requestKind(request: WebResourceRequest): UShort {
            val accept = request.requestHeaders.entries.firstOrNull { it.key.equals("Accept", ignoreCase = true) }?.value.orEmpty()
            val extension = request.url.lastPathSegment.orEmpty().substringAfterLast('.', "").lowercase()
            val kind = when {
                accept.startsWith("text/css") -> STYLESHEET
                accept.startsWith("image/") -> IMAGE
                accept.startsWith("text/html") -> FRAME
                else -> EXTENSIONS.entries.firstOrNull { extension in it.value }?.key
                    ?: if ("/js" in request.url.path.orEmpty()) SCRIPT else FETCH
            }
            return kind.toUShort()
        }
    }
}
