package com.levochkaa.openarc.gallery

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.net.Uri
import android.text.StaticLayout
import android.text.TextPaint
import android.view.View
import android.widget.FrameLayout
import android.widget.ScrollView
import androidx.activity.ComponentActivity
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withTranslation
import com.levochkaa.openarc.data.ArchiveException
import com.levochkaa.openarc.data.ArchivePage
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.data.WorkspaceState
import com.levochkaa.openarc.data.workspace.BrowserWorkspace
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.PageText
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import java.io.File
import java.util.UUID
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.openarc_core.CoreSessionStore
import uniffi.openarc_core.CoreTabArchiveCloseKind
import uniffi.openarc_core.CoreTabArchiveEntry
import uniffi.openarc_core.CoreTabPlacement
import uniffi.openarc_core.CoreTabSnapshot

/** The real workspace over painted pages and a profile written anew at each start. The switches show its failures. */
class FakeWorkspace private constructor(private val real: Workspace) : Workspace by real {
    var failsArchive = false

    /** Seconds each reading and change of the archive takes. */
    var archiveDelay = 0f

    /** Nothing can be changed, as while the profile is not read. The state stays as it was then. */
    var isLocked = false
        set(value) {
            field = value
            locked.value = real.state.value.copy(canEdit = false, canManageArchive = false)
        }
    private val locked = MutableStateFlow(real.state.value)

    override val state: StateFlow<WorkspaceState> get() = if (isLocked) locked else real.state

    override suspend fun deleteArchived(id: String): Boolean {
        delay((archiveDelay * 1000).toLong())
        return real.deleteArchived(id)
    }

    override suspend fun loadArchive(query: String, cursor: String?): ArchivePage {
        delay((archiveDelay * 1000).toLong())
        if (failsArchive) throw ArchiveException("The archive could not be loaded. Try again.", canRetry = true)
        return real.loadArchive(query, cursor)
    }

    /** Two Spaces with folders, five Favorites, a dozen tabs. The pages load at once meanwhile. */
    private suspend fun fill() {
        val pages = engine as FakePageEngine
        pages.isInstant = true
        val home = state.value.selectedSpaceId ?: checkNotNull(createSpace("Home", "house"))
        renameSpace(home, "Home")
        for (site in listOf("google.com", "mail.google.com", "youtube.com", "github.com", "figma.com")) add(site, PinTarget.Favorites)
        val reading = checkNotNull(createFolder("Reading", home))
        val recipes = checkNotNull(createFolder("Recipes", home, reading))
        add("en.wikipedia.org/wiki/Chromium_(web_browser)", PinTarget.Pinned(home, reading))
        add("theverge.com", PinTarget.Pinned(home, reading))
        add("seriouseats.com/the-best-slow-cooked-bolognese-sauce", PinTarget.Pinned(home, recipes))
        add("news.ycombinator.com", PinTarget.Pinned(home))
        add("maps.google.com", PinTarget.Pinned(home))
        val empty = checkNotNull(createFolder("Trips", home))
        setFolderExpanded(empty, false)
        add("open.spotify.com", PinTarget.Today(home))
        add("nytimes.com", PinTarget.Today(home))
        add("weather.com", PinTarget.Today(home))
        val work = checkNotNull(createSpace("Work", "briefcase"))
        selectSpace(work)
        val projects = checkNotNull(createFolder("Projects", work))
        add("linear.app", PinTarget.Pinned(work, projects))
        add("notion.so", PinTarget.Pinned(work, projects))
        add("calendar.google.com", PinTarget.Pinned(work))
        add("docs.google.com", PinTarget.Today(work))
        selectSpace(home)
        submit(TABS.first().let { "https://$it" })
        for (site in TABS.drop(1)) submitInNewTab("https://$site")
        selectTab(state.value.tabs[TABS.size - 3].id)
        pages.isInstant = false
    }

    private fun add(site: String, target: PinTarget) {
        submit("https://$site")
        pin(target)
    }

    companion object {
        private val TABS = listOf(
            "en.wikipedia.org/wiki/Octopus", "news.ycombinator.com", "github.com/zed-industries/zed", "youtube.com/watch?v=1",
            "developer.android.com/develop/ui/views", "theverge.com", "reddit.com/r/androiddev", "apple.com/iphone",
            "stripe.com/docs", "nytimes.com", "airbnb.com/s/Lisbon", "openarc.app",
        )

        /** `--es state empty` leaves out the Spaces, the tabs and the archive. Call [restore] on the result, once, before showing it. */
        suspend fun create(activity: ComponentActivity, engine: BrowserEngine, services: Services): FakeWorkspace {
            val folder = File(activity.filesDir, "MobileProfile")
            val isEmpty = activity.intent.getStringExtra("state") == "empty"
            if (!isWritten) {
                isWritten = true
                folder.deleteRecursively()
                folder.mkdirs()
                if (!isEmpty) writeArchive(File(folder, "OpenArc.sqlite").path)
            }
            val real = BrowserWorkspace.create(activity, null, engine, services.settings)
            return FakeWorkspace(real).apply {
                restore()
                if (!isEmpty && state.value.spaces.size < 2) fill()
                setActive(true)
            }
        }

        private var isWritten = false

        /** 120 closed tabs over four months, so the list has pages and every date group. */
        private fun writeArchive(path: String) = CoreSessionStore(path, "Space 1").use { store ->
            val now = System.currentTimeMillis() / 1000.0
            val sites = FakePage.TITLES.entries.toList()
            for (index in 0 until 120) {
                val (site, title) = sites[index % sites.size]
                val age = if (index < 6) index * 1_800.0 else (index - 5) * (index - 5) * 800.0
                val tab = CoreTabSnapshot(
                    id = UUID.randomUUID().toString(), urlString = "https://$site", pinnedUrlString = null, userTitleOverride = null,
                    placement = CoreTabPlacement.TEMPORARY, spaceId = null, pinnedFolderId = null, pinnedSiblingRank = null,
                    lastActivityTimestamp = now - age - 60, pageTitle = title, systemImageName = null,
                )
                val kind = if (index % 7 == 3) CoreTabArchiveCloseKind.AUTOMATIC else CoreTabArchiveCloseKind.MANUAL
                store.saveMobileTabs(
                    emptyList(), emptyList(), CoreTabArchiveEntry(UUID.randomUUID().toString(), tab, now - age - 60, title, kind), null,
                )
            }
        }
    }
}

/** A site as a picture: its color, its title and lines of text, tall enough to scroll. `#dark` in the address turns it black. */
@SuppressLint("ViewConstructor")
class FakePage(context: Context, var url: String) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val text = TextPaint(Paint.ANTI_ALIAS_FLAG)

    val color: Int get() = color(host)

    private val host: String get() = Uri.parse(url).host.orEmpty()

    val title: String get() = title(url)

    override fun onMeasure(widthSpec: Int, heightSpec: Int) = setMeasuredDimension(MeasureSpec.getSize(widthSpec), dp(3000))

    override fun onDraw(canvas: Canvas) {
        val isDark = url.endsWith("#dark")
        canvas.drawColor(if (isDark) Color.BLACK else Color.WHITE)
        paint.color = color
        canvas.drawRect(0f, 0f, width.toFloat(), dp(260f), paint)
        val room = width - dp(40)
        line(canvas, title, 28f, Color.WHITE, dp(120f), room)
        line(canvas, host, 15f, 0xCCFFFFFF.toInt(), dp(90f), room)
        var y = dp(290f)
        var index = 0
        while (y < height - dp(200)) {
            if (index % 4 == 1) {
                paint.color = ColorUtils.blendARGB(color, Color.WHITE, 0.55f + index % 3 * 0.12f)
                canvas.drawRoundRect(dp(20f), y, width - dp(20f), y + dp(180f), dp(12f), dp(12f), paint)
                y += dp(204f)
            } else {
                y += line(canvas, BODY, 17f, if (isDark) 0xFFCCCCCC.toInt() else 0xFF333333.toInt(), y, room) + dp(24f)
            }
            index++
        }
    }

    private fun line(canvas: Canvas, value: String, size: Float, ink: Int, y: Float, room: Int): Float {
        text.textSize = dp(size)
        text.color = ink
        val layout = StaticLayout.Builder.obtain(value, 0, value.length, text, maxOf(1, room)).build()
        canvas.withTranslation(dp(20f), y) { layout.draw(this) }
        return layout.height.toFloat()
    }

    companion object {
        const val BODY = "The octopus has eight arms, three hearts and a brain wrapped around its throat. Most of its neurons sit in " +
            "the arms, which taste what they touch and decide small things on their own."

        val TITLES = linkedMapOf(
            "google.com" to "Google",
            "mail.google.com" to "Inbox (3) – Gmail",
            "youtube.com" to "YouTube",
            "github.com" to "GitHub",
            "figma.com" to "Figma",
            "en.wikipedia.org/wiki/Chromium_(web_browser)" to "Chromium (web browser) – Wikipedia",
            "en.wikipedia.org/wiki/Octopus" to "Octopus – Wikipedia",
            "theverge.com" to "The Verge",
            "seriouseats.com/the-best-slow-cooked-bolognese-sauce" to "The Best Slow-Cooked Bolognese Sauce Recipe You Will Ever Make at Home",
            "news.ycombinator.com" to "Hacker News",
            "maps.google.com" to "Google Maps",
            "open.spotify.com" to "Spotify – Web Player",
            "nytimes.com" to "The New York Times – Breaking News, US News, World News and Videos",
            "weather.com" to "Weather",
            "linear.app" to "Linear",
            "notion.so" to "Notion",
            "calendar.google.com" to "Google Calendar",
            "docs.google.com" to "Quarterly plan – Google Docs",
            "github.com/zed-industries/zed" to "zed-industries/zed: Code at the speed of thought",
            "youtube.com/watch?v=1" to "An hour of rain on a tent – YouTube",
            "developer.android.com/develop/ui/views" to "Views | Android Developers",
            "reddit.com/r/androiddev" to "r/androiddev",
            "apple.com/iphone" to "iPhone – Apple",
            "stripe.com/docs" to "Stripe Documentation",
            "airbnb.com/s/Lisbon" to "Lisbon stays – Airbnb",
            "openarc.app" to "OpenArc",
        )

        fun color(host: String) = Color.HSVToColor(floatArrayOf((host.hashCode() and 0xFFFF) % 360f, 0.55f, 0.75f))

        fun title(url: String): String {
            val site = url.removePrefix("https://").removePrefix("www.").trimEnd('/')
            return TITLES[site] ?: Uri.parse(url).host ?: url
        }
    }
}

/** Pages painted by [FakePage]. An address with `fail` in it shows an error. */
class FakePageEngine(private val context: Context) : PageEngine {
    private inner class Page(val id: String, val isPrivate: Boolean) {
        val history = mutableListOf<String>()
        var index = -1
        var state = PageState()
        var zoom = 1f
        var prefersDesktop = false
        var load: Runnable? = null
        val picture = FakePage(context, "about:blank")
        val scroller = ScrollView(context).apply {
            isVerticalScrollBarEnabled = false
            addView(picture)
            setOnScrollChangeListener { _, _, y, _, _ ->
                listener?.onScroll(this@Page.id, PageScroll(y, picture.height, height, isTouching = true))
            }
        }

        fun open(url: String, isNew: Boolean = true) {
            if (isNew) {
                while (history.lastIndex > index) history.removeAt(history.lastIndex)
                history += url
                index++
            }
            picture.url = url
            picture.invalidate()
            scroller.scrollTo(0, 0)
            change { PageState(url, isLoading = true, progress = 0.1f, canGoBack = index > 0, canGoForward = index < history.lastIndex) }
            load?.let(view::removeCallbacks)
            if (isInstant) return finish()
            step(0.35f, 150) { step(0.75f, 250) { step(1f, 350, ::finish) } }
        }

        private fun step(progress: Float, wait: Long, next: () -> Unit) {
            load = Runnable {
                change { it.copy(progress = progress) }
                next()
            }.also { view.postDelayed(it, wait) }
        }

        fun finish() {
            load?.let(view::removeCallbacks)
            val error = if ("fail" !in picture.url) null else PageError(PageError.Kind.NAME_NOT_RESOLVED)
            change {
                it.copy(
                    title = picture.title, isLoading = false, progress = 1f, error = error, topColor = picture.color,
                    backgroundColor = Color.WHITE, canRead = "wikipedia" in picture.url,
                )
            }
        }

        fun change(new: (PageState) -> PageState) {
            state = new(state)
            listener?.onState(id, state)
        }
    }

    /** Pages finish loading in the call that starts them. */
    var isInstant = false

    private val pages = mutableMapOf<String, Page>()
    private var selected: Page? = null
    private var findQuery = ""
    private var findIndex = 0
    private var onFind: ((Int, Int, Boolean) -> Unit)? = null

    override val view = FrameLayout(context).apply { setBackgroundColor(Color.WHITE) }

    override var listener: PageEngine.Listener? = null

    override fun createPage(id: String, url: String, isPrivate: Boolean) {
        pages[id] = Page(id, isPrivate).apply { open(url) }
    }

    override fun restorePage(id: String, url: String, title: String, state: ByteArray?) = createPage(id, url)

    override fun saveState(id: String): ByteArray? = pages[id]?.takeIf { !it.isPrivate }?.let { ByteArray(1) }

    override fun isPrivate(id: String) = pages[id]?.isPrivate == true

    override fun select(id: String?) {
        val page = pages[id]
        if (page === selected) return
        view.removeAllViews()
        selected = page
        page?.let { view.addView(it.scroller, frame()) }
    }

    override fun load(id: String, url: String) {
        pages[id]?.open(url)
    }

    override fun goBack(id: String) = go(id, -1)

    override fun goForward(id: String) = go(id, 1)

    private fun go(id: String, by: Int) {
        val page = pages[id] ?: return
        val url = page.history.getOrNull(page.index + by) ?: return
        page.index += by
        page.open(url, isNew = false)
    }

    override fun reload(id: String) {
        pages[id]?.let { it.open(it.picture.url, isNew = false) }
    }

    override fun stop(id: String) {
        pages[id]?.finish()
    }

    override fun close(id: String) {
        val page = pages.remove(id) ?: return
        page.load?.let(view::removeCallbacks)
        if (page === selected) select(null)
    }

    override fun shutdown() = pages.keys.toList().forEach(::close)

    override fun answer(dialogId: String, response: PageDialogResponse) {}

    override fun answer(authenticationId: String, response: PageAuthenticationResponse) {}

    override fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean) {}

    override fun setDialogsAllowed(allowed: Boolean) {}

    /** Every query of two letters or more is on the page seven times. */
    override fun find(id: String, query: String, onResult: (Int, Int, Boolean) -> Unit) {
        findQuery = query
        findIndex = 0
        onFind = onResult
        reportFind()
    }

    override fun findNext(forward: Boolean) {
        findIndex = (findIndex + if (forward) 1 else MATCHES - 1) % MATCHES
        reportFind()
    }

    private fun reportFind() {
        val total = if (findQuery.length < 2) 0 else MATCHES
        onFind?.invoke(if (total == 0) 0 else findIndex + 1, total, true)
    }

    override fun stopFinding() {
        onFind = null
    }

    override fun snapshot(id: String, area: Rect?, width: Int, completion: (Bitmap?) -> Unit) {
        val scroller = pages[id]?.scroller
        val shown = area ?: Rect(0, 0, view.width, view.height)
        if (scroller == null || shown.isEmpty || width <= 0) return completion(null)
        if (scroller.width == 0) {
            scroller.measure(
                View.MeasureSpec.makeMeasureSpec(view.width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(view.height, View.MeasureSpec.EXACTLY),
            )
            scroller.layout(0, 0, view.width, view.height)
        }
        val scale = width / shown.width().toFloat()
        val bitmap = createBitmap(width, maxOf(1, (shown.height() * scale).toInt()))
        val canvas = Canvas(bitmap)
        canvas.scale(scale, scale)
        canvas.translate(-shown.left.toFloat(), -shown.top.toFloat())
        scroller.draw(canvas)
        completion(bitmap)
    }

    override fun webApp(id: String, completion: (String?) -> Unit) = completion(null)

    override fun iconUrls(id: String, completion: (List<String>) -> Unit) = completion(emptyList())

    override fun setInsets(insets: PageInsets) = view.setPadding(insets.left, 0, insets.right, 0)

    override fun setInsetRange(minimum: PageInsets, maximum: PageInsets) {}

    override fun setPullOffset(offset: Float) {}

    override fun textZoom(id: String) = pages[id]?.zoom ?: 1f

    override fun setTextZoom(id: String, zoom: Float) {
        pages[id]?.zoom = zoom
    }

    override fun isZoomedIn(id: String) = false

    override fun prefersDesktopSite(id: String) = pages[id]?.prefersDesktop == true

    override fun setPrefersDesktopSite(id: String, prefersDesktop: Boolean) {
        pages[id]?.prefersDesktop = prefersDesktop
        reload(id)
    }

    override fun setReading(id: String, isReading: Boolean) {
        pages[id]?.change { it.copy(isReading = isReading) }
    }

    override fun pageText(id: String, completion: (PageText?) -> Unit) =
        completion(pages[id]?.let { PageText(listOf(it.picture.title, FakePage.BODY), "en") })

    override fun applyTranslation(id: String, start: Int, texts: List<String>) {
        pages[id]?.change { it.copy(isTranslated = true) }
    }

    override fun restoreOriginalText(id: String) {
        pages[id]?.change { it.copy(isTranslated = false) }
    }

    override fun readableText(id: String, limit: Int, completion: (String?) -> Unit) =
        completion(pages[id]?.let { "${it.picture.title}\n${FakePage.BODY}".take(limit) })

    override fun exitFullscreen() = false

    override fun print(id: String) {}

    private companion object {
        const val MATCHES = 7
    }
}
