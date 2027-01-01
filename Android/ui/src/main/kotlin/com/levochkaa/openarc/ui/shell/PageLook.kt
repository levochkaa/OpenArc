package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.os.SystemClock
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.isDark
import com.levochkaa.openarc.engine.isDarkAtEnds
import com.levochkaa.openarc.engine.mainColor
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.hasDarkNavigationIcons
import com.levochkaa.openarc.ui.kit.hasDarkStatusIcons
import kotlin.math.roundToInt

/**
 * Whether the bar over the page is dark. The section under it decides, not a photo that happens to lie there, as the
 * page's script tells it. Until it does, the last [picture] of a page that just showed goes before its background.
 */
internal fun PageState.isBarDark(picture: () -> Boolean? = { null }): Boolean? =
    barColor?.let(::isDark) ?: picture() ?: backgroundColor?.let(::isDark)

/**
 * The colors around the page: the bar and the system's icons turn light or dark with what is under them. A page that
 * just showed reports colors that still change, so for a moment its last picture decides.
 */
internal class PageLook(private val window: BrowserWindow) {
    private val bar = window.bar
    private val picture = Rect()
    private var settlingId: String? = null
    private var settlingUntil = 0L
    private val settled = Runnable(::update)
    private var isSampling = false
    private var looks = 0
    private val sampling = Runnable { sample() }

    /** The page's bottom as last read from its pixels, for a page that reports no color. */
    private var sampledId: String? = null
    private var sampledDark = false

    /** What most of it has, for a page that [isRead]. */
    private var paper: Int? = null

    private fun paper(tab: Tab?): Int? = if (tab != null && isRead(tab) && tab.id == sampledId) paper else null

    /** A PDF or a frame ends above the bar, and no script tells its color. WebView's page reaches behind the bar. */
    private fun isRead(tab: Tab) = tab.page.isPdf || tab.page.endsInFrame && window.workspace.engine.movesBar

    /** Another tab shows. */
    fun shown(tab: Tab?) {
        settlingId = tab?.id
        settlingUntil = SystemClock.uptimeMillis() + SETTLE
        looks = 0
        isClockDark = null
    }

    // The page under the clock

    /** What the page's own pixels are there, which its color says nothing of. */
    private var isClockDark: Boolean? = null
    private val clockLook = Runnable(::lookUnderClock)

    /** The page moved, or another one shows: the band gives way to it. */
    fun scrolled(offset: Int) {
        window.stage.setScroll(window.tab?.page, offset)
        bar.removeCallbacks(clockLook)
        // Reading the page's pixels costs a frame, so only once it rests.
        if (window.stage.isPageUnderClock) bar.postDelayed(clockLook, REST)
        else if (isClockDark != null) {
            isClockDark = null
            updateIcons()
        }
    }

    private fun lookUnderClock() {
        val tab = window.tab ?: return
        if (window.mode != BrowserWindow.Mode.BROWSING || !window.stage.isPageUnderClock || window.swipes.covers(tab.id)) return
        window.workspace.snapshot(tab.id, Rect(0, 0, window.view.width, window.view.edges.bars.top), CLOCK_WIDTH) { strip ->
            if (window.tab?.id != tab.id || !window.stage.isPageUnderClock) return@snapshot
            isClockDark = strip?.isDarkAtEnds() ?: return@snapshot
            updateIcons()
        }
    }

    /** A PDF and a frame draw and scroll without a word, so they are looked at a few times after they show or are touched. */
    fun touched() {
        if (window.tab?.let(::isRead) != true) return
        looks = 0
        isSampling = true
        bar.removeCallbacks(sampling)
        bar.postDelayed(sampling, 150)
    }

    /** While the page loads it goes on changing. */
    fun loading(tab: Tab) {
        looks = 0
        if (settlingId == tab.id) settlingUntil = SystemClock.uptimeMillis() + SETTLE
    }

    fun update() {
        val tab = window.tab
        updateBar(tab)
        val paper = paper(tab)
        val isPdf = tab?.page?.isPdf == true
        val color = tab?.page?.statusColor ?: paper.takeIf { isPdf }
        // WebView's page reaches behind the bar with all it holds at its edge.
        val edge = tab?.page?.edgeColor?.takeIf { window.workspace.engine.movesBar }
        window.stage.setFloor(paper ?: edge, window.barHeight, movesWithBar = !isPdf)
        window.stage.setColors(
            color ?: if ((tab?.let { isTopDark(it.id) } ?: window.isNight)) Color.BLACK else Color.WHITE,
            tab?.page?.run { backgroundColor ?: themeColor } ?: paper.takeIf { isPdf },
        )
        window.stage.showsBehindStatus = window.workspace.engine.reachesBehindTop && tab?.page?.isPdf == false
        scrolled(tab?.let { window.workspace.engine.scrollOffset(it.pageId) } ?: 0)
        updateIcons(tab)
    }

    private fun updateBar(tab: Tab?) {
        if (window.mode == BrowserWindow.Mode.SWITCHER) {
            // A card on its way down has already given the bar its page's color.
            if (window.switching.landingId == null) bar.setDark(true)
            return
        }
        if (tab == null || !window.showsWebPage) {
            return bar.setDark(window.isHome || tab?.chatId != null || window.isNight)
        }
        val isFramed = isRead(tab) && !tab.page.isPdf
        if (!isFramed) tab.page.barColor?.let { window.services.thumbnails.keepBarTone(tab.id, isDark(it), persists = !tab.isPrivate) }
        val wait = if (settlingId == tab.id) settlingUntil - SystemClock.uptimeMillis() else 0
        if (wait > 0) {
            tab.page.isBarDark { isBottomDark(tab.id) }?.let {
                bar.removeCallbacks(settled)
                bar.postDelayed(settled, wait + 20)
                return bar.setDark(it)
            }
        } else if (settlingId == tab.id) {
            settlingId = null
        }
        val told = tab.page.isBarDark()
        if (told != null && !isFramed) return bar.setDark(told)
        if (sampledId == tab.id) bar.setDark(sampledDark)
        if (isSampling) return
        isSampling = true
        bar.postDelayed(sampling, 150)
    }

    private fun sample() {
        isSampling = false
        val tab = window.tab ?: return
        if (window.mode == BrowserWindow.Mode.SWITCHER || !window.showsWebPage) return
        val isRead = isRead(tab)
        if (!isRead && tab.page.isBarDark() != null) return
        if (isRead && looks < LOOKS.size) {
            isSampling = true
            bar.postDelayed(sampling, LOOKS[looks++])
        }
        val view = window.view
        val area = Rect(0, view.height - window.barHeight, view.width, view.height)
        if (isRead) area.offset(0, -window.barHeight)
        else if (bar.isFloating) {
            bar.capsule(area)
            area.offset(0, window.barTop.roundToInt())
        }
        window.workspace.snapshot(tab.id, area, 32) { strip ->
            if (window.tab?.id != tab.id || strip == null) return@snapshot
            val whole = Rect(0, 0, strip.width, strip.height)
            strip.isDark(whole)?.let {
                val color = strip.mainColor(whole)
                val isNew = sampledId != tab.id || paper != color
                sampledId = tab.id
                sampledDark = it
                paper = color
                bar.setDark(it)
                if (isNew && isRead) update()
            }
        }
    }

    /** Turns the bar with the way to a tab instead of after it. */
    fun match(tabId: String, usesPicture: Boolean) {
        val page = window.workspace.state.value.tabs.firstOrNull { it.id == tabId }?.page
        val dark = if (usesPicture) page?.isBarDark { isBottomDark(tabId) } else page?.isBarDark() ?: isBottomDark(tabId)
        dark?.let(bar::setDark)
    }

    fun updateIcons(tab: Tab? = window.tab) {
        val isDark = when (window.mode) {
            BrowserWindow.Mode.SWITCHER -> true
            BrowserWindow.Mode.SEARCH -> if (window.panels.keepsPage) isStatusDark(tab) else !window.hasLightBase
            else -> window.swipes.isRow || isStatusDark(tab)
        }
        // Search has the system's look and is dark in Incognito, the page menu has the bar's.
        val isSearching = window.mode == BrowserWindow.Mode.SEARCH && window.panels.isOpen
        val isBottomDark = if (isSearching) window.isNight || window.panels.isPrivateSearch else bar.isDark
        window.activity.window.hasDarkStatusIcons = window.view.hasDarkIcons ?: !isDark
        window.activity.window.hasDarkNavigationIcons = window.view.hasDarkBottomIcons ?: !isBottomDark
    }

    private fun isStatusDark(tab: Tab?): Boolean {
        if (tab == null || window.isHome || tab.chatId != null) return true
        if (!window.showsWebPage) return window.isNight
        // A page still loading under its picture reports an empty background; the picture is what shows.
        if (window.swipes.covers(tab.id)) isTopDark(tab.id)?.let { return it }
        if (window.stage.isPageUnderClock) isClockDark?.let { return it }
        return (tab.page.statusColor ?: paper(tab))?.let(::isDark) ?: isTopDark(tab.id) ?: bar.isDark
    }

    private fun image(tabId: String): Bitmap? = window.services.thumbnails.image(tabId)?.takeIf { window.view.width > 0 }

    /** The page just below the status bar in a tab's last picture. */
    fun isTopDark(tabId: String): Boolean? {
        val image = image(tabId) ?: return null
        val scale = image.width.toFloat() / window.view.width
        val top = (window.view.edges.bars.top * scale).roundToInt()
        picture.set(0, top, image.width, top + (window.view.dp(16f) * scale).roundToInt().coerceAtLeast(1))
        return if (picture.bottom > image.height) null else image.isDark(picture)
    }

    /** Whether the bar was dark over a tab's page, else whether the page's last picture is dark there. */
    private fun isBottomDark(tabId: String): Boolean? {
        window.services.thumbnails.wasBarDark(tabId)?.let { return it }
        val image = image(tabId) ?: return null
        val scale = image.width.toFloat() / window.view.width
        val bottom = minOf(image.height, (window.view.height * scale).roundToInt())
        picture.set(0, (bottom - window.barHeight * scale).roundToInt().coerceAtLeast(0), image.width, bottom)
        return if (picture.isEmpty) null else image.isDark(picture)
    }

    private companion object {
        const val SETTLE = 600L
        const val REST = 120L

        /** Enough for a few rows of the low strip. */
        const val CLOCK_WIDTH = 96
        val LOOKS = longArrayOf(500, 1_500, 3_000)
    }
}
