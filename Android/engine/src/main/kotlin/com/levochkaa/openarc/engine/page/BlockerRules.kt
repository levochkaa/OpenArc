package com.levochkaa.openarc.engine.page

import android.os.Handler
import android.os.Looper
import android.util.Log
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import java.io.File
import java.io.IOException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.Executors
import uniffi.openarc_core.CoreAllowedSites
import uniffi.openarc_core.CoreContentBlocker
import uniffi.openarc_core.CoreContentBlockingSettings
import uniffi.openarc_core.CoreFilterEngine
import uniffi.openarc_core.CoreFilterListKind

/** Keeps the core's [blocker] at the browser's rules, which take a moment to parse. */
class BlockerRules(val blocker: CoreContentBlocker) {
    private val loader = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    /** The versions of the lists each kind was built from. Read and written on [loader]. */
    private val built = HashMap<Kind, List<String>>()

    /** Nothing asks the core before there are rules. */
    @Volatile var isOn = false
        private set

    /** Done once the rules set last are in place: a page opened before that must not load its ads. */
    @Volatile private var ready = CompletableFuture<Unit>()
    private var isSet = false

    fun setRules(rules: ContentBlockingRules) {
        if (isSet) ready = CompletableFuture()
        isSet = true
        val done = ready
        loader.execute {
            try {
                install(rules)
            } finally {
                done.complete(Unit)
            }
        }
    }

    private fun install(rules: ContentBlockingRules) {
        // Before the lists: one that is in place already blocks, on the sites let through too.
        fun blocks(kind: Kind) = rules.lists.any { it.kind == kind }
        blocker.update(
            CoreContentBlockingSettings(
                blocksAds = blocks(Kind.ADS),
                blocksTrackers = blocks(Kind.TRACKERS),
                blocksCookieBanners = blocks(Kind.COOKIE_BANNERS),
                allowedSites = rules.allowedSites.toList(),
                allowedSitesByKind = rules.allowedSitesByKind.map { (kind, sites) ->
                    CoreAllowedSites(kind.settingsName, sites.toList())
                },
            ),
        )
        for (kind in Kind.entries - Kind.POPUPS) {
            val lists = rules.lists.filter { it.kind == kind }
            val versions = lists.map { "${it.id} ${it.version}" }
            if (built[kind].orEmpty() == versions) continue
            built[kind] = versions
            val text = lists.joinToString("\n") { list ->
                try {
                    File(list.path).readText()
                } catch (error: IOException) {
                    Log.w("OpenArc", "Filter list ${list.id} is not readable", error)
                    ""
                }
            }
            val core = kind.core
            when {
                core == null -> blocker.installAnnoyances(text.takeIf { lists.isNotEmpty() })
                lists.isEmpty() -> blocker.install(core, null)
                else -> blocker.install(core, CoreFilterEngine.fromText(text))
            }
        }
        isOn = rules.lists.isNotEmpty()
    }

    val isReady get() = ready.isDone

    /** Waits for the rules set last; for the engine's own threads. */
    fun awaitRules() {
        ready.join()
    }

    /** Calls [run] on the main thread, at once or when the rules are in place, but never much later. */
    fun whenReady(run: () -> Unit) {
        if (isReady) return run()
        var isWaiting = true
        val once = Runnable {
            if (isWaiting) {
                isWaiting = false
                run()
            }
        }
        ready.thenRun { main.post(once) }
        main.postDelayed(once, PATIENCE)
    }

    /** Calls [run] on the main thread, at once or when the rules are in place, with the script that hides a frame's ads. */
    fun hidingScript(url: String, pageUrl: String, isMainFrame: Boolean, run: (String) -> Unit) {
        fun answer() {
            if (isOn) blocker.hidingScript(url, pageUrl, isMainFrame)?.let(run)
        }
        if (isReady) answer() else ready.thenRun { main.post(::answer) }
    }

    /** The same, or null while the rules are not in place. */
    fun hidingScript(url: String, pageUrl: String, isMainFrame: Boolean): String? =
        if (isOn && isReady) blocker.hidingScript(url, pageUrl, isMainFrame) else null

    /** Null for the list the core takes by itself. */
    private val Kind.core
        get() = when (this) {
            Kind.ADS -> CoreFilterListKind.ADS
            Kind.TRACKERS -> CoreFilterListKind.TRACKERS
            Kind.COOKIE_BANNERS -> CoreFilterListKind.COOKIE_BANNERS
            Kind.ANNOYANCES, Kind.POPUPS -> null
        }

    private val Kind.settingsName
        get() = when (this) {
            Kind.ADS -> "ads"
            Kind.TRACKERS -> "trackers"
            Kind.COOKIE_BANNERS -> "cookieBanners"
            Kind.ANNOYANCES -> "annoyances"
            Kind.POPUPS -> "popups"
        }

    private companion object {
        const val PATIENCE = 1500L
    }
}
