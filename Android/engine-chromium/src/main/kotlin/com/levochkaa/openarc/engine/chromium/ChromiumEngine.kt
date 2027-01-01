package com.levochkaa.openarc.engine.chromium

import com.levochkaa.openarc.bridge.ContentBlockingBridge
import com.levochkaa.openarc.bridge.PageBridge
import android.app.Activity
import android.content.Context
import android.os.Handler
import android.os.Looper
import com.levochkaa.openarc.core.RequestFilter
import com.levochkaa.openarc.engine.AdaptiveDarkMode
import com.levochkaa.openarc.engine.AppLinks
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.EngineCapability
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.WebsiteData
import com.levochkaa.openarc.engine.WebsiteDataKind
import com.levochkaa.openarc.engine.page.BlockerRules
import com.levochkaa.openarc.engine.page.PageScripts
import com.levochkaa.openarc.engine.page.PageTexts
import org.chromium.base.Callback
import org.chromium.chrome.browser.ServiceTabLauncher
import org.chromium.chrome.browser.browsing_data.BrowsingDataBridge
import org.chromium.chrome.browser.browsing_data.BrowsingDataType
import org.chromium.chrome.browser.browsing_data.TimePeriod
import org.chromium.chrome.browser.night_mode.WebContentsDarkModeController
import org.chromium.chrome.browser.pdf.PdfUtils
import org.chromium.chrome.browser.preferences.Pref
import org.chromium.chrome.browser.profiles.Profile
import org.chromium.chrome.browser.profiles.ProfileManager
import org.chromium.chrome.browser.site_settings.ChromeSiteSettingsDelegate
import org.chromium.chrome.browser.ssl.HttpsFirstModeBridge
import org.chromium.chrome.browser.ssl.HttpsFirstModeSetting
import org.chromium.components.browser_ui.site_settings.SiteSettingsDelegate
import org.chromium.components.browser_ui.site_settings.Website
import org.chromium.components.browser_ui.site_settings.WebsitePermissionsFetcher
import org.chromium.components.browser_ui.site_settings.WebsitePreferenceBridge
import org.chromium.components.content_settings.ContentSetting
import org.chromium.components.content_settings.ContentSettingsType
import org.chromium.components.user_prefs.UserPrefs
import org.chromium.components.webauthn.cred_man.CredManHelper
import org.chromium.url.GURL
import uniffi.openarc_core.coreWebExtensionChromiumVersion

/**
 * The browser's own Chromium (docs/android-engine.md). Its native side starts with the first window; settings made
 * before that wait in [whenStarted]. A window is a [ChromiumActivity], which owns its pages.
 */
class ChromiumEngine(context: Context, internal val texts: PageTexts) : BrowserEngine {
    internal val context: Context = context.applicationContext
    internal val pageEngines = LinkedHashSet<ChromiumPageEngine>()
    internal val sleepingPages = SleepingPages(this.context) { pageEngines.flatMap { it.livePages } }
    internal val scripts = PageScripts(this.context.assets)
    internal val rules by lazy { BlockerRules(RequestFilter.blocker) }
    internal var appLinks = AppLinks.OPEN_APP
        private set
    internal var opensPrivately: (String) -> Boolean = { false }
        private set

    private var profile: Profile? = null
    private var waiting: MutableList<(Profile) -> Unit>? = ArrayList()
    private var darkMode = AdaptiveDarkMode(false, emptySet())

    override val capabilities = EngineCapability.entries.toSet()

    /** From the core: what Chromium's own `VersionInfo` calls the product's version is the app's. */
    override val versionName get() = "Chromium ${coreWebExtensionChromiumVersion()}"

    override val downloads = ChromiumDownloads(this)

    override val extensions = ChromiumExtensions(this)

    init {
        PdfUtils.setOldSystemViewer(PdfViewer)
    }

    /** The regular profile, once the native side runs. */
    internal fun onStarted(profile: Profile) {
        if (this.profile != null) return
        this.profile = profile
        UserPrefs.get(profile).let { prefs -> CHROME_OFFERS.forEach { prefs.setBoolean(it, false) } }
        ContentBlockingBridge.setFilter(RequestFilter.address())
        PageQuestionHosts.install(this)
        CredManHelper.sRefusalListener = Callback { contents -> pageEngines.forEach { it.onPasskeyRefused(contents) } }
        waiting?.also { waiting = null }?.forEach { it(profile) }
    }

    /** What sites asked to open and no page has taken yet: Chromium's number of the request, by address. */
    private val requests = HashMap<String, Int>()

    override fun setSiteOpener(open: (url: String, isOwn: Boolean) -> Unit) {
        ServiceTabLauncher.sOpener = ServiceTabLauncher.Opener { request, url, isOwn ->
            requests.put(url, request)?.let(::refuse)
            // A window that never comes must not leave the site waiting, nor name a later page of the same address.
            Handler(Looper.getMainLooper()).postDelayed({ if (requests.remove(url, request)) refuse(request) }, REQUEST_TIME)
            open(url, isOwn)
        }
    }

    private fun refuse(request: Int) = ServiceTabLauncher.onWebContentsForRequestAvailable(request, null)

    /** The request the page at [url] answers, once. */
    internal fun takeRequest(url: String): Int? = requests.remove(url)

    internal fun whenStarted(run: (Profile) -> Unit) {
        profile?.let(run) ?: waiting?.add(run)
    }

    /** Private pages of all windows share cookies, storage and cache, which end with the last page and the last transfer. */
    internal fun dropPrivateData() {
        if (pageEngines.any { it.hasPrivatePages } || downloads.hasPrivate) return
        profile?.getPrimaryOtrProfile(false)?.takeIf { !it.shutdownStarted() }?.let(ProfileManager::destroyWhenAppropriate)
    }

    override fun createPageEngine(activity: Activity): PageEngine = (activity as ChromiumActivity).pages

    override fun setContentBlocking(rules: ContentBlockingRules) = this.rules.setRules(rules)

    override fun setAdaptiveDarkMode(settings: AdaptiveDarkMode) {
        val removed = darkMode.exceptions - settings.exceptions
        darkMode = settings
        whenStarted { profile ->
            WebContentsDarkModeController.setGlobalUserSettings(profile, settings.isOn)
            for (host in removed) setDarkMode(profile, host, ContentSetting.DEFAULT)
            for (host in settings.exceptions) setDarkMode(profile, host, ContentSetting.BLOCK)
            pageEngines.forEach { it.onPreferencesChanged() }
        }
    }

    /** For the host and its `www.`, by HTTP and HTTPS and on any port. */
    private fun setDarkMode(profile: Profile, host: String, setting: Int) {
        for (pattern in listOf(host, "www.$host")) {
            WebsitePreferenceBridge.setContentSettingCustomScope(
                profile, ContentSettingsType.AUTO_DARK_WEB_CONTENT, pattern, "", setting,
            )
        }
    }

    internal var isHttpsOnly = false
        private set

    override fun setHttpsOnly(isOn: Boolean) {
        isHttpsOnly = isOn
        whenStarted { profile ->
            HttpsFirstModeBridge(profile)
                .updatePrefs(if (isOn) HttpsFirstModeSetting.ENABLED_FULL else HttpsFirstModeSetting.DISABLED)
        }
    }

    override fun setDeviceHidden(isHidden: Boolean) = whenStarted { PageBridge.setDeviceHidden(isHidden) }

    override fun setSmoothScrolling(isOn: Boolean) = whenStarted { PageBridge.setSmoothScrolling(isOn) }

    /** One choice for all windows: Chromium keeps it in the profile. */
    internal var isDesktopByDefault = false
        private set

    internal fun setDesktopSitesByDefault(isDefault: Boolean) {
        isDesktopByDefault = isDefault
        whenStarted { WebsitePreferenceBridge.setContentSettingEnabled(it, ContentSettingsType.REQUEST_DESKTOP_SITE, isDefault) }
    }

    private var popupSites = emptySet<String>()

    override fun setPopupsBlocked(isOn: Boolean, allowedSites: Set<String>) {
        val removed = popupSites - allowedSites
        popupSites = allowedSites
        whenStarted { profile ->
            WebsitePreferenceBridge.setContentSettingEnabled(profile, ContentSettingsType.POPUPS, !isOn)
            for (site in removed) setPopups(profile, site, ContentSetting.DEFAULT)
            for (site in allowedSites) setPopups(profile, site, ContentSetting.ALLOW)
        }
    }

    /** For the site and its subdomains. */
    private fun setPopups(profile: Profile, site: String, setting: Int) =
        WebsitePreferenceBridge.setContentSettingCustomScope(profile, ContentSettingsType.POPUPS, "[*.]$site", "", setting)

    override fun setAppLinks(choice: AppLinks) {
        appLinks = choice
    }

    override fun setPrivateSites(matches: (url: String) -> Boolean) {
        opensPrivately = matches
    }

    // Website data

    override fun clearWebsiteData(completion: () -> Unit) =
        clearWebsiteData(setOf(WebsiteDataKind.SITE_DATA, WebsiteDataKind.CACHE), completion)

    override fun clearWebsiteData(kinds: Set<WebsiteDataKind>, completion: () -> Unit) = whenStarted { profile ->
        val types = kinds.map { kind ->
            when (kind) {
                WebsiteDataKind.HISTORY -> BrowsingDataType.HISTORY
                WebsiteDataKind.CACHE -> BrowsingDataType.CACHE
                WebsiteDataKind.SITE_DATA -> BrowsingDataType.SITE_DATA
            }
        }
        if (WebsiteDataKind.HISTORY in kinds) pageEngines.forEach { it.clearHistory() }
        BrowsingDataBridge.getForProfile(profile).clearBrowsingData(completion, types.toIntArray(), TimePeriod.ALL_TIME)
    }

    override fun websiteData(completion: (List<WebsiteData>) -> Unit) = fetchWebsites { _, sites ->
        val byHost = LinkedHashMap<String, MutableSet<WebsiteData.Kind>>()
        for (site in sites) {
            if (EXTENSION_ID.matches(site.address.host)) continue
            val kinds = byHost.getOrPut(site.address.host) { LinkedHashSet() }
            if ((site.cookiesInfo?.count ?: 0) > 0) kinds += WebsiteData.Kind.COOKIES
            if (site.localStorageInfo != null) kinds += WebsiteData.Kind.LOCAL_STORAGE
            if (site.storageInfo.isNotEmpty()) kinds += WebsiteData.Kind.INDEXED_DB
        }
        completion(byHost.filterValues { it.isNotEmpty() }.map { (host, kinds) -> WebsiteData(host, kinds) })
    }

    override fun removeWebsiteData(host: String, completion: () -> Unit) = fetchWebsites { delegate, sites ->
        val matching = sites.filter { it.address.host == host || it.address.host.endsWith(".$host") }
        var left = matching.size
        if (left == 0) completion()
        for (site in matching) site.clearAllStoredData(delegate) { if (--left == 0) completion() }
    }

    private fun fetchWebsites(run: (SiteSettingsDelegate, Collection<Website>) -> Unit) = whenStarted { profile ->
        val delegate = ChromeSiteSettingsDelegate(context, profile)
        WebsitePermissionsFetcher(delegate).fetchAllPreferences { run(delegate, it) }
    }

    // Permissions. Chromium asks and remembers itself; the browser shows and changes what it remembers.

    override fun permissions(origin: String): Map<PagePermission, Boolean> {
        val profile = profile ?: return emptyMap()
        val url = GURL(origin)
        if (!url.isValid) return emptyMap()
        val remembered = LinkedHashMap<PagePermission, Boolean>()
        for ((permission, type) in PERMISSIONS) {
            if (WebsitePreferenceBridge.isContentSettingGlobal(profile, type, url, url)) continue
            when (WebsitePreferenceBridge.getContentSetting(profile, type, url, url)) {
                ContentSetting.ALLOW -> remembered[permission] = true
                ContentSetting.BLOCK -> remembered[permission] = false
            }
        }
        return remembered
    }

    override fun setPermission(origin: String, permission: PagePermission, allowed: Boolean?) = whenStarted { profile ->
        val url = GURL(origin)
        val setting = when (allowed) {
            true -> ContentSetting.ALLOW
            false -> ContentSetting.BLOCK
            null -> ContentSetting.DEFAULT
        }
        if (url.isValid) {
            WebsitePreferenceBridge.setContentSettingDefaultScope(profile, PERMISSIONS.getValue(permission), url, url, setting)
        }
    }

    private companion object {
        /** A window that opens cold has shown its page by then. */
        const val REQUEST_TIME = 30_000L

        /** Extensions keep data in the store of the websites, under their ids. */
        val EXTENSION_ID = Regex("[a-p]{32}")

        val PERMISSIONS = mapOf(
            PagePermission.CAMERA to ContentSettingsType.MEDIASTREAM_CAMERA,
            PagePermission.MICROPHONE to ContentSettingsType.MEDIASTREAM_MIC,
            PagePermission.LOCATION to ContentSettingsType.GEOLOCATION,
            PagePermission.NOTIFICATIONS to ContentSettingsType.NOTIFICATIONS,
            PagePermission.PROTECTED_MEDIA to ContentSettingsType.PROTECTED_MEDIA_IDENTIFIER,
            PagePermission.MIDI to ContentSettingsType.MIDI_SYSEX,
            PagePermission.CLIPBOARD to ContentSettingsType.CLIPBOARD_READ_WRITE,
            PagePermission.SENSORS to ContentSettingsType.SENSORS,
        )

        /**
         * What Chrome offers by itself, partly through Google's servers. OpenArc translates on the device, and the
         * system's autofill service keeps sign-ins, addresses and cards.
         */
        val CHROME_OFFERS = listOf(
            Pref.OFFER_TRANSLATE_ENABLED,
            Pref.CREDENTIALS_ENABLE_SERVICE,
            Pref.CREDENTIALS_ENABLE_AUTOSIGNIN,
            Pref.AUTOFILL_PROFILE_ENABLED,
            Pref.AUTOFILL_CREDIT_CARD_ENABLED,
            Pref.SEARCH_SUGGEST_ENABLED,
        )
    }
}
