package com.levochkaa.openarc.ui.shell

import android.graphics.Rect
import android.graphics.RectF
import android.os.SystemClock
import android.view.View
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.ui.ai.AiSetup
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.refreshTheme
import com.levochkaa.openarc.ui.search.MenuCard
import com.levochkaa.openarc.ui.search.PagePanel
import com.levochkaa.openarc.ui.search.SearchPanel
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Search and the page menu: the panels that rise out of the bar, one at a time. Search stands on the keyboard and turns
 * the page behind it into a card; the page menu is as tall as its rows and only dims the page.
 */
internal class Panels(private val window: BrowserWindow) : SearchHost {
    private val view = window.view
    private val bar = window.bar
    private val search = SearchPanel(window.activity, window).also { it.host = this }
    private val menu = PagePanel(window.activity, window).also {
        it.onHeightChange = ::resizeMenu
        it.onExtension = { action -> close { window.extensions.perform(action) } }
    }

    private var surface: PanelSurface? = null
    private var isClosing = false
    private var afterClose: (() -> Unit)? = null

    /** A finger on the bar is lifting search out of it. */
    private var isLifted = false
    private var replacesPage = false
    private var overSwitcher = false

    /** Search came out of the page menu, over the whole page. */
    var keepsPage = false
        private set

    /** What was typed for a new tab, for the next search that opens one. */
    private var leftText = ""

    init {
        bar.onShade = { surface?.shade() }
        // Search on its way into the bar turns into the address it opened, and not the one before.
        bar.onAddress = { if (isClosing && bar.panelShowsAddress) surface?.panel?.setSource(true, bar.address.title, bar.address.isInsecure) }
    }

    val isOpen: Boolean get() = surface != null
    val isUp: Boolean get() = surface != null && !isClosing
    val isPrivateSearch: Boolean get() = isUp && window.mode == BrowserWindow.Mode.SEARCH && search.isPrivate
    val isSearchingInNewTab: Boolean get() = isUp && window.mode == BrowserWindow.Mode.SEARCH && !replacesPage

    /** The top edge of what stands at the window's bottom, for a toast. */
    val top: Float? get() = surface?.takeIf { !isClosing }?.restTop

    /** The closed panels are out of the window, which tells its own views of a new look, language or text size. */
    fun refreshTheme() {
        surface?.shade()
        shadeBase()
        for (panel in listOf(search, menu)) if (!panel.view.isAttachedToWindow) panel.view.refreshTheme()
    }

    // The keyboard

    /** By window width: where the panel goes before the keyboard says how tall it is. */
    private val keyboards = HashMap<Int, Int>()
    private var keyboard = 0
    private var isKeyboardGone = false
    private val pull = KeyboardPull(view)
    private var sizeChanged = 0L
    private var returned = 0L
    private val noKeyboard = Runnable {
        // A hardware keyboard brings none.
        if (keyboard == 0 && window.mode == BrowserWindow.Mode.SEARCH && isUp) {
            isKeyboardGone = true
            settle()
        }
    }

    private val keyboardTop: Int
        get() = view.height - when {
            keyboard > 0 -> keyboard
            isKeyboardGone -> 0
            else -> keyboards[view.width] ?: (view.height * 0.345f).roundToInt()
        }

    /** 301 dp above the keyboard; on a short window up to the top, so the rows still have room. */
    private val searchTop: Int get() = max(view.edges.bars.top, keyboardTop - view.dp(301))

    /** The window came back with search up: the keyboard's going, which the window hears of only now, is no closing. */
    fun resumed() {
        returned = SystemClock.uptimeMillis()
        if (window.mode == BrowserWindow.Mode.SEARCH && isUp && !view.hasOverlays) search.refocus()
    }

    fun edgesChanged() {
        // Under a finger the window may already count the keyboard as gone.
        if (pull.isActive) return
        // The end of the keyboard's way, not a step of it.
        val insets = ViewCompat.getRootWindowInsets(view) ?: return
        val height = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
        if (height == keyboard) return
        val hides = height == 0
        keyboard = height
        if (!hides) {
            keyboards[view.width] = height
            isKeyboardGone = false
        }
        if (window.mode != BrowserWindow.Mode.SEARCH || !isUp || isLifted) return
        if (hides) {
            // The keyboard goes with the field's focus and takes search along, unless the app or a sheet took it.
            val isInFront = window.activity.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) && !view.hasOverlays
            val now = SystemClock.uptimeMillis()
            if (isInFront && now - returned > 1000 && now - sizeChanged > 1000) return close()
            isKeyboardGone = true
            if (isInFront && now - returned <= 1000) search.refocus()
        }
        settle()
    }

    private fun settle() {
        val surface = surface ?: return
        surface.restTop = searchTop.toFloat()
        val height = keyboardTop - searchTop
        // Its rows are cut only once the panel stands.
        surface.contentHeight = max(surface.contentHeight, height)
        surface.open(Spring(0.42f, 0.1f)) { surface.contentHeight = height }
    }

    fun sizeChanged() {
        sizeChanged = SystemClock.uptimeMillis()
        val surface = surface ?: return
        if (isClosing) return finish()
        stand(surface)
        if (window.mode == BrowserWindow.Mode.SEARCH) {
            surface.restTop = searchTop.toFloat()
            surface.contentHeight = keyboardTop - searchTop
        } else {
            val height = menuHeight
            surface.restTop = (view.height - height).toFloat()
            surface.contentHeight = height
        }
        surface.stand()
        // The bar's buttons on the panel's edge moved too.
        surface.shade()
    }

    // Opening

    private val capsule = Rect()
    private val capsuleFrame = RectF()

    private fun raise(panel: BarPanel, isSearch: Boolean): PanelSurface {
        window.motion.show()
        findCapsule()
        panel.setCapsule(capsuleFrame, bar.looksDark)
        val surface = PanelSurface(window.activity, panel, bar, view.content, isSearch) { moved(it, isSearch) }
        stand(surface)
        surface.host = object : PanelSurface.Host {
            override fun released(closes: Boolean, velocity: Float) {
                if (closes) return close(velocity)
                pull.release(hides = false)
                surface.open(if (isSearch) Spring(0.32f, 0.1f) else Spring(0.3f))
            }

            override fun dragged(y: Float) {
                if (isSearch && keyboard > 0) pull.drag(y, view.height - keyboard)
            }

            // The bar takes the finger at once, and the panel goes on closing over it.
            override fun touchedBar() {
                bar.isCovered = false
                bar.sides = 1f
            }

            override val highest: Float get() = view.edges.bars.top.toFloat()
        }
        this.surface = surface
        isClosing = false
        window.chrome.addView(surface, window.chrome.indexOfChild(bar) + 1, frame())
        bar.isCovered = true
        view.hasPanel = true
        shadeBase()
        showCatcher()
        return surface
    }

    /** What shows around the page's card has search's look; over the switcher and the home there is no card. */
    private fun shadeBase() {
        if (surface != null && window.mode == BrowserWindow.Mode.SEARCH) {
            window.hasLightBase = !window.isNight && !overSwitcher && !window.isHome
        }
    }

    /** Where the panel's capsule closes to, from the panel's top. */
    private fun findCapsule() {
        bar.capsule(capsule)
        capsuleFrame.set(capsule)
        // Out of the floating bar the panel begins as the piece of glass itself, and not as the whole bar.
        if (bar.isFloating) capsuleFrame.offset(0f, -capsuleFrame.top)
    }

    /** Tells the panel where the bar is that it comes from and goes back to. */
    private fun stand(surface: PanelSurface) {
        surface.barTop = window.barTop
        findCapsule()
        surface.panel.setSource(bar.isFloating, bar.address.title.takeIf { bar.panelShowsAddress }, bar.address.isInsecure)
        surface.panel.moveCapsule(capsuleFrame)
        surface.panel.setPlusShift(bar.plusShift)
        if (!bar.isFloating) return
        surface.source = RectF(capsule).apply { offset(0f, window.barTop) }.also { surface.barTop = it.top }
    }

    private fun showCatcher() {
        window.catcher.visibility = View.VISIBLE
        window.catcher.setOnClickListener { close() }
    }

    /** Where a panel that was still closing stood when the next one was asked for. */
    private var leaving: PanelState? = null

    private fun canRaise(): Boolean {
        window.swipes.finishSettling()
        leaving = null
        surface?.let {
            if (!isClosing) return false
            // The next panel goes on from where this one is.
            if (!isLifted) leaving = PanelState().also { state -> state.set(it.state) }
            finish()
        }
        return window.canAct && window.workspace.state.value.isReady
    }

    /** With [replacesPage] what is typed loads in the open tab, otherwise in a new one. */
    fun openSearch(text: String, replacesPage: Boolean, isPrivate: Boolean = false): Boolean {
        if (window.mode == BrowserWindow.Mode.PAGE_MENU && isUp) return turnMenuIntoSearch(text)
        beginSearch(text, replacesPage, isPrivate) ?: return false
        finishOpening(Spring(0.3f))
        return true
    }

    private fun beginSearch(text: String, replacesPage: Boolean, isPrivate: Boolean): PanelSurface? {
        window.switching.take()
        val overSwitcher = window.mode == BrowserWindow.Mode.SWITCHER && window.switching.isSteady
        if (window.mode == BrowserWindow.Mode.SWITCHER && !overSwitcher) window.switching.closeInstantly()
        if (!canRaise() || window.mode != BrowserWindow.Mode.BROWSING && !overSwitcher) return null
        // The page is whole for the last time before it becomes a card.
        if (!overSwitcher) window.captureUnlessLoading()
        window.closeFind()
        this.overSwitcher = overSwitcher
        this.replacesPage = replacesPage
        if (!isLifted) bar.panelSource = if (replacesPage) PanelSource.ADDRESS else PanelSource.NEW_TAB
        keepsPage = false
        isKeyboardGone = false
        window.mode = BrowserWindow.Mode.SEARCH
        val isTabPrivate = replacesPage && window.tab?.isPrivate == true
        search.prepare(if (text.isEmpty() && !replacesPage) leftText else text, replacesPage, isPrivate || isTabPrivate)
        val surface = raise(search, isSearch = true)
        surface.restTop = searchTop.toFloat()
        surface.contentHeight = keyboardTop - searchTop
        surface.place {
            top = surface.barTop
            controls = 1f
            spread = 0f
            leaving?.takeIf { !isLifted }?.let(::set)
        }
        leaving = null
        window.look.updateIcons()
        return surface
    }

    /** The capsule widens into the field over the rising keyboard. */
    private fun finishOpening(spring: Spring) {
        isLifted = false
        window.updateBackdrop()
        search.focus()
        view.postDelayed(noKeyboard, 700)
        surface?.open(spring)
        window.raiseToast()
    }

    fun dictate() {
        if (window.mode == BrowserWindow.Mode.SEARCH && isUp) search.startDictation()
    }

    /** [card] is the one it comes up with open. */
    fun openMenu(card: MenuCard? = null) {
        if (window.mode != BrowserWindow.Mode.BROWSING || window.isHome || !canRaise()) return
        menu.opens = card
        bar.panelSource = PanelSource.ADDRESS
        window.closeFind()
        window.mode = BrowserWindow.Mode.PAGE_MENU
        val surface = raise(menu, isSearch = false)
        val height = menuHeight
        surface.restTop = (view.height - height).toFloat()
        surface.contentHeight = height
        surface.place {
            top = surface.barTop
            controls = 1f
            spread = 0f
            leaving?.let(::set)
            this.card = 0f
            this.lift = 0f
        }
        leaving = null
        surface.open(0.42f, Curves.cubic(0.3f, 1f, 0.3f, 1f))
        dimPage(0.2f)
        window.look.updateIcons()
        window.raiseToast()
    }

    /** Its rows and the strip of the system's bar; taller than the window, it scrolls. */
    private val menuHeight: Int
        get() = min(menu.contentHeight(view.width) + view.edges.bars.bottom, view.height - view.edges.bars.top)

    private fun resizeMenu() {
        val surface = surface ?: return
        if (window.mode != BrowserWindow.Mode.PAGE_MENU || isClosing) return
        val height = menuHeight
        surface.restTop = (view.height - height).toFloat()
        surface.contentHeight = max(surface.contentHeight, height)
        surface.open(Spring(0.25f)) { surface.contentHeight = height }
    }

    private fun dimPage(share: Float) {
        val veil = window.veil
        val from = veil.alpha
        if (share > 0) veil.visibility = View.VISIBLE
        veil.animate().cancel()
        animate(0.25f, onEnd = { if (share == 0f && !isUp) veil.visibility = View.GONE }) {
            veil.alpha = from + (share - from) * it
        }
    }

    /** The menu's panel becomes the search panel and its address row the field; its rows fade over them. */
    private fun turnMenuIntoSearch(text: String): Boolean {
        val menuSurface = surface ?: return false
        val from = menuSurface.state.top
        val look = menuSurface.style
        menuSurface.place {}
        surface = null
        window.mode = BrowserWindow.Mode.BROWSING
        val surface = beginSearch(text, replacesPage = true, isPrivate = false)
        if (surface == null) {
            this.surface = menuSurface
            window.mode = BrowserWindow.Mode.PAGE_MENU
            close()
            return false
        }
        keepsPage = true
        window.look.updateIcons()
        surface.cameFrom = look
        search.startAs(menu.giveRow())
        menuSurface.isGhost = true
        surface.place {
            top = from
            share = 0f
            rounding = 1f
            glass = 1f
            controls = 0f
            spread = 1f
        }
        animate(0.1f, Curves.easeOut, onEnd = {
            menuSurface.removeAllViews()
            window.chrome.removeView(menuSurface)
            menu.onClosed()
        }) { menuSurface.alpha = 1 - it }
        // Slower than out of the bar, for the eye to follow the row into the field.
        finishOpening(Spring(0.4f))
        menuSurface.restTop = surface.restTop
        menuSurface.open(Spring(0.4f))
        return true
    }

    // Under a finger

    private var liftTop = 0f

    /** A finger on the bar begins to lift search out of it. */
    fun beginLift(): Boolean {
        // The bar has told by then which piece of it the finger lifts.
        isLifted = true
        val surface = beginSearch("", replacesPage = false, isPrivate = false)
        isLifted = surface != null
        if (surface == null) return false
        liftTop = surface.state.top
        return true
    }

    /** The panel keeps up with the finger to just above the keyboard's place and gives harder past that. */
    fun lift(dy: Float) {
        val surface = surface ?: return
        if (!isLifted) return
        val up = max(-dy, 0f)
        val reach = max(liftTop - keyboardTop + view.dp(13f), 1f)
        val travel = if (up <= reach) up else reach + Motion.rubberBand(up - reach, view.dp(300f))
        val progress = min(travel / reach, 1f)
        surface.place {
            top = liftTop - travel
            rounding = min(progress * 3, 1f)
            glass = min(progress * 2, 1f)
            controls = 1 - min(travel / view.dp(60f), 1f)
            spread = rounding
            card = progress
            lift = max(travel - reach, 0f)
        }
    }

    fun endLift(velocity: Float, isCancelled: Boolean) {
        val surface = surface ?: return
        if (!isLifted) return
        val density = view.resources.displayMetrics.density
        val travel = (liftTop - surface.state.top) / density
        if (!isCancelled && SwipeRules.liftOpensSearch(travel, velocity / density)) return finishOpening(Spring(0.3f))
        isLifted = false
        close()
    }

    // The page behind

    /** Where a swipe that pulled search out left the page; it comes back as it becomes a card. */
    private var pageShift = 0f

    /** Search goes on from the New Tab a finger has pulled out of the bar. */
    fun openPulled(shift: Float): Boolean {
        pageShift = shift
        return openSearch("", replacesPage = false).also { if (!it) pageShift = 0f }
    }

    private fun moved(state: PanelState, isSearch: Boolean) {
        if (isSearch && !keepsPage && !overSwitcher) window.placeCard(state.card, state.lift, pageShift * (1 - state.card))
        bar.sides = state.controls
        window.panelMoved()
    }

    // Closing

    /** [velocity] is the finger's, downward, when it closes the panel. */
    fun close(velocity: Float? = null, onEnd: () -> Unit = {}) {
        val surface = surface
        if (surface == null || isClosing) return onEnd()
        isClosing = true
        isLifted = false
        afterClose = onEnd
        view.removeCallbacks(noKeyboard)
        val isSearch = window.mode == BrowserWindow.Mode.SEARCH
        window.mode = if (isSearch && overSwitcher) BrowserWindow.Mode.SWITCHER else BrowserWindow.Mode.BROWSING
        if (isSearch) {
            search.endTurn()
            surface.cameFrom = null
            keepText()
            // The field keeps the keyboard until it is down: without one the system would take it back at once.
            if (pull.isActive) pull.release(hides = true) {
                if (window.mode != BrowserWindow.Mode.SEARCH) view.hideKeyboard()
                edgesChanged()
            }
            else view.hideKeyboard()
        }
        if (!isSearch || keepsPage) dimPage(0f)
        window.catcher.visibility = View.GONE
        pageShift = 0f
        bar.endPull()
        stand(surface)
        val density = view.resources.displayMetrics.density
        val seconds = when {
            velocity == null -> 0.3f
            isSearch -> 0.26f
            else -> PanelRules.closingTime((surface.barTop - surface.state.top) / density, velocity / density)
        }
        if (!isSearch && velocity == null) surface.close(0.5f, Curves.cubic(0.25f, 1f, 0.2f, 1f), ::finish)
        else surface.close(Spring(seconds), velocity ?: 0f, ::finish)
        window.look.update()
    }

    private fun keepText() {
        if (!replacesPage) leftText = search.textToKeep
    }

    fun forgetText() {
        leftText = ""
    }

    private fun finish() {
        val surface = surface ?: return
        // While the field still has the focus, or the next search's keyboard goes down with this one's.
        pull.finish()
        isClosing = false
        release(surface)
        if (!overSwitcher) window.placeCard(0f, 0f)
        window.hasLightBase = false
        overSwitcher = false
        keepsPage = false
        window.look.update()
        window.updateBackdrop()
        // A keyboard's arrows scroll the page and do not walk the bar.
        if (window.mode == BrowserWindow.Mode.BROWSING && window.showsWebPage) window.workspace.engine.view.requestFocus()
        afterClose.also { afterClose = null }?.invoke()
    }

    /** Takes the panel out of the window; its contents go to the next surface. */
    private fun release(surface: PanelSurface) {
        this.surface = null
        surface.host = null
        surface.place { }
        surface.removeAllViews()
        window.chrome.removeView(surface)
        bar.isCovered = false
        view.hasPanel = false
        window.catcher.visibility = View.GONE
        surface.panel.onClosed()
        pageShift = 0f
        bar.endPull()
    }

    fun closeInstantly() {
        if (surface == null) return
        if (!isClosing) close()
        finish()
    }

    // What search found

    private fun closeForPage() {
        val overSwitcher = overSwitcher && window.mode == BrowserWindow.Mode.SEARCH
        close()
        if (!overSwitcher) return
        // The page and its bar stand under search at once, so the panel goes into the address of the page it opened and
        // not into the switcher's New Tab, which is gone by then.
        bar.panelSource = PanelSource.ADDRESS
        window.switching.closeInstantly()
        val surface = surface ?: return
        if (!bar.isFloating) return
        stand(surface)
        surface.panel.setSource(true, bar.address.title, bar.address.isInsecure)
        surface.panel.setCapsule(capsuleFrame, bar.looksDark)
    }

    override fun submit(text: String, isPrivate: Boolean) {
        val surface = surface ?: return
        // A page loads in the open tab only when that keeps it as private as the search.
        val replaces = replacesPage && window.tab?.isPrivate == isPrivate
        if (replaces || overSwitcher || isClosing) {
            closeForPage()
            if (replaces) window.workspace.submit(text) else window.workspace.submitInNewTab(text, isPrivate)
            return
        }
        // The panel flies away with what it shows, and the page comes up after it.
        window.mode = BrowserWindow.Mode.BROWSING
        keepText()
        view.removeCallbacks(noKeyboard)
        view.hideKeyboard()
        this.surface = null
        surface.isLeaving = true
        pageShift = 0f
        bar.endPull()
        window.catcher.visibility = View.GONE
        if (keepsPage) dimPage(0f)
        keepsPage = false
        surface.host = null
        window.flights.newTab(surface, onGone = {
            surface.removeAllViews()
            window.chrome.removeView(surface)
            surface.panel.onClosed()
        }) { window.workspace.submitInNewTab(text, isPrivate) }
    }

    override fun openCandidate(id: String) {
        closeForPage()
        window.workspace.openSearchCandidate(id)
    }

    override fun onIncognito() {
        window.updateRecents()
        window.look.updateIcons()
    }

    override fun startChat(question: String) = AiSetup.whenChatReady(window.activity, window) {
        closeForPage()
        window.openChat(null, question)
    }

    /** The address in the search field: the open page's, or nothing on the home. */
    fun editAddress() = openSearch(window.tab?.url?.takeIf { it != Tab.BLANK_URL }.orEmpty(), replacesPage = true)
}
