package com.levochkaa.openarc.engine.page

import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.PageText
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import uniffi.openarc_core.coreWebAppManifestScript

/** Runs a script in the page's main document and answers with its value as JSON; null when the page is gone. */
fun interface PageEvaluator {
    fun evaluate(pageId: String, script: String, onResult: (String?) -> Unit)
}

/**
 * Reader mode, translation, page text, icons and colors for any engine that can run a script in a page. What a page
 * reports or a call changes arrives in [onChange] as a change to the page's state.
 */
class PageTools(
    private val scripts: PageScripts,
    private val evaluator: PageEvaluator,
    private val onChange: (pageId: String, change: PageState.() -> PageState) -> Unit,
) {
    /** Waits for a message; null when none will come. */
    private class Request(val pageId: String, val completion: (JSONObject?) -> Unit)

    /** Counts a page's documents, so an answer from the last one is dropped. */
    private val documents = HashMap<String, Int>()
    private val requests = HashMap<Int, Request>()
    private var lastRequest = 0

    /**
     * A new document replaced the page's last one. The same page loaded again keeps the color of its pinned header
     * until its script reports, so the bar above does not flash.
     */
    fun onDocument(pageId: String, isSameAddress: Boolean) {
        documents[pageId] = (documents[pageId] ?: 0) + 1
        dropRequests(pageId)
        onChange(pageId) {
            copy(
                topColor = topColor.takeIf { isSameAddress }, bottomColor = bottomColor.takeIf { isSameAddress },
                edgeColor = null, endsInFrame = false,
                canRead = false, isReading = false, isTranslated = false, isPlayingAudio = false,
            )
        }
        install(pageId)
    }

    /** The document finished loading. */
    fun onLoaded(pageId: String) {
        install(pageId)
        call(pageId, "tools.isReaderable()") { result -> onChange(pageId) { copy(canRead = result == "true") } }
    }

    fun onClosed(pageId: String) {
        documents.remove(pageId)
        dropRequests(pageId)
    }

    /** A message the scripts posted on [PageScripts.CHANNEL]. The page can write there too, so anything may come. */
    fun onMessage(pageId: String, message: String) {
        val body = try {
            JSONObject(message)
        } catch (_: JSONException) {
            return
        }
        if (body.opt("reader") == false) onReading(pageId, false)
        if (body.has("topColor")) onChange(pageId) { copy(topColor = color(body.opt("topColor"))) }
        if (body.has("bottomColor")) onChange(pageId) { copy(bottomColor = color(body.opt("bottomColor"))) }
        if (body.has("endsInFrame")) onChange(pageId) { copy(endsInFrame = body.optBoolean("endsInFrame")) }
        if (body.has("edgeColor")) onChange(pageId) { copy(edgeColor = color(body.opt("edgeColor"))) }
        if (body.has("backgroundColor")) {
            onChange(pageId) {
                copy(
                    themeColor = color(body.opt("themeColor")), backgroundColor = color(body.opt("backgroundColor")),
                    forbidsZoom = body.optBoolean("forbidsZoom"),
                )
            }
        }
        if (body.has("leavesPinch")) onChange(pageId) { copy(leavesPinch = body.optBoolean("leavesPinch")) }
        if (body.has("playing")) onChange(pageId) { copy(isPlayingAudio = body.optBoolean("playing")) }
        if (body.has("request")) requests.remove(body.optInt("request"))?.completion?.invoke(body)
    }

    /** [normalPageTitle] is the button that brings the page back, [host] the site named under the title. */
    fun setReading(pageId: String, isReading: Boolean, normalPageTitle: String, host: String) {
        val action = if (isReading) {
            val site = JSONObject.quote(host.removePrefix("www."))
            "tools.enterReader(${JSONObject.quote(normalPageTitle)}, $site, '100%')"
        } else {
            "tools.exitReader(), false"
        }
        call(pageId, "tools.restoreText(), $action") { result ->
            onReading(pageId, result == "true")
        }
    }

    private fun onReading(pageId: String, isReading: Boolean) {
        onChange(pageId) { copy(isReading = isReading, isTranslated = false) }
        call(pageId, "tools.refreshTopColor()") {}
    }

    fun pageText(pageId: String, completion: (PageText?) -> Unit) {
        call(pageId, "tools.collectText()", onDropped = { completion(null) }) { result ->
            val page = result?.let(::JSONObject)
            val texts = page?.optJSONArray("texts")?.strings().orEmpty()
            completion(if (texts.all { it.isEmpty() }) null else PageText(texts, page?.optString("lang").orEmpty()))
        }
    }

    fun applyTranslation(pageId: String, start: Int, texts: List<String>) {
        call(pageId, "tools.applyText($start, ${JSONArray(texts)})") {}
        onChange(pageId) { copy(isTranslated = true) }
    }

    fun restoreOriginalText(pageId: String) {
        call(pageId, "tools.restoreText()") {}
        onChange(pageId) { copy(isTranslated = false) }
    }

    fun readableText(pageId: String, limit: Int, completion: (String?) -> Unit) {
        call(pageId, PageScripts.readableText(limit), onDropped = { completion(null) }) { result ->
            // A bare JSON string: an array around it lets the parser read it.
            completion(result?.let { JSONArray("[$it]").optString(0) }?.takeIf { it.isNotBlank() })
        }
    }

    /** The declared icons as [href, rel, sizes, type] rows, which the core ranks (`coreFaviconRankedUrls`). */
    fun icons(pageId: String, completion: (List<List<String>>) -> Unit) {
        request(pageId, PageScripts::icons) { body ->
            val rows = body?.optJSONArray("icons") ?: JSONArray()
            completion(List(rows.length()) { row -> rows.optJSONArray(row)?.strings().orEmpty() }.filter { it.size == 4 })
        }
    }

    /** What the core reads an app out of (`coreWebAppInstallMetadata`). The page's manifest may take some seconds. */
    fun webApp(pageId: String, completion: (String?) -> Unit) {
        val script = coreWebAppManifestScript()
        request(pageId, { PageScripts.webApp(it, script) }) { body -> completion(body?.optString("webApp")?.ifEmpty { null }) }
    }

    /** Runs a script that answers later, with a message that carries the request's number. */
    private fun request(pageId: String, script: (Int) -> String, completion: (JSONObject?) -> Unit) {
        val request = ++lastRequest
        requests[request] = Request(pageId, completion)
        call(pageId, script(request), onDropped = {}) { result ->
            // Without the tools there is no channel to send the message on.
            if (result == null) requests.remove(request)?.completion?.invoke(null)
        }
    }

    /** Not `eval`: a page's Content Security Policy may forbid it. */
    private fun install(pageId: String) {
        val script = "(function (run) { if (document.readyState !== 'loading') run(); else " +
            "document.addEventListener('DOMContentLoaded', run, { once: true }); })(${scripts.document})"
        evaluator.evaluate(pageId, script) {}
    }

    private fun call(
        pageId: String,
        expression: String,
        onDropped: () -> Unit = {},
        onResult: (String?) -> Unit,
    ) {
        val document = documents[pageId]
        val script = "(function (tools) { return tools ? ($expression) : null; })(window.__openArcPageTools)"
        evaluator.evaluate(pageId, script) { result ->
            if (documents[pageId] == document) onResult(result?.takeIf { it != "null" }) else onDropped()
        }
    }

    private fun dropRequests(pageId: String) {
        val dropped = requests.filterValues { it.pageId == pageId }
        requests.keys -= dropped.keys
        dropped.values.forEach { it.completion(null) }
    }

    private fun color(value: Any?): Int? {
        val parts = (value as? JSONArray)?.takeIf { it.length() == 3 } ?: return null
        return (0..2).fold(0xFF) { color, index -> (color shl 8) or parts.optInt(index).coerceIn(0, 255) }
    }

    private fun JSONArray.strings(): List<String> = List(length()) { optString(it) }
}
