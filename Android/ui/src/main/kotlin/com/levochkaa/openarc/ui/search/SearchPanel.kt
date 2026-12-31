package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Path
import android.graphics.RectF
import android.view.Gravity
import android.view.View
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.Scroller
import android.widget.TextView
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.RecyclerView
import com.levochkaa.openarc.data.SearchCandidate
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.search.AddressResolver
import com.levochkaa.openarc.data.search.AiSearch
import com.levochkaa.openarc.data.search.RemovedSuggestions
import com.levochkaa.openarc.data.search.SearchEngine
import com.levochkaa.openarc.data.search.SearchList
import com.levochkaa.openarc.data.search.SearchSuggestions
import com.levochkaa.openarc.data.search.SearchSuggestions.Kind
import com.levochkaa.openarc.data.search.WebSuggestions
import com.levochkaa.openarc.ui.kit.addForAccessibility
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.onWindowFocus
import com.levochkaa.openarc.ui.kit.showKeyboard
import com.levochkaa.openarc.ui.kit.sp
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.shell.BarPanel
import com.levochkaa.openarc.ui.shell.PLUS_SHARE
import com.levochkaa.openarc.ui.shell.SearchHost
import com.levochkaa.openarc.ui.shell.mix
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.launch
import uniffi.openarc_core.CoreSiteSearch

/**
 * Search over the bar: the address field, which starts as the bar's New Tab capsule, and under it the pages the browser
 * has, what the engine suggests and the page's commands. One per window.
 */
@SuppressLint("ViewConstructor")
class SearchPanel(context: Context, private val shell: Shell) : FrameLayout(context), BarPanel {
    override val view: View get() = this

    var host: SearchHost? = null

    /** What the person typed, without the part the field filled in. */
    private val typedText: String get() = slotQuery ?: content.field.typedText

    /** The eyes are on. The shell opens the window's next search the same way. */
    val isPrivate: Boolean get() = content.isIncognito

    private val services = shell.services
    private val settings = services.settings
    private val scope = context.activity.lifecycleScope
    private val commands = PageCommands.of(context, shell)
    private val removed = RemovedSuggestions(settings)
    private val web = WebSuggestions(scope) { if (slot == 0) refresh(completes = false, asks = false) }

    /** Darkens the panel while Incognito is on. */
    private val shade = View(context).apply { setBackgroundColor(0x91000000.toInt()) }
    private val note = TextView(context).apply {
        setText(R.string.oa_youre_browsing_incognito)
        setTextColor(0x80FFFFFF.toInt())
        gravity = Gravity.CENTER
        themed { font(20f, 500) }
    }
    private val capsule = BarCapsule(context)
    private val content = SearchField(context, shell)
    private val field = content.field
    private val list = SuggestionList(context, services.favicons)
    private val strip = SlotStrip(context, list, field)

    /** Holds the list from the field's middle down with the capsule cut out: rows pass behind it and never through it. */
    private val clip = object : FrameLayout(context) {
        private val hole = Path()

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            super.onLayout(changed, left, top, right, bottom)
            val radius = capsule.measuredHeight / 2f
            hole.rewind()
            hole.addRoundRect(
                dp(MARGIN.toFloat()), -radius, width - dp(MARGIN.toFloat()), radius, radius, radius, Path.Direction.CW,
            )
        }

        override fun dispatchDraw(canvas: Canvas) {
            val before = canvas.save()
            canvas.clipOutPath(hole)
            super.dispatchDraw(canvas)
            canvas.restoreToCount(before)
        }
    }

    private var found = SearchList.EMPTY
    private var pages = emptyList<SearchCandidate>()
    private var archived = emptyList<SearchCandidate>()
    private var offered: CoreSiteSearch? = null

    /** The slot in the field, and the typed text while it is not slot 0. */
    private var slot = 0
    private var slotQuery: String? = null
    private var share = 1f
    private var seat = 1f
    private var mood = 0f
    private var isDark = true
    private var watch: Job? = null
    private var icons: Job? = null
    private var archiveSearch: Job? = null
    private var archiveQuery = ""

    private val isIncognito get() = content.isIncognito

    /** The person turned Incognito on; it lasts while the window is open. */
    private var staysIncognito = false

    /** What may stand in the field the next time: a private text never comes back in a search that is not. */
    val textToKeep: String get() = typedText.takeIf { it.isNotBlank() && isIncognito == staysIncognito }.orEmpty()
    private val aiFirst get() = found.assistant != null && settings.askAIFirst.value
    private val fieldHeight get() = max(dp(46), (context.sp(19f) * 1.3f).roundToInt() + dp(20))

    init {
        clipChildren = false
        checkId = "browser.searchPanel"
        list.checkId = "browser.searchSuggestions"
        capsule.addView(content, frame())
        clip.addView(list, frame())
        for (view in listOf(shade, note, clip, capsule, strip)) addView(view)
        content.onSiteRemoved = { changeSite(null) }
        content.onIncognito = {
            stopWheel()
            content.setIncognito(!isIncognito, isAnimated = true)
            staysIncognito = isIncognito
            host?.onIncognito()
            refresh(completes = false)
        }
        content.onClear = {
            content.mic.stop()
            field.requestFocus()
            fill("")
        }
        content.onMood = ::showMood
        field.onEdit = ::edited
        field.onGo = ::go
        field.onDeleteEmpty = { if (content.site != null) changeSite(null) }
        field.onTab = { offered?.let { changeSite(it) } != null }
        field.onArrow = ::turnWheel
        list.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(view: RecyclerView, dx: Int, dy: Int) = wheelMoved()

            override fun onScrollStateChanged(view: RecyclerView, state: Int) {
                if (state == RecyclerView.SCROLL_STATE_IDLE) wheelStopped()
            }
        })
        list.onFlingListener = object : RecyclerView.OnFlingListener() {
            override fun onFling(velocityX: Int, velocityY: Int): Boolean = flingWheel(velocityY)
        }
        showMood(0f)
        themed { turn(context.isNight) }
    }

    // The seam

    /** Fills the field and lists what fits it, without the keyboard. [replacesPage]: Go opens in the selected tab. */
    fun prepare(text: String, replacesPage: Boolean, isPrivate: Boolean) {
        slot = 0
        slotQuery = null
        archived = emptyList()
        archiveQuery = ""
        content.setSite(null, isAnimated = false)
        field.replaceText(if (replacesPage && text == Tab.BLANK_URL) "" else text)
        content.setIncognito(isPrivate || staysIncognito, isAnimated = false)
        pages = shell.workspace.searchCandidates()
        refresh(completes = false)
        content.update(isAnimated = false)
        list.scrollToPosition(0)
        watch?.cancel()
        watch = scope.launch {
            // A page that loads changes its state many times; only what the rows show counts.
            shell.workspace.state.distinctUntilChangedBy { state -> state.tabs.map { it.url to it.title } to state.sidebar }.collect {
                pages = shell.workspace.searchCandidates()
                if (slot == 0) refresh(completes = false, asks = false)
            }
        }
        icons?.cancel()
        icons = scope.launch { services.favicons.changes.collect(list::reloadIcons) }
    }

    /** The keyboard comes up, and what the field holds is selected. */
    fun focus() {
        field.showKeyboard()
        if (field.length() > 0) field.post { field.selectAll() }
    }

    /** The keyboard comes back to a field that keeps its caret. */
    fun refocus() = field.showKeyboard()

    fun startDictation() {
        onWindowFocus { if (isAttachedToWindow) content.mic.start() }
    }

    override fun setCapsule(frame: RectF, isBarDark: Boolean) {
        capsule.setCapsule(frame, isBarDark)
        turn(context.isNight)
    }

    override fun moveCapsule(frame: RectF) = capsule.moveCapsule(frame)

    override val capsuleMiddle: Float get() = capsule.top + capsule.frame.centerY()

    override fun setSource(isBare: Boolean, title: String?, isInsecure: Boolean) {
        capsule.isBare = isBare
        capsule.title = title
        capsule.isInsecure = isInsecure
    }

    override fun setPlusShift(shift: Float) {
        capsule.plusShift = shift
    }

    override fun setLift(seat: Float, glass: Float) {
        this.seat = seat
        capsule.setLift(seat, glass)
    }

    /** The field starts as the page menu's address row, until [endTurn]. */
    internal fun startAs(row: RowOrigin) {
        capsule.origin = row
    }

    /** From here the field goes into the bar like any other. */
    fun endTurn() {
        capsule.origin = null
    }

    /** How far the name in the field's address is from the field's start; null when a long address does not show it. */
    private fun nameMiddle(name: String): Float? {
        val layout = field.layout ?: return null
        val at = field.text?.indexOf(name)?.takeIf { it >= 0 && name.isNotEmpty() } ?: return null
        val middle = (layout.getPrimaryHorizontal(at) + layout.getPrimaryHorizontal(at + name.length)) / 2 - field.scrollX
        return (field.left + field.totalPaddingLeft + middle).takeIf { middle > 0 && middle < field.width }
    }

    override fun setBarDark(isDark: Boolean) {
        capsule.isBarDark = isDark
    }

    /** The panel has the system's look, whatever the page's is. */
    private fun turn(isDark: Boolean) {
        if (this.isDark == isDark) return
        this.isDark = isDark
        list.ink = SearchInk(if (isDark) 1f else 0f)
        showMood(mood)
    }

    override fun setShare(share: Float) {
        this.share = share
        // The plus is gone before the field's text comes in.
        capsule.setShare(share, plusAlpha = (1 - share / PLUS_SHARE).coerceIn(0f, 1f))
        content.translationX = capsule.frame.left
        content.translationY = capsule.frame.centerY() - capsule.height / 2f
        val row = capsule.origin
        if (row == null) {
            content.alpha = ((share - 0.25f) / 0.45f).coerceIn(0f, 1f)
        } else {
            // The row's name goes to its place in the whole address, which comes in around it.
            val middle = nameMiddle(row.name)
            capsule.titleShift = if (middle == null) 0f else middle - capsule.width / 2f
            if (middle != null) content.translationX += (row.nameMiddle - row.frame.left - middle) * (1 - share)
            content.alpha = ((share - 0.05f) / 0.3f).coerceIn(0f, 1f)
        }
        applyAlphas()
    }

    override fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean): Boolean =
        // The list hands the panel what it does not scroll by itself.
        isIncognito || y < capsule.bottom || x < clip.left || x > clip.right

    override fun onClosed() {
        content.mic.stop()
        stopWheel()
        for (job in listOf(watch, icons, archiveSearch)) job?.cancel()
        web.request(null)
    }

    // Layout

    override fun addChildrenForAccessibility(out: ArrayList<View>) = out.addForAccessibility(capsule, note, clip)

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val edges = context.window.edges
        val fieldWidth = min(edges.columnEnd(width) - edges.bars.left - dp(MARGIN) * 2, dp(MAX_WIDTH))
        val fieldHeight = fieldHeight
        capsule.measure(exactly(fieldWidth), exactly(fieldHeight))
        strip.measure(exactly(field.measuredWidth), exactly(fieldHeight))
        shade.measure(exactly(width), exactly(height))
        note.measure(exactly(fieldWidth), exactly(max(0, height - listTop - fieldHeight / 2)))
        val listHeight = max(0, height - listTop)
        val lines = (context.sp(17f) + context.sp(13f)) * 1.2f
        val isShort = resources.configuration.screenHeightDp < 480
        list.rowHeight = max(dp(if (isShort) SHORT_ROW else ROW), lines.roundToInt() + dp(if (isShort) 6 else 14))
        val bottom = list.bottomRoom(listHeight)
        val top = fieldHeight / 2 + dp(6)
        if (list.paddingTop != top || list.paddingBottom != bottom) list.setPadding(0, top, 0, bottom)
        clip.measure(exactly(fieldWidth + dp(MARGIN) * 2), exactly(listHeight))
    }

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(size, MeasureSpec.EXACTLY)

    /** The list starts at the field's middle. */
    private val listTop get() = dp(FIELD_TOP) + fieldHeight / 2

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val edges = context.window.edges
        val x = (edges.bars.left + edges.columnEnd(width) - capsule.measuredWidth) / 2
        shade.layout(0, 0, width, height)
        capsule.layout(x, dp(FIELD_TOP), x + capsule.measuredWidth, dp(FIELD_TOP) + capsule.measuredHeight)
        clip.layout(x - dp(MARGIN), listTop, x - dp(MARGIN) + clip.measuredWidth, listTop + clip.measuredHeight)
        note.layout(x, capsule.bottom, x + note.measuredWidth, capsule.bottom + note.measuredHeight)
        val text = x + content.left + field.left
        strip.layout(text, capsule.top, text + field.measuredWidth, capsule.bottom)
        setShare(share)
    }

    private fun showMood(mood: Float) {
        this.mood = mood
        val ink = SearchInk(if (isDark) 1f else mood)
        content.ink = ink
        capsule.fill = mix(ink.field, 0x21FFFFFF, mood)
        capsule.border = ink.border
        capsule.seatFill = ink.seat
        capsule.glyphOnPanel = ink.text
        clip.isVisible = mood < 1f
        note.isVisible = mood > 0f
        applyAlphas()
    }

    private fun applyAlphas() {
        // The list leaves with the panel, below the screen's edge; only what would be left of it there fades.
        // A panel out of the floating bar starts narrower than its rows, which wait until they fit.
        // Out of the page menu they wait for its rows to go.
        val open = (if (capsule.origin != null) (share - 0.45f) / 0.4f else if (capsule.isBare) seat * 2 - 1 else share / 0.125f).coerceIn(0f, 1f)
        shade.alpha = mood
        clip.alpha = open * (1 - mood)
        note.alpha = open * mood
    }

    // The list

    /**
     * Lists what fits the typed text. While typing goes on at the end it also fills in the rest of a known host, which
     * the next keystroke replaces.
     */
    private fun refresh(completes: Boolean, asks: Boolean = true) {
        val typed = typedText
        val query = typed.trim()
        val site = content.site
        offered = if (isIncognito || site != null) null else services.siteSearches.match(typed)
        val ai = if (isIncognito || site != null) AiSearch.OFF else AiSearch.current(settings)
        // A private query and another engine's go nowhere before Go.
        val asksWeb = !isIncognito && site == null && SearchEngine.current(settings) == SearchEngine.GOOGLE &&
            !(ai != AiSearch.OFF && settings.askAIFirst.value)
        if (asks) {
            web.request(if (asksWeb) typed else null)
            searchArchive(if (isIncognito || site != null) "" else query)
        }
        val known = pages.mapTo(HashSet()) { it.url }
        found = SearchList.of(
            typed, pages + archived.filter { it.url !in known }, if (asksWeb) web.of(query) else emptyList(), ai, offered, site,
        )
        list.rows = buildList {
            if (typed.isEmpty() && site == null && !isIncognito) ClipboardOffer.find(context)?.let { add(clipboardRow(it)) }
            found.rows.forEachIndexed { index, row -> add(suggestionRow(index, row, query)) }
            if (!isIncognito && site == null) PageCommands.matching(query, commands.all()).forEach { command ->
                add(SuggestionRow(command.title, symbol = command.symbol) { command.run(it) })
            }
        }
        requestLayout()
        val completion = found.completion?.takeIf { typed.isNotEmpty() && it.startsWith(typed.lowercase()) }?.drop(typed.length)
        if (completes && field.isTypingAtEnd && !field.isConverting && !content.mic.isListening) {
            field.showCompletion(completion)
        } else if (field.completion != null && field.completion != completion) {
            // What shows no longer completes the typed text.
            field.showCompletion(null)
        }
    }

    private fun searchArchive(query: String) {
        if (query == archiveQuery) return
        archiveQuery = query
        archiveSearch?.cancel()
        if (query.isEmpty()) {
            archived = emptyList()
            return
        }
        archiveSearch = scope.launch {
            delay(80)
            archived = shell.workspace.searchArchive(query)
            if (slot == 0) refresh(completes = false, asks = false)
        }
    }

    private fun clipboardRow(offer: ClipboardOffer) = SuggestionRow(
        context.getString(if (offer.isLink) R.string.oa_open_link else R.string.oa_browser_context_paste),
        context.getString(R.string.oa_browser_site_setting_clipboard), "doc.on.clipboard",
    ) {
        val text = offer.read(context)
        if (text == null) refresh(completes = false) else host?.submit(text, isIncognito)
    }

    private fun suggestionRow(index: Int, row: SearchSuggestions.Row, query: String): SuggestionRow {
        val kind = row.kind
        val isTypedSearch = index == found.searchIndex && found.assistant != null
        val engine = SearchEngine.current(settings)
        val note = if (!isTypedSearch) null else if (aiFirst) context.getString(engine.title) else {
            context.getString(R.string.oa_browser_command_bar_ask_ai, found.assistant?.title(context))
        }
        val choose = { _: View -> choose(index) }
        return when (kind) {
            is Kind.Offer -> SuggestionRow(
                context.getString(R.string.oa_browser_command_bar_site_search_offer, kind.site.name),
                context.getString(R.string.oa_tap_or_press_space_twice), "magnifyingglass", slotText = typedText, onClick = choose,
            )
            is Kind.Site -> SuggestionRow(
                row.title, context.getString(R.string.oa_browser_command_bar_site_search_offer, kind.site.name),
                iconPage = row.iconPage, slotText = row.title, onClick = choose,
            )
            is Kind.Address ->
                SuggestionRow(row.title, row.subtitle, iconPage = row.iconPage, slotText = kind.url, onClick = choose)
            is Kind.Search -> SuggestionRow(
                row.title, row.subtitle, if (isTypedSearch && !aiFirst) "sparkles" else "magnifyingglass",
                iconPage = if (isTypedSearch && aiFirst) engine.url("") else null, note = note,
                typedLength = if (row.title.length > query.length && row.title.startsWith(query, ignoreCase = true)) query.length else 0,
                slotText = kind.query,
                // Holding a suggested search puts it in the field to go on typing.
                onHold = if (kind.query == query) null else ({ fill(kind.query) }), onClick = choose,
            )
            is Kind.Page -> SuggestionRow(
                row.title, row.subtitle, iconPage = row.iconPage,
                slotText = row.iconPage?.removePrefix("https://")?.removePrefix("http://") ?: row.title,
                onHold = { view -> showPageMenu(view, kind.id) }, onClick = choose,
            )
        }
    }

    private fun showPageMenu(row: View, id: String) {
        val url = (pages + archived).firstOrNull { it.id == id }?.url ?: return
        val remove = MenuItem(context.getString(R.string.oa_remove_suggestion), "trash", isDestructive = true) {
            removed.remove(url)
            pages = shell.workspace.searchCandidates()
            archived = archived.filter { it.url != url }
            refresh(completes = false)
        }
        // Search is dark in a light system too.
        Menus.show(row, listOf(MenuItem(url.substringAfter("://").removeSuffix("/"), isEnabled = false), remove), isDark = true)
    }

    private fun choose(index: Int) {
        val row = found.rows.getOrNull(index) ?: return
        when (val kind = row.kind) {
            is Kind.Offer -> changeSite(kind.site)
            is Kind.Site -> host?.submit(kind.url, isIncognito)
            is Kind.Address -> host?.submit(kind.url, isIncognito)
            is Kind.Page -> host?.openCandidate(kind.id)
            is Kind.Search -> {
                // The typed text's row asks the one its pill names, the other rows the one Go asks.
                val assistant = found.assistant.takeIf { aiFirst != (index == found.searchIndex) }
                if (assistant == null) host?.submit(kind.query, isIncognito) else ask(assistant, kind.query)
            }
        }
    }

    private fun ask(assistant: AiSearch, query: String) {
        val url = assistant.url(query)
        if (url == null) host?.startChat(query) else host?.submit(url, isIncognito)
    }

    private fun go() {
        if (slot > 0) return choose(slot - 1)
        val text = field.typedText.trim()
        if (text.isEmpty()) return
        content.mic.stop()
        val site = content.site
        val assistant = found.assistant
        when {
            site != null -> services.siteSearches.url(site, text)?.let { host?.submit(it, isIncognito) }
            aiFirst && assistant != null && AddressResolver(settings).resolve(text)?.isSearch == true -> ask(assistant, text)
            else -> host?.submit(text, isIncognito)
        }
    }

    // The field

    private fun edited() {
        // Edited, what stands in the field is what is typed now.
        if (slot > 0) stopWheel(keepsText = true)
        val offer = offered
        val typed = field.typedText
        if (offer != null && !field.isConverting && field.isTypingAtEnd && (typed.endsWith("  ") || typed.endsWith(". ")) &&
            services.siteSearches.match(typed.dropLast(2))?.id == offer.id
        ) {
            return changeSite(offer)
        }
        refresh(completes = !field.lastEditDeleted)
        content.update(isAnimated = true)
    }

    private fun fill(text: String) {
        content.mic.stop()
        stopWheel()
        field.replaceText(text)
        refresh(completes = false)
        content.update(isAnimated = true)
    }

    private fun changeSite(site: CoreSiteSearch?) {
        stopWheel()
        if (site != null) field.replaceText("")
        content.setSite(site, isAnimated = true)
        refresh(completes = false)
        content.update(isAnimated = false)
        field.requestFocus()
    }

    // The wheel

    /** Typed text has rows to turn through the field. */
    private val hasWheel get() = !isIncognito && list.slotCount > 0 && typedText.isNotBlank()

    private fun wheelMoved() {
        if (!hasWheel) return
        val offset = list.scrolled
        val nearest = list.nearestSlot(offset)
        if (slotQuery == null && (nearest > 0 || offset > 0)) {
            slotQuery = field.typedText
            strip.typed = field.typedText
        }
        if (nearest != slot) {
            slot = nearest
            Haptics.selection(this)
        }
        val isResting = abs(offset - list.slotOffset(slot)) < 1
        if (isResting) return restWheel()
        strip.isVisible = true
        strip.invalidate()
        field.isTextHidden = true
    }

    /** The slot's text goes into the field once the list rests on it, so the keyboard hears of it once. */
    private fun restWheel() {
        strip.isVisible = false
        field.isTextHidden = false
        val query = slotQuery ?: return
        field.replaceText(if (slot == 0) query else list.rows[slot - 1].slotText.orEmpty())
        if (slot == 0) slotQuery = null
    }

    private fun wheelStopped() {
        if (!hasWheel) return
        val left = list.slotOffset(slot) - list.scrolled
        if (abs(left) > 1) scrollWheel(left) else restWheel()
    }

    private fun flingWheel(velocity: Int): Boolean {
        if (!hasWheel) return false
        val scroller = Scroller(context)
        scroller.fling(0, 0, 0, velocity, 0, 0, Int.MIN_VALUE, Int.MAX_VALUE)
        val offset = list.scrolled
        val target = list.slotOffset(list.nearestSlot(offset + scroller.finalY))
        if (target == offset) return false
        scrollWheel(target - offset, scroller.duration.coerceIn(180, 900))
        return true
    }

    private fun scrollWheel(distance: Int, duration: Int = 220) {
        if (Motion.isOn) list.smoothScrollBy(0, distance, DecelerateInterpolator(1.6f), duration) else list.scrollBy(0, distance)
    }

    /** One slot up or down, as the arrow keys do. */
    private fun turnWheel(by: Int): Boolean {
        if (!hasWheel) return false
        val target = (slot + by).coerceIn(0, list.slotCount)
        if (target != slot) scrollWheel(list.slotOffset(target) - list.scrolled, 160)
        return true
    }

    /** Back to the typed text, or on from what the wheel put in the field. */
    private fun stopWheel(keepsText: Boolean = false) {
        val query = slotQuery
        slot = 0
        slotQuery = null
        list.stopScroll()
        if (!keepsText && query != null) field.replaceText(query)
        strip.isVisible = false
        field.isTextHidden = false
        val offset = list.scrolled
        if (offset > 0) list.scrollBy(0, -offset)
    }

    private companion object {
        const val MARGIN = 16

        /** On a wide window the field and its rows stay a column in its middle. */
        const val MAX_WIDTH = 492
        const val FIELD_TOP = 17
        const val ROW = 56

        /** On a short window, so more rows fit above the keyboard. */
        const val SHORT_ROW = 44
    }
}
