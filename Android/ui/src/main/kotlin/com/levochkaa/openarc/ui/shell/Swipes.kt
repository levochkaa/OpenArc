package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.search.PageCommands
import kotlin.math.abs
import kotlin.math.sign

/**
 * What a finger on the bar and the system's Back do between tabs: along the bar to the neighbour, up from the tab stack
 * to the tab before, up elsewhere to search. Back closes a tab a page opened, the way a swipe along the bar goes.
 */
internal class Swipes(private val window: BrowserWindow) : BarView.Drag {
    /** A tab Back closed, by its archive entry, and the one that showed after it. */
    private class Closed(val archiveId: String, val revealedId: String)

    private val workspace = window.workspace
    private val thumbnails = window.services.thumbnails
    private val stack = window.bar.tabStack
    private var swipe: TabSwipe? = null
    private var kind = TabSwipe.Kind.SIDEWAYS
    private var fromId = ""
    private var toId: String? = null
    private var reopened: Closed? = null
    private val closed = ArrayDeque<Closed>()

    /** The page as it was when the finger came down. */
    private var picture: Bitmap? = null
    private var pictureId: String? = null
    private var isLifting = false

    /** The picture over a page that has not drawn yet. */
    private var cover: PageCard? = null
    private var coverId: String? = null
    private val coverTimeout = Runnable { uncover() }

    val isActive: Boolean get() = swipe != null
    val isRow: Boolean get() = swipe?.run { isRow && !isSettling } == true

    /** Whether the tab's last picture stands in for its page. */
    fun covers(tabId: String): Boolean = coverId == tabId || swipe?.isSettling == true && toId == tabId

    // The bar's drag

    override fun prepare() {
        val tab = window.tab ?: return
        if (window.mode != BrowserWindow.Mode.BROWSING || isActive) return
        picture = null
        pictureId = tab.id
        window.picture(tab) { taken ->
            if (pictureId != tab.id || taken == null) return@picture
            picture = taken
            if (fromId == tab.id) swipe?.takeIf { !it.isSettling }?.setPicture(taken)
        }
    }

    override fun begin(x: Float, y: Float, isSideways: Boolean, isForward: Boolean, isOnStack: Boolean): Boolean {
        if (!window.canAct) return false
        val isBrowsing = window.mode == BrowserWindow.Mode.BROWSING
        if (isBrowsing && !window.panels.isOpen && (isSideways || isOnStack)) {
            return beginSwipe(if (isSideways) TabSwipe.Kind.SIDEWAYS else TabSwipe.Kind.UP, if (isSideways && isForward) -1 else 1)
        }
        if (isSideways) return false
        isLifting = window.panels.beginLift()
        return isLifting
    }

    override fun move(x: Float, y: Float, dx: Float, dy: Float) {
        if (isLifting) return window.panels.lift(dy)
        swipe?.move(x, y, dx, dy)
        if (kind == TabSwipe.Kind.SIDEWAYS && swipe != null) slideName(dx)
    }

    override fun end(dx: Float, dy: Float, velocityX: Float, velocityY: Float, isCancelled: Boolean) {
        if (isLifting) {
            isLifting = false
            return window.panels.endLift(velocityY, isCancelled)
        }
        val swipe = swipe ?: return
        if (!isCancelled && swipe.lands(dx, dy, velocityX, velocityY)) land() else cancel()
    }

    // Between tabs

    private var nameMotion: SpringValue? = null

    /** The floating bar's name goes along with its page, and the other tab's comes in after it. */
    private fun slideName(dx: Float) {
        nameMotion?.stop()
        val width = window.view.width.toFloat().coerceAtLeast(1f)
        val next = toId?.let { id -> workspace.state.value.tabs.firstOrNull { it.id == id } }
        val share = dx / width
        if (next != null) window.bar.slideAddress(share, PageCommands.displayAddress(next.url))
        else window.bar.slideAddress(Motion.rubberBand(abs(share), 0.12f) * sign(share), "")
    }

    private fun settleName() {
        val from = window.bar.address.slide
        if (from == 0f) return
        nameMotion?.stop()
        nameMotion = SpringValue(from) { window.bar.slideAddress(it) }.also { it.animateTo(0f, Spring(0.3f), threshold = 0.001f) }
    }

    private fun beginSwipe(kind: TabSwipe.Kind, direction: Int): Boolean {
        if (swipe != null) return false
        val state = workspace.state.value
        val current = state.selectedTab ?: return false
        val tabs = state.switcherTabs
        val index = tabs.indexOfFirst { it.id == current.id }
        val target = if (index < 0) null else tabs.getOrNull(index - direction)
        // Past the last tab, the way forward brings back the one Back closed.
        reopened = closed.lastOrNull()?.takeIf {
            kind == TabSwipe.Kind.SIDEWAYS && direction < 0 && target == null && it.revealedId == current.id
        }
        window.capture()
        uncover(isAnimated = false)
        this.kind = kind
        fromId = current.id
        toId = target?.id
        val incoming = target?.let(::card) ?: reopened?.let { closed ->
            PageCard(thumbnails.image(closed.archiveId), window.pageColor(null, closed.archiveId), window.view.width.toFloat())
        }
        val outgoing = card(current)
        if (pictureId == current.id) picture?.let { outgoing.picture = it }
        if (kind == TabSwipe.Kind.UP && incoming != null) stack.hide(front = true, back = false)
        swipe = TabSwipe(
            window.geometry(), kind, direction, outgoing, incoming, window.view.resources.displayMetrics.density,
            window.cards, window.flightCards, window.bar,
        ) { window.look.updateIcons() }
        window.updateBackdrop()
        return true
    }

    private fun card(tab: Tab) = PageCard(thumbnails.image(tab.id), window.pageColor(tab, tab.id), window.view.width.toFloat())

    private fun land() {
        val swipe = swipe ?: return
        val landed = select()
        if (landed == null) return cancel()
        toId = landed
        val others = window.stackTabs()
        val isBack = others.back?.id == fromId
        val isHidden = !isBack && others.front?.id != fromId
        window.render()
        if (kind == TabSwipe.Kind.UP || swipe.direction < 0) stack.hide(front = !isBack && !isHidden, back = isBack)
        swipe.land(isBack, isHidden) { finish(landed) }
        settleName()
        window.look.match(landed, usesPicture = true)
        window.look.updateIcons()
    }

    /** Selects the tab the swipe ends on. */
    private fun select(): String? {
        reopened?.let { back ->
            closed.remove(back)
            if (!workspace.restoreArchived(back.archiveId)) return null
            return workspace.state.value.selectedTabId?.also { id ->
                thumbnails.image(back.archiveId)?.let { thumbnails.store(id, it, persists = true) }
            }
        }
        val toId = toId ?: return null
        when (kind) {
            // Along the row its order stays.
            TabSwipe.Kind.SIDEWAYS -> workspace.selectTabInPlace(toId)
            TabSwipe.Kind.UP -> workspace.selectTab(toId)
            TabSwipe.Kind.BACK -> {
                workspace.selectTabInPlace(toId)
                closeTab(fromId, toId)
            }
        }
        return toId
    }

    /** The closed tab's picture stays for as long as the app runs, under the archive's id. */
    private fun closeTab(id: String, revealedId: String) {
        val picture = thumbnails.image(id)
        val archiveId = workspace.closeTab(id) ?: return
        picture?.let { thumbnails.store(archiveId, it, persists = false) }
        closed.addLast(Closed(archiveId, revealedId))
        if (closed.size > 10) closed.removeFirst()
    }

    private fun cancel() {
        val swipe = swipe ?: return
        swipe.cancel { finish(null) }
        settleName()
        window.look.updateIcons()
    }

    private fun finish(landed: String?) {
        val swipe = swipe ?: return
        this.swipe = null
        picture = null
        reopened = null
        stack.hide(front = false, back = false)
        val incoming = swipe.incoming
        swipe.clear(keepsIncoming = landed != null)
        window.updateBackdrop()
        if (landed != null && incoming != null) cover(landed, incoming)
        window.render()
    }

    /** Ends at once where it is going, as when the window changes its size. */
    fun abandon() {
        uncover(isAnimated = false)
        val swipe = swipe ?: return
        swipe.abandon()
        nameMotion?.stop()
        window.bar.slideAddress(0f)
        finish(null)
    }

    // The picture over a page that is not there yet

    /** Keeps [card] over the page until it has drawn, at most three seconds. */
    fun cover(tabId: String, card: PageCard) {
        uncover(isAnimated = false)
        val tab = window.tab
        if (tab?.id != tabId || !window.showsWebPage) return window.cards.remove(card)
        window.geometry().full(card.pose)
        cover = card
        coverId = tabId
        window.cards.show(card)
        window.view.postDelayed(coverTimeout, if (tab.page.isLoading) 3000L else 64L)
    }

    /** The page has loaded; the engine shows it a few frames later. */
    fun pageLoaded(tabId: String) {
        if (coverId != tabId) return
        window.view.removeCallbacks(coverTimeout)
        window.view.postDelayed(coverTimeout, 64)
    }

    fun uncover(isAnimated: Boolean = true) {
        val card = cover ?: return
        cover = null
        coverId = null
        window.view.removeCallbacks(coverTimeout)
        window.look.updateIcons()
        if (!isAnimated) return window.cards.remove(card)
        animate(0.15f, Curves.easeInOut, onEnd = { window.cards.remove(card) }) {
            card.pose.alpha = 1 - it
            window.cards.invalidate()
        }
    }

    // Back

    /** Follows the system's Back, which is about to close the tab and show the one before it. */
    fun back(progress: Float) {
        if (swipe == null && !beginSwipe(TabSwipe.Kind.BACK, 1)) return
        swipe?.takeIf { kind == TabSwipe.Kind.BACK }?.move(0f, 0f, progress * window.view.width * BACK_REACH, 0f)
    }

    fun cancelBack() {
        if (kind == TabSwipe.Kind.BACK && swipe?.isSettling == false) cancel()
    }

    fun commitBack() {
        if (swipe == null && !beginSwipe(TabSwipe.Kind.BACK, 1)) return
        if (kind != TabSwipe.Kind.BACK || swipe?.isSettling != false) return
        if (toId != null) return land()
        // The only tab: the home comes after it.
        val id = fromId
        cancel()
        workspace.closeTab(id)
    }

    private companion object {
        /** How far across the window a whole pull of Back carries the page. */
        const val BACK_REACH = 0.55f
    }
}
