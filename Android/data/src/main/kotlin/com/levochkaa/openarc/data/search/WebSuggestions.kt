package com.levochkaa.openarc.data.search

import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import okhttp3.OkHttpClient
import okhttp3.Request
import uniffi.openarc_core.coreSearchSuggestions
import uniffi.openarc_core.coreSearchSuggestionsUrl

/**
 * What people search for that starts with the typed text. Only Google is asked, and a newer query cancels the one on its
 * way. The caller keeps private queries out. Main thread only.
 */
class WebSuggestions(
    private val scope: CoroutineScope,
    private val client: OkHttpClient = OkHttpClient.Builder().callTimeout(10, TimeUnit.SECONDS).build(),
    private val address: (String) -> String? = ::coreSearchSuggestionsUrl,
    private val onChange: () -> Unit,
) {
    private var query = ""
    private var found = emptyList<String>()
    private var job: Job? = null

    /** The suggestions for [query], if they answer it. */
    fun of(query: String): List<String> = if (this.query.equals(query, ignoreCase = true)) found else emptyList()

    /** Asks shortly, unless another keystroke comes first; null and blank text stop asking. */
    fun request(text: String?) {
        job?.cancel()
        job = null
        val query = text.orEmpty().trim()
        val url = if (query.isEmpty()) null else address(query)
        if (url == null) {
            if (found.isEmpty()) return
            this.query = ""
            found = emptyList()
            return onChange()
        }
        job = scope.launch {
            delay(DELAY)
            val answer = try {
                runInterruptible(Dispatchers.IO) {
                    client.newCall(Request.Builder().url(url).build()).execute().use { response ->
                        if (response.isSuccessful) coreSearchSuggestions(response.body.bytes()) else null
                    }
                }
            } catch (_: IOException) {
                null
            } ?: return@launch
            this@WebSuggestions.query = query
            found = answer.take(LIMIT)
            onChange()
        }
    }

    private companion object {
        const val DELAY = 80L
        const val LIMIT = 8
    }
}
