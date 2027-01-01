package com.levochkaa.openarc.engine.page

import android.os.SystemClock

/**
 * What began the page's way to an address: a tap, a link from another app, or neither. The redirects that follow, the
 * server's and a page's own, belong to it, as a link often leads through a page that only counts the click.
 */
class LinkChain(private val now: () -> Long = SystemClock::elapsedRealtime) {
    private var isFromLink = false
    private var start = 0L

    /** The address another app sent, whose load by the browser is still to come or was this way's first. */
    private var sentUrl: String? = null
    private var isSentNext = false
    private var hasLeft = false
    private var leftAt = 0L

    /** Another app sent the address the browser loads next. */
    fun onSent(url: String) {
        sentUrl = url
        isSentNext = true
        begin(isFromLink = true)
    }

    /** The browser loads something of its own or the person's. */
    fun onLoad() {
        sentUrl = null
        isSentNext = false
        begin(isFromLink = false)
    }

    /** The page goes somewhere. [isByPage]: not typed or opened by the browser. */
    fun onNavigation(isByPage: Boolean, isUserAction: Boolean, isRedirect: Boolean, isHistory: Boolean = false) {
        val isSent = isSentNext && !isByPage && !isRedirect && !isHistory
        isSentNext = false
        when {
            isHistory -> onLoad()
            isRedirect -> Unit
            isSent -> begin(isFromLink = true)
            !isByPage -> onLoad()
            // Shortly after a tap a page's script still passes for the person, who is in the app by then.
            isUserAction && !(hasLeft && now() - leftAt <= LEAVING_MILLIS) -> {
                sentUrl = null
                begin(isFromLink = true)
            }
        }
    }

    /** An app opened. What the page tries next, as its store page, is for a person without that app. */
    fun onLeft() {
        hasLeft = true
        leftAt = now()
    }

    private fun begin(isFromLink: Boolean) {
        hasLeft = false
        this.isFromLink = isFromLink
        start = now()
    }

    /** Whether the person's tap or another app's link led here. A page left alone for longer goes by itself. */
    val isByPerson: Boolean get() = isFromLink && !hasLeft && !isOver

    /** Whether that has opened an app already. */
    val hasJustLeft: Boolean get() = hasLeft && !isOver

    private val isOver get() = now() - start > TIMEOUT_MILLIS

    /** What another app sent, when that led here. The app chose the browser for it. */
    val sent: String? get() = sentUrl?.takeIf { isFromLink }

    private companion object {
        /** As in Chrome. */
        const val TIMEOUT_MILLIS = 15_000L
        const val LEAVING_MILLIS = 2_000L
    }
}
