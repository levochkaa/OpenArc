package com.levochkaa.openarc.data.privacy

import android.content.Context
import android.content.res.Resources
import androidx.core.content.edit
import androidx.core.net.toUri
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import uniffi.openarc_core.CoreContentBlockingSettings
import uniffi.openarc_core.coreContentBlockingBlocksAnnoyances
import uniffi.openarc_core.coreContentBlockingBlocksPopups
import uniffi.openarc_core.coreContentBlockingKinds
import uniffi.openarc_core.coreContentBlockingRemoveAllowedSite
import uniffi.openarc_core.coreContentBlockingSetAnnoyancesAllowed
import uniffi.openarc_core.coreContentBlockingSetKindAllowed
import uniffi.openarc_core.coreContentBlockingSetPopupsAllowed
import uniffi.openarc_core.coreContentBlockingSettingsRead
import uniffi.openarc_core.coreContentBlockingSettingsWrite

data class PrivacyState(
    /** The main lists' switches for all sites. */
    val blocked: Set<Kind>,
    /** Sites by host without `www.`, each with its subdomains, and what they let through. */
    val exceptions: Map<String, Set<Kind>>,
    val extras: Set<ExtraList>,
    val loading: Set<ExtraList> = emptySet(),
    val failed: Set<ExtraList> = emptySet(),
    /** The lists of [blocked] download now. */
    val isChecking: Boolean = false,
    /** The latest download of a list in use; null while the app's own copies are. */
    val updatedAt: Long? = null,
) {
    val isUpdating: Boolean get() = isChecking || loading.isNotEmpty()

    val canUpdate: Boolean get() = !isUpdating && (blocked.isNotEmpty() || extras.isNotEmpty())
}

/**
 * What the browser blocks: the lists, their downloads and the sites left alone, handed to the engine on every change.
 * One per process, on the main thread. Like the iOS app it renews lists only while the app runs.
 */
class Privacy internal constructor(
    private val settings: Settings,
    private val engine: BrowserEngine,
    private val scope: CoroutineScope,
    private val files: ListFiles,
    private val languages: () -> List<String>,
    private val now: () -> Long,
) {
    constructor(context: Context, settings: Settings, engine: BrowserEngine, scope: CoroutineScope) : this(
        settings, engine, scope,
        ListFiles(
            context.applicationContext,
            OkHttpClient.Builder().callTimeout(60, TimeUnit.SECONDS).followSslRedirects(false).build(),
        ),
        languages = {
            val locales = Resources.getSystem().configuration.locales
            List(locales.size()) { locales[it].toLanguageTag() }
        },
        now = System::currentTimeMillis,
    )

    private var core = settings.preferences.getString(KEY, null)
        ?.let { coreContentBlockingSettingsRead(it.toByteArray()) }
        ?: CoreContentBlockingSettings(true, true, true, emptyList(), emptyList())
    private val current = MutableStateFlow(
        PrivacyState(
            blocked = core.kinds, exceptions = core.exceptions,
            extras = ExtraList.entries.filterTo(mutableSetOf()) { settings.preferences.getBoolean(it.settingKey, it.isDefault) },
        ),
    )
    val state: StateFlow<PrivacyState> = current.asStateFlow()

    private val downloads = mutableMapOf<ExtraList, Job>()
    private var handover: Job? = null
    @Volatile private var adultHosts: HostSet? = null
    private var isStarted = false

    /** Ends once the adult sites on this device are read, or there are none to wait for. */
    private val knowsHosts = CompletableDeferred<Unit>()

    /** Hands the saved choices to the engine and keeps the lists fresh. Call it once, at launch. */
    fun start() {
        if (isStarted) return
        isStarted = true
        engine.setPrivateSites(::opensPrivately)
        scope.launch { settings.httpsOnly.flow.collect(engine::setHttpsOnly) }
        scope.launch { settings.hidesDevice.flow.collect(engine::setDeviceHidden) }
        scope.launch {
            val allowed = current.map { state -> state.exceptions.filterValues { Kind.POPUPS in it }.keys.toSet() }
            combine(settings.blockPopups.flow, allowed, ::Pair).distinctUntilChanged()
                .collect { (isOn, sites) -> engine.setPopupsBlocked(isOn, sites) }
        }
        apply()
        current.value.extras.forEach { load(it, force = false) }
        if (ExtraList.ADULT !in current.value.extras) knowsHosts.complete(Unit)
        scope.launch {
            // The first check waits until the launch has settled.
            delay(60_000)
            while (true) {
                check(force = false)
                // Without a connection at launch a list has nothing to block with yet.
                current.value.failed.forEach { load(it, force = false) }
                delay(60 * 60 * 1000)
            }
        }
    }

    fun setBlocks(kind: Kind, isOn: Boolean) = when (kind) {
        Kind.ADS -> change(core.copy(blocksAds = isOn))
        Kind.TRACKERS -> change(core.copy(blocksTrackers = isOn))
        Kind.COOKIE_BANNERS -> change(core.copy(blocksCookieBanners = isOn))
        Kind.ANNOYANCES -> setExtra(ExtraList.ANNOYANCES, isOn)
        Kind.POPUPS -> settings.blockPopups.value = isOn
    }

    /** Whether [kind] is blocked on sites without an exception. */
    fun blocks(kind: Kind): Boolean = when (kind) {
        Kind.ANNOYANCES -> ExtraList.ANNOYANCES in current.value.extras
        Kind.POPUPS -> settings.blockPopups.value
        else -> kind in current.value.blocked
    }

    /** Whether [kind] is blocked on this page: on for all sites and not let through on its own. */
    fun blocks(kind: Kind, url: String): Boolean = blocks(kind) && when (kind) {
        Kind.ANNOYANCES -> coreContentBlockingBlocksAnnoyances(core, url)
        Kind.POPUPS -> coreContentBlockingBlocksPopups(core, url)
        else -> kind.core in coreContentBlockingKinds(core, url)
    }

    fun setBlocks(kind: Kind, isOn: Boolean, url: String) {
        change(
            when (kind) {
                Kind.ANNOYANCES -> coreContentBlockingSetAnnoyancesAllowed(core, !isOn, url)
                Kind.POPUPS -> coreContentBlockingSetPopupsAllowed(core, !isOn, url)
                else -> coreContentBlockingSetKindAllowed(core, !isOn, checkNotNull(kind.core), url)
            },
        )
    }

    /** Blocks everything on the site again. */
    fun removeException(site: String) = change(coreContentBlockingRemoveAllowedSite(core, site))

    private fun change(new: CoreContentBlockingSettings) {
        if (new == core) return
        core = new
        settings.preferences.edit { putString(KEY, String(coreContentBlockingSettingsWrite(new))) }
        current.update { it.copy(blocked = new.kinds, exceptions = new.exceptions) }
        apply()
    }

    fun setExtra(list: ExtraList, isOn: Boolean) {
        settings.preferences.edit { putBoolean(list.settingKey, isOn) }
        current.update { it.copy(extras = if (isOn) it.extras + list else it.extras - list, failed = it.failed - list) }
        if (isOn) return load(list, force = false)
        downloads.remove(list)?.cancel()
        current.update { it.copy(loading = it.loading - list) }
        if (list == ExtraList.ADULT) adultHosts = null
        apply()
    }

    /** Downloads every list in use again. */
    fun updateNow() {
        if (!current.value.canUpdate) return
        current.value.extras.forEach { load(it, force = true) }
        if (current.value.blocked.isNotEmpty()) scope.launch { check(force = true) }
    }

    /** Before the first address of a launch: [opensPrivately] knows no site until then. A download is not waited for. */
    suspend fun awaitPrivateSites() = knowsHosts.await()

    /** Whether a page of this address belongs in a private tab. */
    fun opensPrivately(url: String): Boolean {
        val hosts = adultHosts ?: return false
        return url.toUri().host?.let(hosts::covers) == true
    }

    private fun load(list: ExtraList, force: Boolean) {
        if (downloads[list]?.isActive == true) return
        current.update { it.copy(loading = it.loading + list) }
        downloads[list] = scope.launch {
            val preferences = settings.preferences
            val hasCopy = withContext(Dispatchers.IO) { hasCopy(list) }
            if (list == ExtraList.ADULT) knowsHosts.complete(Unit)
            if (hasCopy) apply()
            val age = now() - preferences.getLong(list.dateKey, 0)
            var isLoaded = hasCopy && !force && age in 0 until EXTRA_PERIOD
            if (!isLoaded) {
                isLoaded = withContext(Dispatchers.IO) {
                    try {
                        files.download(list)
                        hasCopy(list)
                    } catch (_: IOException) {
                        false
                    }
                }
                if (isLoaded) preferences.edit { putLong(list.dateKey, now()) }
            }
            current.update {
                it.copy(loading = it.loading - list, failed = if (isLoaded) it.failed - list else it.failed + list)
            }
            apply()
        }
    }

    /** Reads the adult sites on the way: they stay in memory while their switch is on. */
    private fun hasCopy(list: ExtraList): Boolean {
        if (list != ExtraList.ADULT) return files.has(list)
        val hosts = files.adultHosts() ?: return false
        adultHosts = hosts
        return true
    }

    private suspend fun check(force: Boolean) {
        val lists = lists()
        if (current.value.isChecking || lists.isEmpty()) return
        current.update { it.copy(isChecking = true) }
        try {
            withContext(Dispatchers.IO) { lists.forEach { files.update(it, now(), force) } }
        } finally {
            current.update { it.copy(isChecking = false) }
        }
        apply()
    }

    private fun lists() = MainList.of(core.kinds, languages())

    /** Gives the engine the lists in use, a moment later: their files are read off the main thread. */
    private fun apply() {
        if (!isStarted) return
        handover?.cancel()
        handover = scope.launch {
            val main = lists()
            val extras = current.value.extras - ExtraList.ADULT
            val (rules, updatedAt) = withContext(Dispatchers.IO) {
                rules(main.mapNotNull(files::current) + extras.mapNotNull(files::current)) to
                    main.mapNotNull { files.metadata(it).downloadedAt }.maxOrNull()
            }
            current.update { it.copy(updatedAt = updatedAt) }
            engine.setContentBlocking(rules)
        }
    }

    private fun rules(lists: List<ContentBlockingRules.FilterList>) = ContentBlockingRules(
        lists = lists,
        allowedSites = core.allowedSites.toSet(),
        allowedSitesByKind = Kind.entries.associateWith { kind ->
            core.allowedSitesByKind.filter { it.kind == kind.key }.flatMap { it.sites }.toSet()
        }.filterValues { it.isNotEmpty() },
    )

    private companion object {
        const val KEY = "browser.settings.contentBlocking"
        const val EXTRA_PERIOD = 24 * 60 * 60 * 1000L

        val CoreContentBlockingSettings.kinds: Set<Kind>
            get() = buildSet {
                if (blocksAds) add(Kind.ADS)
                if (blocksTrackers) add(Kind.TRACKERS)
                if (blocksCookieBanners) add(Kind.COOKIE_BANNERS)
            }

        val CoreContentBlockingSettings.exceptions: Map<String, Set<Kind>>
            get() = buildMap<String, Set<Kind>> {
                allowedSites.forEach { put(it, Kind.entries.toSet()) }
                for (kind in Kind.entries) {
                    allowedSitesByKind.filter { it.kind == kind.key }.flatMap { it.sites }.forEach { put(it, get(it).orEmpty() + kind) }
                }
            }.toSortedMap()
    }
}
