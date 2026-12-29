package com.levochkaa.openarc.data.privacy

import androidx.core.net.toUri
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.engine.AdaptiveDarkMode
import com.levochkaa.openarc.engine.BrowserEngine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/** What the person chose for a site by itself, `www.` or not: Adaptive Dark Mode and the bottom bar. */
class SiteChoices(settings: Settings, private val engine: BrowserEngine, private val scope: CoroutineScope) {
    /** Adaptive Dark Mode for all sites. */
    val darkMode = settings.flag("browser.adaptiveDarkMode.enabled", false)
    val darkModeExceptions = settings.texts("browser.adaptiveDarkMode.excludedHosts")

    /** Hosts whose bottom bar stays up while their pages scroll. */
    val expandedBars = settings.texts("BrowserMobileSiteSettings.keepsBarExpanded")

    /** Keeps the engine on the saved choices. Call it once, at launch. */
    fun start() {
        scope.launch {
            combine(darkMode.flow, darkModeExceptions.flow, ::AdaptiveDarkMode).collect(engine::setAdaptiveDarkMode)
        }
    }

    fun isDarkModeOn(url: String): Boolean = darkMode.value && host(url)?.let { it !in darkModeExceptions.value } == true

    /** Turned on for a site while it is off everywhere, it turns on everywhere. */
    fun setDarkMode(isOn: Boolean, url: String) {
        val host = host(url) ?: return
        if (isOn == isDarkModeOn(url)) return
        darkModeExceptions.value = if (isOn) darkModeExceptions.value - host else darkModeExceptions.value + host
        if (isOn) darkMode.value = true
    }

    /** Emits when a site's bar was told to stay or to go. */
    val bars: Flow<*> get() = expandedBars.flow

    fun collapsesBar(url: String): Boolean = host(url) !in expandedBars.value

    fun setCollapsesBar(collapses: Boolean, url: String) {
        val host = host(url) ?: return
        expandedBars.value = if (collapses) expandedBars.value - host else expandedBars.value + host
    }

    companion object {
        /** The site choices are kept under; null for what is no site. */
        fun host(url: String): String? = url.toUri().host?.lowercase()?.removePrefix("www.")?.ifEmpty { null }
    }
}
