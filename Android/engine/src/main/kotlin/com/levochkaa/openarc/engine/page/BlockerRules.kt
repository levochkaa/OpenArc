package com.levochkaa.openarc.engine.page

import android.os.Handler
import android.os.Looper
import android.util.Log
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import java.io.File
import java.io.IOException
import java.util.concurrent.CountDownLatch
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

    /** Open once the rules set last are in place: a page opened right after them must not load its ads. */
    @Volatile private var ready = CountDownLatch(0)

    fun setRules(rules: ContentBlockingRules) {
        val latch = CountDownLatch(1)
        ready = latch
        loader.execute {
            try {
                install(rules)
            } finally {
                latch.countDown()
            }
        }
    }

    private fun install(rules: ContentBlockingRules) {
        for (kind in Kind.entries) {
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
            blocker.install(kind.core, if (lists.isEmpty()) null else CoreFilterEngine.fromText(text))
        }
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
        isOn = rules.lists.isNotEmpty()
    }

    val isReady get() = ready.count == 0L

    /** Waits for the rules set last; for the engine's own threads. */
    fun awaitRules() = ready.await()

    /** Calls [run] on the main thread, at once or when the rules are in place, with the script that hides a frame's ads. */
    fun hidingScript(url: String, pageUrl: String, isMainFrame: Boolean, run: (String) -> Unit) {
        fun answer() {
            if (isOn) blocker.hidingScript(url, pageUrl, isMainFrame)?.let(run)
        }
        if (isReady) answer() else loader.execute { main.post(::answer) }
    }

    /** The same, or null while the rules are not in place. */
    fun hidingScript(url: String, pageUrl: String, isMainFrame: Boolean): String? =
        if (isOn && isReady) blocker.hidingScript(url, pageUrl, isMainFrame) else null

    private val Kind.core
        get() = when (this) {
            Kind.ADS -> CoreFilterListKind.ADS
            Kind.TRACKERS -> CoreFilterListKind.TRACKERS
            Kind.COOKIE_BANNERS -> CoreFilterListKind.COOKIE_BANNERS
        }

    private val Kind.settingsName
        get() = when (this) {
            Kind.ADS -> "ads"
            Kind.TRACKERS -> "trackers"
            Kind.COOKIE_BANNERS -> "cookieBanners"
        }
}
