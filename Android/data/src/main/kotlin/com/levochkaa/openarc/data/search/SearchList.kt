package com.levochkaa.openarc.data.search

import com.levochkaa.openarc.data.SearchCandidate
import uniffi.openarc_core.CoreSiteSearch

/** The panel's list: [SearchSuggestions] with the site the text names in front and an assistant beside the web search. */
class SearchList private constructor(
    val rows: List<SearchSuggestions.Row>,
    /** The site its first row chooses. */
    val offered: CoreSiteSearch?,
    /** Whom the web search's row can ask in place of the engine. Go and the list's wheel never pick it by themselves. */
    val assistant: AiSearch?,
    val completion: String?,
) {
    /** The typed text's own web search, which carries [assistant]. */
    val searchIndex: Int get() = if (offered == null) 0 else 1

    companion object {
        val EMPTY = SearchList(emptyList(), null, null, null)

        fun of(
            query: String,
            pages: List<SearchCandidate>,
            searches: List<String> = emptyList(),
            ai: AiSearch = AiSearch.OFF,
            offer: CoreSiteSearch? = null,
            /** The site already chosen: its search is the only row. */
            scope: CoreSiteSearch? = null,
        ): SearchList {
            if (scope != null) return SearchList(SearchSuggestions.inSite(scope, query).rows, null, null, null)
            val ranked = SearchSuggestions.rank(query, pages, searches)
            val assistant = ai.takeIf { it != AiSearch.OFF && ranked.rows.firstOrNull()?.kind is SearchSuggestions.Kind.Search }
            val first = offer?.let { SearchSuggestions.Row(SearchSuggestions.Kind.Offer(it), it.name, null, null) }
            return SearchList(listOfNotNull(first) + ranked.rows, offer, assistant, ranked.completion)
        }
    }
}
