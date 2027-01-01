package com.levochkaa.openarc.engine

import android.graphics.Bitmap
import android.graphics.Rect
import android.view.View

/**
 * One window's pages. The shell and its model talk to the web only through this interface, so they build and run
 * without Chromium (docs/android-app.md). Page ids belong to one engine; the workspace owns the stable tab ids. Every
 * call and every event is on the main thread. Creating and navigating may send events before they return, so register
 * the id first. A closed id is never used again.
 */
interface PageEngine {
    /** Fills the window behind the browser's bars and shows the selected page. */
    val view: View

    /** Where the engine shows pages in a layer under the window; null when they are part of the window's own drawing. */
    val layer: PageLayer? get() = null

    var listener: Listener?

    interface Listener {
        fun onState(pageId: String, state: PageState)

        /** The page closed itself. */
        fun onClosed(pageId: String)

        /** A page or an extension opened a window or a tab of its own; the engine already holds its page under [pageId]. */
        fun onPopupCreated(pageId: String, url: String?, openerId: String?, inBackground: Boolean)

        fun onDialog(dialog: PageDialog)

        fun onDialogGone(id: String)

        fun onAuthentication(request: PageAuthentication)

        fun onAuthenticationGone(id: String)

        /** The link menu or an extension asked for an address in another tab. */
        fun onOpenInNewTab(url: String, inBackground: Boolean, isPrivate: Boolean)

        /** An extension asked to show this page's tab. */
        fun onActivate(pageId: String)

        fun onLongPress(hit: PageHit)

        /** The cursor came to a field for a password. */
        fun onPasswordField(pageId: String) {}

        /** The site asked for a passkey, and no password manager offered one or asked the person anything. */
        fun onPasskeyRefused(pageId: String) {}

        /** A tapped link loads in the page, and [app] claims it too; [open] hands it over. See [AppLinks.ASK]. */
        fun onAppLink(pageId: String, app: String, open: () -> Unit) {}

        fun onPermissionRequest(request: PagePermissionRequest)

        fun onPermissionRequestGone(id: String)

        /** The page took the whole screen for one of its elements, or gave it back. */
        fun onFullscreen(pageId: String, isFullscreen: Boolean)

        /** Each scroll of the selected page, before the frame it shows in where the engine can tell. */
        fun onScroll(pageId: String, scroll: PageScroll)

        /** The page took the bottom bar this many pixels down with it. Only from an engine that [movesBar]. */
        fun onBar(pageId: String, down: Int) {}

        /** The page follows the finger past its top by this many pixels; [released] when the finger lifts. */
        fun onPull(pageId: String, distance: Float, released: Boolean)
    }

    fun createPage(id: String, url: String, isPrivate: Boolean = false)

    /**
     * Brings a page back with the session history [saveState] returned, without loading it until it is selected.
     * Falls back to loading [url], as it does without a [state].
     */
    fun restorePage(id: String, url: String, title: String, state: ByteArray?)

    /** The page's session history and scroll position, for the next launch; null for a private page. */
    fun saveState(id: String): ByteArray?

    fun isPrivate(id: String): Boolean

    fun select(id: String?)

    fun load(id: String, url: String)

    /** Another app sent the address [id] was just told to load: where it redirects may open in an app, as after a tap. */
    fun onSentByApp(id: String, url: String) {}

    fun goBack(id: String)

    fun goForward(id: String)

    fun reload(id: String)

    fun stop(id: String)

    fun close(id: String)

    fun shutdown()

    /** Answers a dialog; ignored once it is gone. */
    fun answer(dialogId: String, response: PageDialogResponse)

    fun answer(authenticationId: String, response: PageAuthenticationResponse)

    fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean)

    /** Holds page dialogs back while the browser shows something of its own over the page. */
    fun setDialogsAllowed(allowed: Boolean)

    // Find on Page. Matches come through [find]'s callback until [stopFinding]; `current` counts from 1.
    fun find(id: String, query: String, onResult: (current: Int, total: Int, isFinal: Boolean) -> Unit)

    fun findNext(forward: Boolean)

    fun stopFinding()

    /** A picture of the page as it last drew, scaled to [width] pixels; null without one. */
    fun snapshot(id: String, area: Rect?, width: Int, completion: (Bitmap?) -> Unit)

    /**
     * A [snapshot] of the whole page that the main thread does not wait for: it comes a few frames later. Not for a page
     * that is about to give way to another.
     */
    fun picture(id: String, width: Int, completion: (Bitmap?) -> Unit) = snapshot(id, null, width, completion)

    /** Whether the page has drawn since it was selected; until then the view may show the one before it, or nothing. */
    fun hasDrawn(id: String): Boolean = true

    /** The icons the loaded page declares, best first. */
    fun iconUrls(id: String, completion: (List<String>) -> Unit)

    /**
     * What the loaded page says of itself as an app, its web app manifest included, for the core
     * (`coreWebAppInstallMetadata`). Null without a page that answers.
     */
    fun webApp(id: String, completion: (String?) -> Unit)

    /** Room the bars cover now; it moves while the bottom bar slides. */
    fun setInsets(insets: PageInsets)

    /** The least and the most room the bars take, which size the page's `lvh` and `svh`. */
    fun setInsetRange(minimum: PageInsets, maximum: PageInsets)

    /** Whether the engine can draw a page above the page's own top, behind the room [PageInsets.top] takes. */
    val canReachBehindTop: Boolean get() = false

    /** Draws the pages there, for an engine that can. Where a page stands, and what it knows of its size, stays as it is. */
    var reachesBehindTop: Boolean
        get() = false
        set(value) {}

    /** How far down the page is scrolled, in pixels; 0 from an engine that cannot tell. */
    fun scrollOffset(id: String): Int = 0

    /**
     * Whether the engine moves the bottom bar with its page and says so through [Listener.onBar]. The browser's bar then
     * only follows: two that each work out where it stands drift apart, and what a site fixes to the bottom with them.
     */
    val movesBar: Boolean get() = false

    /** Brings the whole bar back, for an engine that [movesBar]. */
    fun showBar(isAnimated: Boolean) {}

    /** Whether scrolling takes the bar down, for an engine that [movesBar]. */
    fun setBarCollapses(collapses: Boolean) {}

    /** How far the browser draws the page down while it is pulled to refresh. */
    fun setPullOffset(offset: Float)

    /** Whether two fingers closing would make the page smaller. If not, they open the tab switcher. */
    fun isZoomedIn(id: String): Boolean = true

    /** Whether the page has no use of its own for the two fingers on it now. A map zooms with them. */
    fun leavesPinch(id: String): Boolean = true

    /** 1 is the site's own size. */
    fun textZoom(id: String): Float

    fun setTextZoom(id: String, zoom: Float)

    fun prefersDesktopSite(id: String): Boolean

    /** What pages ask for from their next load on, where the person has not chosen. */
    fun setDesktopSitesByDefault(isDefault: Boolean) {}

    /** Switches the layout the tab asks for and reloads the page. */
    fun setPrefersDesktopSite(id: String, prefersDesktop: Boolean)

    /** Shows the page's article in place of the page, or the page again. */
    fun setReading(id: String, isReading: Boolean)

    fun pageText(id: String, completion: (PageText?) -> Unit)

    /** Puts translated strings in place of the ones [pageText] returned, from [start] on. */
    fun applyTranslation(id: String, start: Int, texts: List<String>)

    fun restoreOriginalText(id: String)

    /** Up to [limit] characters of the page's readable text, for a summary or a question the person asked. */
    fun readableText(id: String, limit: Int, completion: (String?) -> Unit)

    /**
     * The app that opened the window over itself. A page may lead back to it without a question: a sign-in there ends with
     * its address.
     */
    fun setClient(packageName: String?) {}

    /** Ends fullscreen if the page has it. */
    fun exitFullscreen(): Boolean

    /** Whether the selected page's video may go on in a small window when the person leaves the app. */
    fun setMiniPlayerAllowed(isAllowed: Boolean) {}

    fun print(id: String)

    /** Saves the PDF the page shows. */
    fun savePdf(id: String) {}

    /** Opens or closes the PDF viewer's own search. */
    fun findInPdf(id: String, isFinding: Boolean) {}

    /** The page behind a link of the selected page, live, for the link's menu. Null where the engine has no such thing. */
    fun previewLink(url: String): LinkPreview? = null
}

/** What a site's `display-mode` media feature says of the window its page is in. */
enum class PageDisplay { BROWSER, STANDALONE, FULLSCREEN }

/** A page that only shows: touches do not reach it. Whoever asked for it closes it, also after [keep]. */
interface LinkPreview {
    /** Transparent until the page has something to show. */
    val view: View

    /** The page as it shows now; null before it has drawn, and when a tab would not take it. */
    fun picture(): Bitmap?

    /** Runs [open], which opens the link in a tab; that tab takes this page instead of loading it again. */
    fun keep(open: () -> Unit)

    fun close()
}
