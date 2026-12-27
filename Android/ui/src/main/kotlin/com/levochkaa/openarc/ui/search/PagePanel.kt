package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.drawable.Drawable
import android.graphics.drawable.LayerDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.net.toUri
import androidx.core.view.AccessibilityDelegateCompat
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.core.view.isVisible
import androidx.core.widget.NestedScrollView
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import com.levochkaa.openarc.engine.EngineExtensionAction
import com.levochkaa.openarc.ui.extensions.extensionIcon
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Toggle
import com.levochkaa.openarc.ui.kit.tapHaptic
import com.levochkaa.openarc.ui.kit.addForAccessibility
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.sp
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.shell.BarPanel
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.launch

/** The bar's look the page menu takes, whatever the system's is. */
private class Ink(isDark: Boolean) {
    val glyph = if (isDark) -1 else 0xFF363636.toInt()
    val secondary = if (isDark) 0x99EBEBF5.toInt() else 0x993C3C43.toInt()
    val fill = if (isDark) 0x1FFFFFFF else 0x1A000000
    val border = if (isDark) 0x14FFFFFF else 0x1F000000
    val line = if (isDark) 0x26FFFFFF else 0x26363636
    val pressed = if (isDark) 0x0FFFFFFF else 0x0F000000
}

/** The page menu's cards that open in place. */
enum class MenuCard { DISPLAY, SITE, EXTENSIONS }

/**
 * The page menu's contents: the address with navigation, tiles, Summarize, and the cards that open in place: Display
 * Options, Site Settings and Extensions. The address row starts as the bar's New Tab capsule. One per window.
 */
@SuppressLint("ViewConstructor")
class PagePanel(context: Context, private val shell: Shell) : FrameLayout(context), BarPanel {
    override val view: View get() = this

    /** A card opened or closed; the shell gives the panel its new [contentHeight]. */
    var onHeightChange: (() -> Unit)? = null

    /** An extension's button; its popup or what it does belongs to the page. */
    var onExtension: ((EngineExtensionAction) -> Unit)? = null

    /** The card the menu comes up with, once. */
    var opens: MenuCard? = null

    private val commands = PageCommands.of(context, shell)
    private var ink = Ink(true)

    private val capsule = BarCapsule(context)
    private val address = AddressRow(context)

    /** Everything under the address row. It scrolls in a window too short for it. */
    private val scroll = NestedScrollView(context)
    private val body = context.column()

    private val find = Tile(R.string.oa_find_on_page, "doc.text.magnifyingglass") { commands.find() }
    private val reader = Tile(R.string.oa_reader_mode, "doc.plaintext") {
        if (commands.isPdf) commands.savePdf() else commands.toggleReader()
    }
    private val pin = Tile(R.string.oa_pin, "pin") { tile ->
        if (commands.isPinned) {
            commands.unpin()
            update()
        } else if (!commands.explainsPin()) {
            Menus.show(tile, commands.pinMenu(::update))
        }
    }
    private val share = Tile(R.string.oa_share, "square.and.arrow.up") { commands.share(it) }
    private val tiles = listOf(find, reader, pin, share)

    private val translate = Row(R.string.oa_translate, "globe.americas.fill") { commands.toggleTranslation() }
    private val zoom = Row(R.string.oa_page_zoom, "textformat.size", null)
    private val smaller = zoomButton("minus", R.string.oa_smaller_text) { changeZoom(isLarger = false) }
    private val larger = zoomButton("plus", R.string.oa_larger_text) { changeZoom(isLarger = true) }
    private val zoomLine = View(context)
    private val stepper = context.row()
    private val desktop = Row(R.string.oa_request_desktop_site, "desktopcomputer") { commands.toggleDesktop() }
    // iOS has these two in its share sheet.
    private val home = Row(R.string.oa_add_to_home_screen, "plus.square") { commands.addToHome() }
    private val print = Row(R.string.oa_browser_context_print, "printer") { commands.print() }
    private val displayCard = Expander(R.string.oa_display_options, "doc.richtext", listOf(translate, zoom, desktop, home, print))

    private val summary = Row(R.string.oa_summarize, "sparkles") { shell.show(ShellScreen.Summary) }
    private val summaryCard = Card(listOf(summary), hasTopLine = false)

    private val controls = SiteControls(context, shell)
    private val controlRows = HashMap<String, Row>()
    private val sections = mapOf(
        SiteControls.Section.BLOCKING to Section(R.string.oa_blocking, "checkmark.shield"),
        SiteControls.Section.PERMISSIONS to Section(R.string.oa_permissions, "lock.fill"),
    )
    private val appSettings = Row(R.string.oa_app_settings, "gearshape") { shell.show(ShellScreen.Settings) }
    private val siteCard = Expander(R.string.oa_site_settings, "gear", listOf(appSettings))

    private val extensions = shell.workspace.extensions
    private val actionRows = HashMap<String, Row>()
    private val noExtensions = Row(R.string.oa_no_extensions, "puzzlepiece.extension", null).apply {
        themed { setDetail(context.getString(R.string.oa_open_an_extensions_page_in_the_chrome_web_store_and_tap_add_to_openarc)) }
    }
    private val manage = Row(R.string.oa_manage_extensions, "gearshape") { shell.show(ShellScreen.Extensions()) }
    private val extensionsCard = Expander(R.string.oa_extensions, "puzzlepiece.extension", listOf(noExtensions, manage))

    /** The browser's own, not the page's, so it stands last and is always on. */
    private val downloads = Row(R.string.oa_downloads, "folder") { shell.show(ShellScreen.Downloads) }
    private val downloadsCard = Card(listOf(downloads), hasTopLine = false)

    private val expanders = mapOf(MenuCard.DISPLAY to displayCard, MenuCard.SITE to siteCard, MenuCard.EXTENSIONS to extensionsCard)

    /** The card that is opening, which the menu scrolls to its end for. */
    private var opening: Expander? = null

    /** The page the menu came up over, and what was blocked there. */
    private var opened: Triple<String, String, List<Kind>>? = null
    private var watch: Job? = null

    private val rowHeight get() = max(dp(ROW), (context.sp(17f) * 1.3f).roundToInt() + dp(20))
    private val scrollTop get() = dp(TOP) + rowHeight + dp(8)

    init {
        clipChildren = false
        checkId = "browser.pageMenuPanel"
        for ((view, id) in listOf(
            find to "findInPage", reader to "readerModeTile", pin to "pin", share to "share", displayCard.header to "displayOptions",
            translate to "translate", zoom to "pageZoom", desktop to "desktopSite", summary to "summarize",
            siteCard.header to "siteSettings", appSettings to "siteSettings.appSettings", extensionsCard.header to "extensions",
            noExtensions to "extensionActions.none", manage to "extensionActions.manage", home to "addToHomeScreen", print to "print",
            downloads to "downloads", sections.getValue(SiteControls.Section.BLOCKING).header to "siteSettings.blocking",
            sections.getValue(SiteControls.Section.PERMISSIONS).header to "siteSettings.permissions",
        )) view.checkId = "browser.$id"
        capsule.addView(address, frame())
        for (view in listOf(smaller, zoomLine, larger)) stepper.addView(view)
        zoomLine.layoutParams = linear(max(1, dp(0.5f).toInt()), dp(18))
        zoom.addView(stepper, linear(WRAP, dp(32)).apply { marginEnd = dp(10) })
        // Its two buttons speak for themselves.
        zoom.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        body.addView(context.row { gravity = Gravity.TOP }.apply {
            for (tile in tiles) addView(tile, linear(0, WRAP, 1f))
        }, linear().apply { topMargin = dp(8) })
        body.addView(summaryCard, linear().apply { topMargin = dp(4) })
        for ((card, expander) in expanders) {
            body.addView(expander, linear().apply { topMargin = dp(16) })
            expander.header.setOnClickListener { toggle(card) }
        }
        body.addView(downloadsCard, linear().apply { topMargin = dp(16) })
        scroll.addView(body)
        scroll.isVerticalScrollBarEnabled = false
        scroll.clipToPadding = false
        addView(scroll)
        addView(capsule)
        resetCards()
        themed {
            applyInk()
            update()
        }
        context.window.onEdges(this) { scroll.setPadding(0, 0, 0, bottomRoom()) }
    }

    /** The menu keeps its rows clear of the system bar, or of the window's bottom edge without one. */
    private fun bottomRoom(): Int = max(context.window.edges.bars.bottom + dp(8), dp(16))

    // Layout

    /** Without the system bar under the panel, which the shell adds. */
    fun contentHeight(width: Int): Int {
        val column = columnWidth(width)
        body.measure(MeasureSpec.makeMeasureSpec(column, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        val bars = context.window.edges.bars.bottom
        // The cards count as they will be, not as they pass by.
        val toCome = expanders.values.filter { it.isVisible }
            .sumOf { ((it.openHeight + it.card.toCome) * it.target - it.openHeight * it.share).toDouble() }
        return scrollTop + body.measuredHeight + toCome.roundToInt() + bottomRoom() - bars
    }

    private fun columnWidth(width: Int) = context.window.edges.run { min(columnEnd(width) - bars.left - dp(MARGIN) * 2, dp(MAX_WIDTH)) }

    override fun addChildrenForAccessibility(out: ArrayList<View>) = out.addForAccessibility(capsule, scroll)

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val column = MeasureSpec.makeMeasureSpec(columnWidth(width), MeasureSpec.EXACTLY)
        capsule.measure(column, MeasureSpec.makeMeasureSpec(rowHeight, MeasureSpec.EXACTLY))
        scroll.measure(column, MeasureSpec.makeMeasureSpec(max(0, height - scrollTop), MeasureSpec.EXACTLY))
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val edges = context.window.edges
        val x = (edges.bars.left + edges.columnEnd(width) - capsule.measuredWidth) / 2
        capsule.layout(x, dp(TOP), x + capsule.measuredWidth, dp(TOP) + capsule.measuredHeight)
        scroll.layout(x, scrollTop, x + scroll.measuredWidth, scrollTop + scroll.measuredHeight)
        // The panel does not clip its children, and the rows must not pass over the address.
        scroll.clipBounds = Rect(0, 0, scroll.measuredWidth, scroll.measuredHeight)
        opening?.let {
            // Down to the menu's end, so no card under this one is cut off, but with this one's header in sight.
            val end = body.height + scroll.paddingBottom - scroll.height
            scroll.scrollTo(0, end.coerceAtMost(it.top - dp(8)).coerceAtLeast(0))
        }
    }

    // The seam

    override fun setCapsule(frame: RectF, isBarDark: Boolean) {
        ink = Ink(isBarDark)
        applyInk()
        capsule.setCapsule(frame, isBarDark)
        opened = commands.tab?.let { Triple(it.id, it.url, controls.blocked(it.url)) }
        resetCards()
        scroll.scrollTo(0, 0)
        update()
        watch?.cancel()
        // Settings over the menu change what its cards show.
        val changes = listOfNotNull(shell.workspace.state, controls.changes, extensions?.installed, extensions?.actionsRevision)
        watch = context.activity.lifecycleScope.launch { merge(*changes.toTypedArray()).collect { update() } }
    }

    override fun setShare(share: Float) {
        // The address and the plus take turns, and the outer buttons wait until the capsule has room for them.
        capsule.setShare(share, plusAlpha = part(1 - share, 0.7f, 1f))
        address.translationX = capsule.frame.centerX() - capsule.width / 2f
        address.translationY = capsule.frame.centerY() - capsule.height / 2f
        address.alpha = part(share, 0.3f, 0.8f)
        address.setControlsAlpha(part(share, 0.8f, 1f))
        scroll.alpha = part(share, 0f, 0.56f)
    }

    private fun part(value: Float, from: Float, to: Float) = ((value - from) / (to - from)).coerceIn(0f, 1f)

    override fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean): Boolean {
        val scrolls = scroll.canScrollVertically(1) || scroll.canScrollVertically(-1)
        return !scrolls || y < scroll.top || isDownward && !scroll.canScrollVertically(-1)
    }

    override fun onClosed() {
        watch?.cancel()
        watch = null
        val (tabId, url, blocked) = opened ?: return
        opened = null
        // The page still shows what was blocked before.
        if (commands.tab?.id == tabId && controls.blocked(url) != blocked) shell.workspace.reload()
    }

    // Contents

    private fun update() {
        val tab = commands.tab
        val page = commands.page
        address.show(tab)
        find.setOn(commands.canFind)
        share.setOn(page != null)
        reader.setOn(commands.webPage != null)
        val isPdf = commands.isPdf
        when {
            isPdf -> reader.set(R.string.oa_downloads_confirm_download, "arrow.down.circle")
            page?.page?.isReading == true -> reader.set(R.string.oa_hide_reader_mode, "doc.plaintext.fill")
            else -> reader.set(R.string.oa_reader_mode, "doc.plaintext")
        }
        pin.set(if (commands.isPinned) R.string.oa_unpin else R.string.oa_pin, if (commands.isPinned) "pin.slash" else "pin")
        pin.setOn(commands.canPin)
        displayCard.setOn(page != null)
        summaryCard.isVisible = !isPdf
        translate.isVisible = !isPdf && commands.canTranslate
        zoom.isVisible = !isPdf
        desktop.isVisible = !isPdf && commands.webPage != null
        translate.set(if (commands.isTranslated) R.string.oa_view_original_site else R.string.oa_translate, "globe.americas.fill")
        showZoom()
        val prefersDesktop = commands.prefersDesktop
        desktop.set(
            if (prefersDesktop) R.string.oa_request_mobile_site else R.string.oa_request_desktop_site,
            if (prefersDesktop) "iphone" else "desktopcomputer",
        )
        summary.setOn(page != null)
        home.isVisible = commands.canAddToHome
        siteCard.setOn(controls.hasSite(commands.webPage?.url))
        extensionsCard.isVisible = extensions != null
        val height = expanders.values.sumOf { it.targetHeight }
        // Closed, a card is brought up to date when it opens.
        if (siteCard.target == 1f) showControls()
        if (extensionsCard.target == 1f) showActions()
        displayCard.card.updateLines()
        // An extension came or went under the open card.
        if (width > 0 && expanders.values.sumOf { it.targetHeight } != height) onHeightChange?.invoke()
    }

    private fun showControls() {
        val url = commands.webPage?.url ?: return
        val rows = controls.of(url).groupBy({ it.section }) { control ->
            controlRows.getOrPut(control.id) { Row { }.apply { checkId = "browser.siteSettings.${control.id}" } }.apply {
                set(control.title, control.symbol)
                when (control) {
                    is SiteControls.Switch -> {
                        setSwitch(control.isOn)
                        setOn(control.isEnabled)
                        onClick = { control.set(!control.isOn) }
                    }
                    is SiteControls.Answer -> {
                        val answers = listOf(null to R.string.oa_browser_site_setting_ask, true to R.string.oa_allow, false to R.string.oa_block)
                        setValue(context.getString(answers.first { it.first == control.isAllowed }.second))
                        onClick = {
                            showMenu(answers.map { (answer, title) ->
                                MenuItem(context.getString(title), isChecked = answer == control.isAllowed) {
                                    control.set(answer)
                                    update()
                                }
                            })
                        }
                    }
                }
            }
        }
        for ((kind, section) in sections) section.setRows(rows[kind].orEmpty())
        val blocking = sections.getValue(SiteControls.Section.BLOCKING)
        val permissions = sections.getValue(SiteControls.Section.PERMISSIONS)
        siteCard.card.setRows(blocking.all + rows[null].orEmpty() + permissions.all + appSettings)
        siteCard.card.updateLines()
    }

    private fun showActions() {
        val extensions = extensions ?: return
        val actions = commands.tab?.pageId?.let(extensions::actions).orEmpty()
        val rows = actions.map { action ->
            actionRows.getOrPut(action.extensionId) { Row { }.apply { checkId = "browser.extensionAction.${action.extensionId}" } }.apply {
                if (action.icon == null) set(action.title, "puzzlepiece.extension") else set(action.title, context.extensionIcon(action.icon, 22f))
                setBadge(action.badge.orEmpty(), action.badgeColor)
                setOn(action.isEnabled)
                onClick = { onExtension?.invoke(action) }
            }
        }
        extensionsCard.card.setRows(if (extensions.installed.value.isEmpty()) listOf(noExtensions, manage) else rows + manage)
    }

    private fun showZoom() {
        val zoom = commands.zoom
        for ((button, isLarger) in listOf(smaller to false, larger to true)) {
            button.isEnabled = PageCommands.nextZoom(zoom, isLarger) != null
            button.alpha = if (button.isEnabled) 1f else 0.35f
            ViewCompat.setStateDescription(button, "${(zoom * 100).roundToInt()}%")
        }
    }

    private fun changeZoom(isLarger: Boolean) {
        commands.zoom = PageCommands.nextZoom(commands.zoom, isLarger) ?: return
        showZoom()
    }

    /** The menu always comes up at its smallest, every card closed, or with the card it was asked for. */
    private fun resetCards() {
        opening = null
        val open = opens
        opens = null
        for ((card, expander) in expanders) expander.setExpanded(card == open, isAnimated = false)
        for (section in sections.values) section.setOpen(false, isAnimated = false)
    }

    /** Opens or closes the rows of [section] in place. */
    private fun toggle(section: Section) {
        opening = siteCard.takeIf { !section.isOpen }
        section.setOpen(!section.isOpen, isAnimated = true)
        onHeightChange?.invoke()
    }

    /** Opens or closes a card in place. One is open at a time. */
    private fun toggle(card: MenuCard) {
        val chosen = expanders.getValue(card)
        val isExpanded = chosen.target == 0f
        opening = chosen.takeIf { isExpanded }
        if (chosen === siteCard && isExpanded) for (section in sections.values) section.setOpen(false, isAnimated = false)
        for (expander in expanders.values) {
            val target = expander === chosen && isExpanded
            if (target || expander.target == 1f) expander.setExpanded(target, isAnimated = true)
        }
        update()
        onHeightChange?.invoke()
    }

    private fun applyInk() {
        capsule.fill = ink.fill
        capsule.border = ink.border
        address.applyInk()
        for (tile in tiles) tile.applyInk()
        for (single in listOf(summaryCard, downloadsCard)) {
            single.applyInk()
            single.background = card()
        }
        for (expander in expanders.values) {
            expander.applyInk()
            expander.background = card()
        }
        stepper.background = rounded(ink.fill, dp(9f))
        zoomLine.setBackgroundColor(alpha(ink.glyph, 0.2f))
        for (button in listOf(smaller, larger)) button.imageTintList = tintOf(ink.glyph)
    }

    private fun card() = rounded(ink.fill, dp(RADIUS)).apply { setStroke(max(1, dp(0.33f).roundToInt()), ink.border) }

    private fun alpha(color: Int, share: Float) = androidx.core.graphics.ColorUtils.setAlphaComponent(color, (255 * share).roundToInt())

    private fun zoomButton(symbol: String, label: Int, onClick: () -> Unit) = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER
        setImageDrawable(Symbols.drawable(context, symbol, 15f, SymbolWeight.SEMIBOLD))
        themed { contentDescription = context.getString(label) }
        asButton()
        setOnClickListener { onClick() }
        PressFeedback(this, 0.88f)
        layoutParams = linear(dp(44), dp(32))
    }

    /** A square with a glyph over its title; they give together under a finger, and the square lights up. */
    private inner class Tile(title: Int, symbol: String, onClick: (View) -> Unit) : LinearLayout(context) {
        private val square = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
        private val label = TextView(context).apply {
            gravity = Gravity.CENTER_HORIZONTAL
            // Neighbours' titles stay apart.
            padding(dp(3))
            ellipsize = TextUtils.TruncateAt.END
            themed {
                font(12f, 500)
                // Twice as large, a title has a word on each line.
                maxLines = if (resources.configuration.fontScale > 1.5f) 3 else 2
            }
        }
        private var title = title
        private var symbol = ""

        init {
            orientation = VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            addView(square)
            // Two lines of room, so the cards below stay put when a title changes.
            addView(label, linear().apply { topMargin = dp(6) })
            asButton()
            setOnClickListener { onClick(square) }
            PressFeedback(this, 0.95f, 0.07f)
            set(title, symbol)
            themed { set(this.title, this.symbol) }
        }

        fun set(title: Int, symbol: String) {
            this.title = title
            label.setText(title)
            contentDescription = label.text
            if (symbol == this.symbol) return
            this.symbol = symbol
            square.setImageDrawable(Symbols.drawable(context, symbol, 22f))
        }

        fun setOn(isOn: Boolean) {
            isEnabled = isOn
            alpha = if (isOn) 1f else 0.45f
        }

        fun applyInk() {
            val light = pressable(ink.pressed, rounded(-1, dp(RADIUS)))
            square.background = LayerDrawable(arrayOf(card(), light))
            square.imageTintList = tintOf(ink.glyph)
            label.setTextColor(alpha(ink.glyph, 0.9f))
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val side = min(dp(TILE), MeasureSpec.getSize(widthSpec) - dp(8))
            square.layoutParams = linear(side, side)
            // All four tiles have room for two lines.
            label.minimumHeight = max(dp(32), (context.sp(12f) * 2.5f).roundToInt() + dp(6))
            super.onMeasure(widthSpec, heightSpec)
        }

        override fun dispatchSetPressed(pressed: Boolean) {
            square.isPressed = pressed
        }
    }

    /** A row of a card: a glyph and a title, then a switch, a value or a badge. Without [onClick] its own controls do the work. */
    private inner class Row(var onClick: (() -> Unit)?) : LinearLayout(context) {
        private val icon = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
        private val label = TextView(context).apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            themed { font(17f) }
        }
        private val texts = context.column { addView(label) }
        private var detail: TextView? = null
        private var toggle: Toggle? = null
        private var value: TextView? = null
        private var arrows: ImageView? = null
        private var badge: TextView? = null
        private var symbol = ""

        /** A title of the app's own, which follows its language. */
        private var titleId = 0

        /** A picture keeps its colors. */
        private var picture: Drawable? = null
        private var chevron: ImageView? = null

        /** How much of its height it takes, under the row of its section that opens it. */
        var fold = 1f
            set(value) {
                field = value
                updateFold()
            }
        var foldTarget = 1f
            set(value) {
                field = value
                updateFold()
            }

        /** Its height once open, as last measured. */
        var fullHeight = 0
            private set
        private var isOn = true

        constructor(title: Int, symbol: String, onClick: (() -> Unit)?) : this(onClick) {
            set(title, symbol)
            themed { if (titleId != 0) set(titleId, this.symbol) }
        }

        init {
            gravity = Gravity.CENTER_VERTICAL
            addView(icon, linear(dp(30), dp(30)).apply { marginStart = dp(14) })
            addView(texts, linear(0, WRAP, 1f).apply {
                marginStart = dp(8)
                marginEnd = dp(if (onClick == null) 8 else 14)
            })
            if (onClick != null) {
                asButton()
                setOnClickListener { onClick?.invoke() }
                tapHaptic()
            }
        }

        fun set(title: Int, symbol: String) {
            set(context.getString(title), symbol)
            titleId = title
        }

        fun set(title: CharSequence, symbol: String) {
            setTitle(title)
            if (symbol == this.symbol) return
            this.symbol = symbol
            picture = null
            icon.scaleType = ImageView.ScaleType.CENTER
            icon.setImageDrawable(Symbols.drawable(context, symbol, 19f))
            icon.imageTintList = tintOf(ink.glyph)
        }

        fun set(title: CharSequence, picture: Drawable) {
            setTitle(title)
            symbol = ""
            this.picture = picture
            icon.scaleType = ImageView.ScaleType.FIT_CENTER
            icon.imageTintList = null
            icon.setImageDrawable(picture)
        }

        private fun setTitle(title: CharSequence) {
            label.text = title
            titleId = 0
            if (onClick != null) contentDescription = title
        }

        fun setDetail(text: CharSequence) {
            val view = detail ?: TextView(context).also {
                detail = it
                it.themed { font(13f) }
                it.setTextColor(ink.secondary)
                texts.padding(vertical = dp(12))
                texts.addView(it, linear().apply { topMargin = dp(2) })
            }
            view.text = text
        }

        fun setSwitch(isOn: Boolean) {
            val view = toggle ?: Toggle(context).also {
                toggle = it
                addView(it, linear(WRAP, WRAP).apply { marginEnd = dp(14) })
                ViewCompat.setAccessibilityDelegate(this, object : AccessibilityDelegateCompat() {
                    override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfoCompat) {
                        super.onInitializeAccessibilityNodeInfo(host, info)
                        Toggle.describe(info.unwrap(), it.isOn)
                    }
                })
            }
            if (view.isOn != isOn) view.set(isOn, animated = true)
        }

        /** What was chosen from the row's menu. */
        fun setValue(text: String) {
            val view = value ?: TextView(context).also {
                value = it
                it.themed { font(17f) }
                addView(it, linear(WRAP, WRAP))
                arrows = ImageView(context).apply {
                    setImageDrawable(Symbols.drawable(context, "chevron.up.chevron.down", 13f, SymbolWeight.MEDIUM))
                }
                addView(arrows, linear(WRAP, WRAP).apply {
                    marginStart = dp(6)
                    marginEnd = dp(16)
                })
                applyInk()
            }
            view.text = text
            ViewCompat.setStateDescription(this, text)
        }

        /** The menu grows out of the value at the row's end. */
        fun showMenu(items: List<MenuItem>) {
            val at = IntArray(2)
            getLocationInWindow(at)
            val end = if (isRtl) at[0] + dp(16f) else at[0] + width - dp(16f)
            Menus.show(context, RectF(end, at[1].toFloat(), end, at[1] + height.toFloat()), items)
        }

        fun setBadge(text: String, color: Int?) {
            val view = badge ?: TextView(context).also {
                if (text.isEmpty()) return
                badge = it
                it.gravity = Gravity.CENTER
                it.setTextColor(Color.WHITE)
                it.padding(dp(6))
                it.minHeight = dp(20)
                it.themed { _ ->
                    it.font(13f, 600)
                    // No narrower than high.
                    it.minWidth = max(dp(20), it.lineHeight)
                }
                addView(it, linear(WRAP, WRAP).apply { marginEnd = dp(14) })
            }
            view.text = text
            view.isVisible = text.isNotEmpty()
            view.background = rounded(color ?: Palette.of(context).red, dp(100f))
        }

        fun setOn(isOn: Boolean) {
            isEnabled = isOn
            this.isOn = isOn
            updateFold()
        }

        private fun updateFold() {
            isVisible = fold > 0f || foldTarget > 0f
            alpha = (if (isOn) 1f else 0.45f) * fold.coerceIn(0f, 1f)
            requestLayout()
        }

        /** A row under another one stands in. */
        fun setIndent(size: Int) {
            (icon.layoutParams as LayoutParams).marginStart = dp(14) + size
        }

        /** [share]: how far the rows this one opens are open. */
        fun setChevron(share: Float) {
            val view = chevron ?: chevronView().also {
                chevron = it
                addView(it, linear(dp(50), dp(ROW)))
                applyInk()
            }
            view.rotation = 90 * share * if (isRtl) -1 else 1
        }

        fun applyInk() {
            chevron?.imageTintList = tintOf(alpha(ink.glyph, 0.7f))
            icon.imageTintList = if (picture == null) tintOf(ink.glyph) else null
            label.setTextColor(ink.glyph)
            detail?.setTextColor(ink.secondary)
            value?.setTextColor(ink.secondary)
            arrows?.imageTintList = tintOf(ink.secondary)
            if (onClick != null) background = pressable(ink.pressed)
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            minimumHeight = rowHeight
            super.onMeasure(widthSpec, heightSpec)
            fullHeight = measuredHeight
            if (fold != 1f) setMeasuredDimension(measuredWidth, (fullHeight * fold.coerceAtLeast(0f)).roundToInt())
        }
    }

    private fun chevronView() = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER
        setImageDrawable(Symbols.drawable(context, "chevron.right", 15f, SymbolWeight.SEMIBOLD))
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    /** Tells a screen reader that a tap on [header] opens or closes what is under it. */
    private fun describe(header: View, isExpanded: Boolean) {
        ViewCompat.setAccessibilityDelegate(header, object : AccessibilityDelegateCompat() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfoCompat) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = android.widget.Button::class.java.name
                info.addAction(
                    if (isExpanded) AccessibilityNodeInfoCompat.AccessibilityActionCompat.ACTION_COLLAPSE
                    else AccessibilityNodeInfoCompat.AccessibilityActionCompat.ACTION_EXPAND,
                )
            }

            override fun performAccessibilityAction(host: View, action: Int, args: android.os.Bundle?): Boolean {
                val isToggle = action == AccessibilityNodeInfoCompat.ACTION_EXPAND || action == AccessibilityNodeInfoCompat.ACTION_COLLAPSE
                return if (isToggle) host.performClick() else super.performAccessibilityAction(host, action, args)
            }
        })
    }

    /** Rows of a card that open in place under a row of their own. */
    private inner class Section(title: Int, symbol: String) {
        val header: Row = Row(title, symbol) { toggle(this) }
        var isOpen = false
            private set
        private var rows: List<Row> = emptyList()
        private var share = 0f

        /** Nothing without rows to open. */
        val all: List<Row> get() = if (rows.isEmpty()) emptyList() else listOf(header) + rows

        private val motion = SpringValue(0f) { value ->
            share = value
            header.setChevron(value)
            for (row in rows) row.fold = value
            siteCard.card.updateLines()
        }

        fun setRows(rows: List<Row>) {
            if (rows == this.rows) return
            this.rows = rows
            for (row in rows) {
                row.setIndent(dp(18))
                row.foldTarget = if (isOpen) 1f else 0f
                row.fold = share
            }
        }

        fun setOpen(isOpen: Boolean, isAnimated: Boolean) {
            this.isOpen = isOpen
            val target = if (isOpen) 1f else 0f
            for (row in rows) row.foldTarget = target
            if (isAnimated) {
                motion.animateTo(target, Spring(0.25f), threshold = 0.002f) { if (opening === siteCard) post { opening = null } }
            } else {
                motion.snapTo(target)
            }
            describe(header, isOpen)
        }
    }

    /** Rows with hairlines between those that show. */
    private inner class Card(rows: List<Row>, private val hasTopLine: Boolean) : LinearLayout(context) {
        var rows: List<Row> = emptyList()
            private set
        private var lines: List<View> = emptyList()

        /** The height that rows on their way open or closed still gain. */
        val toCome: Float get() = rows.filter { it.isVisible }.sumOf { (it.fullHeight * (it.foldTarget - it.fold)).toDouble() }.toFloat()

        init {
            orientation = VERTICAL
            roundCorners(dp(if (hasTopLine) 0f else RADIUS))
            setRows(rows)
        }

        fun setRows(rows: List<Row>) {
            if (rows == this.rows) return
            this.rows = rows
            removeAllViews()
            lines = rows.map { row ->
                View(context).also {
                    addView(it, linear(height = max(1, dp(0.5f).toInt())))
                    addView(row, linear())
                }
            }
            updateLines()
            applyInk()
        }

        fun updateLines() {
            var isFirst = true
            rows.forEachIndexed { index, row ->
                lines[index].isVisible = row.isVisible && (!isFirst || hasTopLine)
                if (row.isVisible) isFirst = false
            }
        }

        fun applyInk() {
            rows.forEach { it.applyInk() }
            lines.forEach { it.setBackgroundColor(ink.line) }
        }
    }

    /** A card that opens in place: its header, and the rows as far as they are open. */
    private inner class Expander(title: Int, symbol: String, rows: List<Row>) : FrameLayout(context) {
        // The panel gives its header something to do.
        val header = Row(title, symbol) { }
        val card = Card(rows, hasTopLine = true)
        var target = 0f
            private set

        /** How far it is open now, with the spring's overshoot. */
        var share = 0f
            private set
        val openHeight: Int get() = card.measuredHeight

        /** Its rows' height once the motion is over, or would be at the next layout. */
        val targetHeight: Int
            get() {
                if (target == 0f || !isVisible || width == 0) return 0
                card.measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
                return card.measuredHeight + card.toCome.roundToInt()
            }

        private val motion = SpringValue(0f) {
            share = it
            header.setChevron(it)
            card.alpha = it.coerceIn(0f, 1f)
            card.isVisible = it > 0f || target > 0f
            requestLayout()
        }

        init {
            roundCorners(dp(RADIUS))
            header.setChevron(0f)
            addView(header)
            addView(card)
        }

        fun setExpanded(isExpanded: Boolean, isAnimated: Boolean) {
            target = if (isExpanded) 1f else 0f
            if (isAnimated) {
                motion.animateTo(target, Spring(0.25f), threshold = 0.002f) { if (opening === this) post { opening = null } }
            } else {
                motion.snapTo(target)
            }
            card.importantForAccessibility =
                if (isExpanded) IMPORTANT_FOR_ACCESSIBILITY_AUTO else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            describe(header, isExpanded)
        }

        /** Keeps its size on a page it does not apply to, dimmed. */
        fun setOn(isOn: Boolean) {
            alpha = if (isOn) 1f else 0.45f
            for (row in card.rows + header) row.isEnabled = isOn
        }

        fun applyInk() {
            header.applyInk()
            card.applyInk()
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val free = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
            for (index in 0 until childCount) getChildAt(index).measure(widthSpec, free)
            setMeasuredDimension(MeasureSpec.getSize(widthSpec), header.measuredHeight + (openHeight * share).roundToInt())
        }

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            header.layout(0, 0, width, header.measuredHeight)
            // Closed, the rows stand a little under the header and are cut off with the card.
            card.layout(0, header.measuredHeight, width, header.measuredHeight + card.measuredHeight)
        }
    }

    /** Back and forward, the site, copy and reload. */
    private inner class AddressRow(context: Context) : FrameLayout(context) {
        private val back = button("chevron.left", R.string.oa_back) { shell.workspace.goBack() }
        private val forward = button("chevron.right", R.string.oa_forward) { shell.workspace.goForward() }
        private val copy = button("link", R.string.oa_copy_link) { commands.copyLink() }
        private val reload = button("arrow.clockwise", R.string.oa_reload) { shell.workspace.reloadOrStop() }
        private val controls = listOf(back, forward, copy, reload)
        private val host = HostText(context)
        private var isLoading = false

        init {
            addView(host, frame().apply {
                marginStart = dp(88)
                marginEnd = dp(88)
            })
            for ((index, button) in listOf(back, forward).withIndex()) {
                addView(button, frame(dp(44), gravity = Gravity.START).apply { marginStart = dp(4 + 39 * index) })
            }
            for ((index, button) in listOf(reload, copy).withIndex()) {
                addView(button, frame(dp(44), gravity = Gravity.END).apply { marginEnd = dp(4 + 39 * index) })
            }
            for ((view, id) in listOf(host to "address", back to "back", forward to "forward", copy to "copyLink", reload to "reload")) {
                view.checkId = "browser.$id"
            }
            host.asButton()
            host.setOnClickListener { shell.show(ShellScreen.Search(commands.tab?.takeUnless { it.isBlank || OpenedFiles.isFile(it.url) }?.url.orEmpty())) }
        }

        private fun button(symbol: String, label: Int, onClick: () -> Unit) = ImageView(context).apply {
            scaleType = ImageView.ScaleType.CENTER
            setImageDrawable(Symbols.drawable(context, symbol, 16f, SymbolWeight.MEDIUM))
            themed { contentDescription = context.getString(label) }
            asButton()
            setOnClickListener { onClick() }
            PressFeedback(this, 0.88f)
        }

        fun show(tab: Tab?) {
            host.show(tab?.url, isScripted = tab?.page?.isScripted == true)
            enable(back, tab?.page?.canGoBack == true)
            enable(forward, tab?.page?.canGoForward == true)
            enable(copy, commands.webPage != null)
            enable(reload, tab != null && tab.chatId == null && !tab.isBlank)
            val isLoading = tab?.page?.isLoading == true
            if (isLoading == this.isLoading) return
            this.isLoading = isLoading
            reload.setImageDrawable(Symbols.drawable(context, if (isLoading) "xmark" else "arrow.clockwise", 16f, SymbolWeight.MEDIUM))
            reload.contentDescription = context.getString(if (isLoading) R.string.oa_stop_loading else R.string.oa_reload)
        }

        private fun enable(button: ImageView, isOn: Boolean) {
            button.isEnabled = isOn
            button.imageAlpha = if (isOn) 255 else 90
        }

        fun setControlsAlpha(alpha: Float) = controls.forEach { it.alpha = alpha }

        fun applyInk() {
            for (button in controls) button.imageTintList = tintOf(ink.glyph)
            host.applyInk()
        }
    }

    /**
     * The address in the middle of the row. A site too long for it keeps its end, which names who owns it, and fades at its
     * start; an address without a site keeps its start.
     */
    private inner class HostText(context: Context) : View(context) {
        private val site = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = android.graphics.Typeface.create(android.graphics.Typeface.DEFAULT, 500, false) }
        private val note = Paint(Paint.ANTI_ALIAS_FLAG)
        private val fade = Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) }
        private val fadeMatrix = Matrix()
        private var text = ""
        private var keepsEnd = false
        private var isInsecure = false

        init {
            fade.shader = LinearGradient(0f, 0f, dp(16f), 0f, Color.TRANSPARENT, Color.BLACK, Shader.TileMode.CLAMP)
            themed { invalidate() }
        }

        /** [isScripted]: an empty page a site wrote into. It must not pass for the home. */
        fun show(url: String?, isScripted: Boolean) {
            text = if (isScripted) Tab.BLANK_URL else url?.let(PageCommands::displayAddress).orEmpty()
            keepsEnd = url != null && PageCommands.isWeb(url)
            isInsecure = url?.toUri()?.scheme.equals("http", ignoreCase = true)
            contentDescription = when {
                text.isEmpty() -> context.getString(R.string.oa_search_or_enter_address_2)
                isInsecure -> context.getString(R.string.oa_not_secure) + ", " + text
                else -> text
            }
            invalidate()
        }

        fun applyInk() {
            site.color = ink.glyph
            note.color = ink.secondary
            invalidate()
        }

        /** [scale] is that of the system's font size. */
        private fun setSizes(scale: Float) {
            site.textSize = dp(17f) * scale
            note.textSize = dp(16f) * scale
        }

        override fun onDraw(canvas: Canvas) {
            val large = context.sp(1f) / dp(1f)
            setSizes(large)
            // Before the site in every language, so its end faces the site.
            val prefix = if (isInsecure) "\u200E" + context.getString(R.string.oa_not_secure) + " - " else ""
            // The site matters more than its size: large type gives way to fit it, down to the normal one.
            val total = note.measureText(prefix) + site.measureText(text)
            if (large > 1 && text.isNotEmpty() && total > width) setSizes((large * width / total).coerceAtLeast(1f))
            val baseline = height / 2f - (site.ascent() + site.descent()) / 2
            if (text.isEmpty()) {
                val hint = TextUtils.ellipsize(context.getString(R.string.oa_search_or_enter_address_2), android.text.TextPaint(note), width.toFloat(), TextUtils.TruncateAt.END)
                canvas.drawText(hint, 0, hint.length, (width - note.measureText(hint, 0, hint.length)) / 2, baseline, note)
                return
            }
            val prefixWidth = note.measureText(prefix)
            val siteWidth = site.measureText(text)
            val room = width - prefixWidth
            if (siteWidth <= room) {
                val x = (room - siteWidth) / 2
                canvas.drawText(prefix, x, baseline, note)
                canvas.drawText(text, x + prefixWidth, baseline, site)
                return
            }
            canvas.drawText(prefix, 0f, baseline, note)
            val layer = canvas.saveLayer(prefixWidth, 0f, width.toFloat(), height.toFloat(), null)
            canvas.drawText(text, if (keepsEnd) width - siteWidth else prefixWidth, baseline, site)
            if (keepsEnd) {
                fadeMatrix.setTranslate(prefixWidth, 0f)
            } else {
                fadeMatrix.setScale(-1f, 1f)
                fadeMatrix.postTranslate(width.toFloat(), 0f)
            }
            fade.shader.setLocalMatrix(fadeMatrix)
            canvas.drawRect(prefixWidth, 0f, width.toFloat(), height.toFloat(), fade)
            canvas.restoreToCount(layer)
        }
    }

    private companion object {
        const val MARGIN = 16

        /** On a wide window the rows stay a column in its middle. */
        const val MAX_WIDTH = 601
        const val TOP = 16
        const val ROW = 48
        const val TILE = 80
        const val RADIUS = 16f
    }
}
