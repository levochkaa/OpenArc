package com.levochkaa.openarc.browser

import android.app.SearchManager
import android.content.Intent
import android.net.Uri
import android.os.BadParcelableException
import com.levochkaa.openarc.data.downloads.DownloadService
import com.levochkaa.openarc.data.workspace.AppLink

/** What an intent asks of the browser. Any app can send one, so nothing in it is trusted. */
internal sealed interface AppRequest {
    /** [isForBrowser]: the sender asked for this browser by name, not for whatever opens the address. */
    class Link(val url: String, val isForBrowser: Boolean) : AppRequest

    /** Another app's file to show in a tab. */
    class File(val uri: Uri, val type: String?) : AppRequest

    /** An address or words to search for. */
    class Search(val text: String) : AppRequest

    class Action(val link: AppLink) : AppRequest

    /** The server's web sign-in came back. */
    class SignIn(val callback: String) : AppRequest

    data object Downloads : AppRequest

    companion object {
        private val link = Regex("""https?://\S+""", RegexOption.IGNORE_CASE)

        /** An extra of a class this app does not have fails when any of them is read. */
        fun from(intent: Intent): AppRequest? = try {
            read(intent)
        } catch (_: BadParcelableException) {
            null
        }

        private fun read(intent: Intent): AppRequest? = when (intent.action) {
            Intent.ACTION_VIEW -> view(intent)
            Intent.ACTION_WEB_SEARCH -> search(intent.getStringExtra(SearchManager.QUERY))
            Intent.ACTION_SEND -> search(shared(intent.getStringExtra(Intent.EXTRA_TEXT)))
            Intent.ACTION_PROCESS_TEXT -> search(intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString())
            else -> if (intent.getBooleanExtra(DownloadService.SHOWS_DOWNLOADS, false)) Downloads else null
        }

        private fun view(intent: Intent): AppRequest? {
            val uri = intent.data ?: return null
            return when (uri.scheme?.lowercase()) {
                "http", "https" -> Link(uri.toString(), isForBrowser = intent.`package` != null)
                "content" -> File(uri, intent.type)
                "openarc-auth" -> SignIn(uri.toString())
                else -> AppLink.from(uri)?.let(::Action)
            }
        }

        private fun search(text: String?): AppRequest? = text?.trim()?.takeIf { it.isNotEmpty() }?.let(::Search)

        /** Apps share a page as its title and address in one text. */
        internal fun shared(text: String?): String? = text?.let { link.find(it)?.value ?: it }
    }
}
