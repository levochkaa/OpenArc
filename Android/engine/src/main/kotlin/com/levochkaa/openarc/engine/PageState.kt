package com.levochkaa.openarc.engine

/** What a tab's page shows, as the last event of its engine reported it. Colors are opaque ARGB. */
data class PageState(
    val url: String? = null,
    /** An empty document another page opened and may have written into: `about:blank` is the truth about it. */
    val isScripted: Boolean = false,
    val title: String = "",
    val isLoading: Boolean = false,
    /** 0 to 1. */
    val progress: Float = 0f,
    val canGoBack: Boolean = false,
    val canGoForward: Boolean = false,
    val error: PageError? = null,
    /** The color the page asks the browser's chrome to take (`theme-color`). */
    val themeColor: Int? = null,
    /** The page's own background. */
    val backgroundColor: Int? = null,
    /** The background of a header the page pins to its top edge, while it is there. */
    val topColor: Int? = null,
    /** The background of the section under the bar, whatever photo lies on it. */
    val bottomColor: Int? = null,
    /**
     * The background of what ends where the bar begins: a footer, a viewer over the whole page, or a site that scrolls only
     * a part of itself.
     */
    val edgeColor: Int? = null,
    /** A frame ends there, whose color only a picture of the page tells. */
    val endsInFrame: Boolean = false,
    /** The page keeps its size: two fingers on it are the page's own. */
    val forbidsZoom: Boolean = false,
    /** The page has no use of its own for the two fingers on it now. Only from an engine that asks the page. */
    val leavesPinch: Boolean = false,
    /** The loaded page reads like an article. Reader Mode is offered on every web page; extensions ask for this. */
    val canRead: Boolean = false,
    val isReading: Boolean = false,
    val isTranslated: Boolean = false,
    /** A PDF file, shown by a viewer: it has no text to read, translate or resize as a page. */
    val isPdf: Boolean = false,
    /** The PDF viewer has a search. */
    val canFindInPdf: Boolean = true,
    /** The PDF viewer's own search is open. */
    val isFindingInPdf: Boolean = false,
    /** The page plays sound, so its tab must not be put to sleep. */
    val isPlayingAudio: Boolean = false,
) {
    /** The color of the status bar above the page. */
    val statusColor: Int? get() = topColor ?: themeColor ?: backgroundColor

    /** The color the bar stands on: a low footer's goes on under it, though the section above the footer is another. */
    val barColor: Int? get() = edgeColor ?: bottomColor

    /**
     * How much of the strip under the status bar, [height] pixels, keeps [statusColor] with the page scrolled by [offset]
     * where the page can show behind it: all of it over a pinned header, else what the page has not reached yet.
     */
    fun statusGap(height: Int, offset: Int): Int = if (topColor != null) height else (height - offset).coerceIn(0, height)
}

/** Why the page did not load. The browser has words for every kind; [detail] tells more about [Kind.CERTIFICATE] and [Kind.OTHER]. */
data class PageError(
    val kind: Kind,
    val detail: String = "",
    val code: Int = 0,
    /** Comes a moment after a [Kind.CERTIFICATE] error, from an engine that can tell. */
    val certificate: ServerCertificate? = null,
) {
    enum class Kind {
        OFFLINE, NAME_NOT_RESOLVED, TIMED_OUT, CONNECTION, CERTIFICATE,

        /** The site has no HTTPS while [BrowserEngine.setHttpsOnly] asks for it. */
        INSECURE,

        /** No app and no part of the browser opens such an address. */
        UNSUPPORTED,
        CRASHED, OTHER,
    }
}

/** The page's text for translation, one string per text node, and the document's declared language. */
data class PageText(val texts: List<String>, val language: String)

/** Room the browser's own bars cover at the page's edges, in pixels. */
data class PageInsets(val left: Int = 0, val top: Int = 0, val right: Int = 0, val bottom: Int = 0)

/** Where the page is scrolled, in pixels. [overscroll] is how far it is pulled down past its top. */
data class PageScroll(val offset: Int, val range: Int, val extent: Int, val isTouching: Boolean) {
    val atTop: Boolean get() = offset <= 0
}
