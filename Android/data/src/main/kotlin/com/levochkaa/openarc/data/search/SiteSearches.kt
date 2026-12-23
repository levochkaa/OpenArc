package com.levochkaa.openarc.data.search

import com.levochkaa.openarc.data.Settings
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import uniffi.openarc_core.CoreSiteSearch
import uniffi.openarc_core.coreSiteSearchDefaults
import uniffi.openarc_core.coreSiteSearchIsUsable
import uniffi.openarc_core.coreSiteSearchMatch
import uniffi.openarc_core.coreSiteSearchNormalizedKeyword
import uniffi.openarc_core.coreSiteSearchUrl
import uniffi.openarc_core.coreSiteSearchesRead
import uniffi.openarc_core.coreSiteSearchesWrite
import java.text.Collator

/** Searches of single sites by a shortcut: the built-in ones and the person's own, which sync. One per process. */
class SiteSearches(settings: Settings) {
    private val saved = settings.text("BrowserMobileSettings.customSiteSearches", "")
    private val stored = read(saved.value)
    private val sites = MutableStateFlow(stored.orEmpty())

    /**
     * False when the saved list cannot be read. It then stays as it is: an empty one in its place would take the
     * account's sites off every device.
     */
    val isReadable: Boolean get() = stored != null

    /** On by default; the switch for the whole feature is this one turned around. */
    val isDisabled = settings.flag("BrowserMobileSettings.siteSearchDisabled", false)

    /** Shortcuts of the built-in sites the person removed. */
    val hidden = settings.texts("BrowserMobileSettings.hiddenSites")

    /** The person's own sites, in their order. */
    val custom: StateFlow<List<CoreSiteSearch>> = sites.asStateFlow()

    /** Replaces the person's sites, from the settings or from sync. */
    fun store(sites: List<CoreSiteSearch>) {
        if (!isReadable) return
        saved.value = coreSiteSearchesWrite(sites).decodeToString()
        this.sites.value = sites
    }

    /** Adds a site, or replaces the one with its id, which must be a UUID. */
    fun save(site: CoreSiteSearch) = store(custom.value.filter { it.id != site.id } + site)

    /** Removes one of the person's sites. */
    fun remove(site: CoreSiteSearch) = store(custom.value.filter { it.id != site.id })

    /** The built-in sites by name, without hidden ones and those a custom site replaces. */
    fun builtIns(): List<CoreSiteSearch> {
        val shortcuts = custom.value.mapTo(HashSet()) { coreSiteSearchNormalizedKeyword(it.keyword) }
        val templates = custom.value.mapTo(HashSet()) { it.urlTemplate }
        return catalog
            .filter { it.keyword !in hidden.value && it.keyword !in shortcuts && it.urlTemplate !in templates }
            .sortedWith(compareBy(Collator.getInstance()) { it.name })
    }

    /** Every site a typed shortcut can choose; empty when the feature is off. */
    fun enabled(): List<CoreSiteSearch> = if (isDisabled.value) emptyList() else custom.value + builtIns()

    /** The site [text] names by its shortcut, or by the first two or more letters of its name. */
    fun match(text: String): CoreSiteSearch? {
        val sites = enabled()
        coreSiteSearchMatch(text, sites)?.let { return sites[it.toInt()] }
        val prefix = coreSiteSearchNormalizedKeyword(text)
        return if (prefix.length < 2) null else sites.firstOrNull { it.name.lowercase().startsWith(prefix) }
    }

    /** Whether the form may save this shortcut and address. */
    fun isUsable(keyword: String, urlTemplate: String): Boolean = coreSiteSearchIsUsable(keyword, urlTemplate)

    /** The site's results for [query]. */
    fun url(site: CoreSiteSearch, query: String): String? = coreSiteSearchUrl(site.urlTemplate, query)

    companion object {
        /** Every built-in site, hidden ones too. */
        val catalog: List<CoreSiteSearch> by lazy { coreSiteSearchDefaults() }

        private fun read(text: String): List<CoreSiteSearch>? =
            if (text.isEmpty()) emptyList() else coreSiteSearchesRead(text.toByteArray())
    }
}
