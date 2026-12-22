package com.levochkaa.openarc.engine.webview

import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.page.BlockerRules
import uniffi.openarc_core.CoreContentBlocker

/** The core's blocker for WebView: it refuses requests and hides elements in the main document. */
internal class WebViewBlocker {
    private val rules by lazy { BlockerRules(CoreContentBlocker()) }

    fun setRules(rules: ContentBlockingRules) = this.rules.setRules(rules)

    /** An empty answer for a blocked request, null for one that may load. Called on WebView's own threads, which can wait. */
    fun response(request: WebResourceRequest, documentUrl: String?): WebResourceResponse? {
        if (request.isForMainFrame || documentUrl == null) return null
        rules.awaitRules()
        if (!rules.isOn) return null
        val source = request.requestHeaders["Referer"] ?: documentUrl
        if (!rules.blocker.shouldBlock(request.url.toString(), source, documentUrl, requestKind(request))) return null
        return WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), null)
    }

    /** Calls [run] on the main thread: at once, or when the rules are in place. */
    fun hidingScript(url: String, run: (String) -> Unit) = rules.hidingScript(url, url, true, run)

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
