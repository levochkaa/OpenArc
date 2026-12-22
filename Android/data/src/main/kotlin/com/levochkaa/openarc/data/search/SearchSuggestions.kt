package com.levochkaa.openarc.data.search

import androidx.core.content.edit
import com.levochkaa.openarc.data.SearchCandidate
import com.levochkaa.openarc.data.Settings
import uniffi.openarc_core.CoreSearchRowKind
import uniffi.openarc_core.CoreSearchTab
import uniffi.openarc_core.CoreSiteSearch
import uniffi.openarc_core.coreMobileSearchPanel
import uniffi.openarc_core.coreSiteSearchUrl

/** What the search panel lists for a query. */
data class SearchSuggestions(
    val rows: List<Row>,
    /** The host the typed text completes to, such as "apple.com" for "app". */
    val completion: String? = null,
) {
    data class Row(
        val kind: Kind,
        val title: String,
        val subtitle: String?,
        /** The page whose icon the row shows. */
        val iconPage: String?,
    )

    sealed interface Kind {
        /** Opens an address in a tab. */
        data class Address(val url: String) : Kind

        data class Search(val query: String) : Kind

        /** Shows a page the browser has: `Workspace.openSearchCandidate`. */
        data class Page(val id: String) : Kind

        /** Searches one site. */
        data class Site(val url: String, val site: CoreSiteSearch) : Kind

        /** Goes on to search [site] alone. */
        data class Offer(val site: CoreSiteSearch) : Kind
    }

    companion object {
        /**
         * The rows for [query], ranked by the core: the site it completes to, a web search, up to three pages when the
         * engine suggests something, then [searches]. Without a query, the latest pages.
         */
        fun rank(
            query: String, pages: List<SearchCandidate>, searches: List<String> = emptyList(), limit: Int = 8,
        ): SearchSuggestions {
            val tabs = pages.map { CoreSearchTab(it.id, it.title, it.url, it.location) }
            val panel = coreMobileSearchPanel(query, tabs, searches, limit.coerceAtLeast(0).toUInt())
            val rows = panel.rows.map { row ->
                val kind = when (val kind = row.kind) {
                    is CoreSearchRowKind.Address -> Kind.Address(kind.urlString)
                    is CoreSearchRowKind.Search -> Kind.Search(kind.query)
                    is CoreSearchRowKind.Tab -> Kind.Page(kind.tabId)
                }
                Row(kind, row.title, row.subtitle, row.iconPage)
            }
            return SearchSuggestions(rows, panel.completion)
        }

        /** The one row while the panel searches [site]; none for an empty query. */
        fun inSite(site: CoreSiteSearch, query: String): SearchSuggestions {
            val text = query.trim()
            val url = if (text.isEmpty()) null else coreSiteSearchUrl(site.urlTemplate, text)
            return SearchSuggestions(listOfNotNull(url?.let { Row(Kind.Site(it, site), text, site.name, it) }))
        }
    }
}

/** Pages the person took out of the suggestions; they stay out, completion included. */
class RemovedSuggestions(private val settings: Settings) {
    /** Whether [url] was removed. */
    operator fun contains(url: String): Boolean = url in urls()

    /** Keeps [url] out of the suggestions from now on. */
    fun remove(url: String) {
        settings.preferences.edit { putString(KEY, (urls() - url + url).takeLast(LIMIT).joinToString("\n")) }
    }

    /** Read each time: the panel removes what the workspace lists. */
    private fun urls() = settings.preferences.getString(KEY, null).orEmpty().split('\n').filter { it.isNotEmpty() }

    private companion object {
        const val KEY = "BrowserMobileRemovedSuggestions"
        const val LIMIT = 500
    }
}
