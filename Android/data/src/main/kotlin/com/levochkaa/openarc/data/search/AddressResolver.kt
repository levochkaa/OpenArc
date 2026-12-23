package com.levochkaa.openarc.data.search

import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.profile.TabAddress
import uniffi.openarc_core.CoreNavigationKind
import uniffi.openarc_core.CoreSearchEngine
import uniffi.openarc_core.coreResolveNavigation
import uniffi.openarc_core.coreSearchUrl

/** A web search engine; [id] is what the settings keep, and [title] a string resource. */
enum class SearchEngine(val id: String, val title: Int, val core: CoreSearchEngine) {
    GOOGLE("google", R.string.oa_browser_settings_search_engine_google, CoreSearchEngine.GOOGLE),
    BING("microsoftBing", R.string.oa_browser_settings_search_engine_microsoft_bing, CoreSearchEngine.MICROSOFT_BING),
    YAHOO("yahoo", R.string.oa_browser_settings_search_engine_yahoo, CoreSearchEngine.YAHOO),
    DUCK_DUCK_GO("duckDuckGo", R.string.oa_browser_settings_search_engine_duckduckgo, CoreSearchEngine.DUCK_DUCK_GO),
    ECOSIA("ecosia", R.string.oa_browser_settings_search_engine_ecosia, CoreSearchEngine.ECOSIA),
    BRAVE("brave", R.string.oa_browser_settings_search_engine_brave, CoreSearchEngine.BRAVE),
    QWANT("qwant", R.string.oa_browser_settings_search_engine_qwant, CoreSearchEngine.QWANT),
    YANDEX("yandex", R.string.oa_browser_settings_search_engine_yandex, CoreSearchEngine.YANDEX),
    BAIDU("baidu", R.string.oa_browser_settings_search_engine_baidu, CoreSearchEngine.BAIDU);

    /** The address of this engine's results for [query]. */
    fun url(query: String): String = coreSearchUrl(core, query)

    companion object {
        /** The engine the person chose; Google when the setting names none. */
        fun current(settings: Settings): SearchEngine =
            entries.firstOrNull { it.id == settings.searchEngine.value } ?: GOOGLE
    }
}

/** What typed text opens: an address, or a search for [text]. */
data class ResolvedInput(val url: String, val text: String, val isSearch: Boolean)

/** Turns typed text into the page to open, by the core's rules. */
class AddressResolver(private val settings: Settings) {
    /** The address or web search [input] stands for; null when this browser cannot open it. */
    fun resolve(input: String): ResolvedInput? {
        val found = coreResolveNavigation(input, SearchEngine.current(settings).core) ?: return null
        if (!TabAddress.isLoadable(found.resolvedUrl)) return null
        return ResolvedInput(found.resolvedUrl, found.displayText, found.kind == CoreNavigationKind.SEARCH)
    }
}
