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
import android.graphics.drawable.LayerDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.net.toUri
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.core.view.isVisible
import androidx.core.widget.NestedScrollView
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Tab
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

/**
 * The page menu's contents: the address with navigation, tiles, Display Options that open in place, and what leads to
 * other screens. The address row starts as the bar's New Tab capsule. One per window.
 */
@SuppressLint("ViewConstructor")
class PagePanel(context: Context, private val shell: Shell) : FrameLayout(context), BarPanel {
    override val view: View get() = this

    /** Display Options opened or closed; the shell gives the panel its new [contentHeight]. */
    var onHeightChange: (() -> Unit)? = null

    private val commands = PageCommands.of(context, shell)
    private val expandedSetting = shell.services.settings.flag("BrowserMobilePagePanel.displayOptionsExpanded", false)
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

    private val header = Row(R.string.oa_display_options, "doc.richtext", ::toggleOptions)
    private val chevron = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER
        setImageDrawable(Symbols.drawable(context, "chevron.right", 15f, SymbolWeight.SEMIBOLD))
    }
    private val translate = Row(R.string.oa_translate, "globe.americas.fill") { commands.toggleTranslation() }
    private val readerRow = Row(R.string.oa_reader_mode, "doc.plaintext") { commands.toggleReader() }
    private val zoom = Row(R.string.oa_page_zoom, "textformat.size", null)
    private val smaller = zoomButton("minus", R.string.oa_smaller_text) { changeZoom(isLarger = false) }
    private val larger = zoomButton("plus", R.string.oa_larger_text) { changeZoom(isLarger = true) }
    private val zoomLine = View(context)
    private val stepper = context.row()
    private val desktop = Row(R.string.oa_request_desktop_site, "desktopcomputer") { commands.toggleDesktop() }
    private val options = Card(listOf(translate, readerRow, zoom, desktop), hasTopLine = true)
    private val displayCard = Expander()

    private val summary = Row(R.string.oa_summarize, "sparkles") { shell.show(ShellScreen.Summary) }
    private val siteSettings = Row(R.string.oa_site_settings, "gear") { shell.show(ShellScreen.SiteSettings) }
    private val extensions = Row(R.string.oa_extensions, "puzzlepiece.extension") { shell.show(ShellScreen.Extensions) }
    private val home = Row(R.string.oa_add_to_home_screen, "plus.square") { commands.addToHome() }
    private val print = Row(R.string.oa_browser_context_print, "printer") { commands.print() }
    private val pageCard = Card(listOf(summary, siteSettings, extensions, home, print), hasTopLine = false)
    private var watch: Job? = null

    private val rowHeight get() = max(dp(ROW), (context.sp(17f) * 1.3f).roundToInt() + dp(20))
    private val scrollTop get() = dp(TOP) + rowHeight + dp(8)

    init {
        clipChildren = false
        checkId = "browser.pageMenuPanel"
        for ((view, id) in listOf(
            find to "findInPage", reader to "readerModeTile", pin to "pin", share to "share", header to "displayOptions",
            translate to "translate", readerRow to "readerMode", zoom to "pageZoom", desktop to "desktopSite", summary to "summarize",
            siteSettings to "siteSettings", extensions to "extensions", home to "addToHomeScreen", print to "print",
        )) view.checkId = "browser.$id"
        capsule.addView(address, frame())
        chevron.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        header.addView(chevron, linear(dp(50), dp(ROW)))
        for (view in listOf(smaller, zoomLine, larger)) stepper.addView(view)
        zoomLine.layoutParams = linear(max(1, dp(0.5f).toInt()), dp(18))
        zoom.addView(stepper, linear(WRAP, dp(32)).apply { marginEnd = dp(10) })
        // Its two buttons speak for themselves.
        zoom.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        displayCard.addView(header)
        displayCard.addView(options)
        body.addView(context.row { gravity = Gravity.TOP }.apply {
            for (tile in tiles) addView(tile, linear(0, WRAP, 1f))
        }, linear().apply { topMargin = dp(8) })
        body.addView(displayCard, linear().apply { topMargin = dp(4) })
        body.addView(pageCard, linear().apply { topMargin = dp(16) })
        scroll.addView(body)
        scroll.isVerticalScrollBarEnabled = false
        scroll.clipToPadding = false
        addView(scroll)
        addView(capsule)
        displayCard.setExpanded(expandedSetting.value, isAnimated = false)
        themed { applyInk() }
        update()
        context.window.onEdges(this) { scroll.setPadding(0, 0, 0, bottomRoom()) }
    }

    /** The menu keeps its rows clear of the system bar, or of the window's bottom edge without one. */
    private fun bottomRoom(): Int = max(context.window.edges.bars.bottom + dp(8), dp(16))

    // Layout

    /** Without the system bar under the panel, which the shell adds. */
    fun contentHeight(width: Int): Int {
        val column = columnWidth(width)
        // Display Options count as they will be, not as they pass by.
        val inMotion = displayCard.fullShare
        body.measure(MeasureSpec.makeMeasureSpec(column, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        val bars = context.window.edges.bars.bottom
        return scrollTop + body.measuredHeight + (displayCard.openHeight * (displayCard.target - inMotion)).roundToInt() + bottomRoom() - bars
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
    }

    // The seam

    override fun setCapsule(frame: RectF, isBarDark: Boolean) {
        ink = Ink(isBarDark)
        applyInk()
        capsule.setCapsule(frame, isBarDark)
        scroll.scrollTo(0, 0)
        update()
        watch?.cancel()
        watch = context.activity.lifecycleScope.launch { shell.workspace.state.collect { update() } }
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
    }

    // Contents

    private fun update() {
        val tab = commands.tab
        val page = commands.page
        address.show(tab)
        find.setOn(commands.canFind)
        for (tile in listOf(reader, share)) tile.setOn(page != null)
        val isReading = page?.page?.isReading == true
        val readerTitle = if (isReading) R.string.oa_hide_reader_mode else R.string.oa_reader_mode
        val readerSymbol = if (isReading) "doc.plaintext.fill" else "doc.plaintext"
        val isPdf = commands.isPdf
        if (isPdf) reader.set(R.string.oa_downloads_confirm_download, "arrow.down.circle") else reader.set(readerTitle, readerSymbol)
        pin.set(if (commands.isPinned) R.string.oa_unpin else R.string.oa_pin, if (commands.isPinned) "pin.slash" else "pin")
        pin.setOn(commands.canPin)
        displayCard.setOn(page != null)
        displayCard.isVisible = !isPdf
        summary.isVisible = !isPdf
        translate.isVisible = commands.canTranslate
        translate.set(if (commands.isTranslated) R.string.oa_view_original_site else R.string.oa_translate, "globe.americas.fill")
        readerRow.set(readerTitle, readerSymbol)
        showZoom()
        val prefersDesktop = commands.prefersDesktop
        desktop.set(
            if (prefersDesktop) R.string.oa_request_mobile_site else R.string.oa_request_desktop_site,
            if (prefersDesktop) "iphone" else "desktopcomputer",
        )
        for (row in listOf(summary, siteSettings, home, print)) row.setOn(page != null)
        extensions.isVisible = commands.hasExtensions
        home.isVisible = commands.canAddToHome
        options.updateLines()
        pageCard.updateLines()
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

    private fun toggleOptions() {
        val isExpanded = !expandedSetting.value
        expandedSetting.value = isExpanded
        displayCard.setExpanded(isExpanded, isAnimated = true)
        onHeightChange?.invoke()
    }

    private fun applyInk() {
        capsule.fill = ink.fill
        capsule.border = ink.border
        address.applyInk()
        for (tile in tiles) tile.applyInk()
        for (card in listOf(options, pageCard)) card.applyInk()
        header.applyInk()
        displayCard.background = card()
        pageCard.background = card()
        chevron.imageTintList = tintOf(alpha(ink.glyph, 0.7f))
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

    /** A row of a card: a glyph and a title. Without [onClick] its own controls do the work. */
    private inner class Row(title: Int, symbol: String, private val onClick: (() -> Unit)?) : LinearLayout(context) {
        private val icon = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
        private val label = TextView(context).apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            themed { font(17f) }
        }
        private var title = title
        private var symbol = ""

        init {
            gravity = Gravity.CENTER_VERTICAL
            addView(icon, linear(dp(30), dp(30)).apply { marginStart = dp(14) })
            addView(label, linear(0, WRAP, 1f).apply {
                marginStart = dp(8)
                marginEnd = dp(if (onClick == null) 8 else 14)
            })
            if (onClick != null) {
                asButton()
                setOnClickListener { onClick.invoke() }
            }
            set(title, symbol)
            themed { set(this.title, this.symbol) }
        }

        fun set(title: Int, symbol: String) {
            this.title = title
            label.setText(title)
            if (onClick != null) contentDescription = label.text
            if (symbol == this.symbol) return
            this.symbol = symbol
            icon.setImageDrawable(Symbols.drawable(context, symbol, 19f))
        }

        fun setOn(isOn: Boolean) {
            isEnabled = isOn
            alpha = if (isOn) 1f else 0.45f
        }

        fun applyInk() {
            icon.imageTintList = tintOf(ink.glyph)
            label.setTextColor(ink.glyph)
            if (onClick != null) background = pressable(ink.pressed)
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            minimumHeight = rowHeight
            super.onMeasure(widthSpec, heightSpec)
        }
    }

    /** Rows with hairlines between those that show. */
    private inner class Card(val rows: List<Row>, private val hasTopLine: Boolean) : LinearLayout(context) {
        private val lines = rows.map { View(context) }

        init {
            orientation = VERTICAL
            roundCorners(dp(if (hasTopLine) 0f else RADIUS))
            rows.forEachIndexed { index, row ->
                addView(lines[index], linear(height = max(1, dp(0.5f).toInt())))
                addView(row, linear())
            }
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

    /** The Display Options card: its header, and the options as far as they are open. */
    private inner class Expander : FrameLayout(context) {
        var target = 0f
            private set
        var fullShare = 0f
            private set
        val openHeight: Int get() = getChildAt(1).measuredHeight

        private val motion = SpringValue(0f) {
            fullShare = it
            chevron.rotation = 90 * it * if (isRtl) -1 else 1
            getChildAt(1)?.alpha = it.coerceIn(0f, 1f)
            requestLayout()
        }

        init {
            roundCorners(dp(RADIUS))
        }

        fun setExpanded(isExpanded: Boolean, isAnimated: Boolean) {
            target = if (isExpanded) 1f else 0f
            if (isAnimated) motion.animateTo(target, Spring(0.25f), threshold = 0.002f) else motion.snapTo(target)
            options.importantForAccessibility =
                if (isExpanded) IMPORTANT_FOR_ACCESSIBILITY_AUTO else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            ViewCompat.setAccessibilityDelegate(header, object : androidx.core.view.AccessibilityDelegateCompat() {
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

        /** Keeps its size on a page the options do not apply to, dimmed. */
        fun setOn(isOn: Boolean) {
            alpha = if (isOn) 1f else 0.45f
            for (row in options.rows + header) row.isEnabled = isOn
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val free = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
            for (index in 0 until childCount) getChildAt(index).measure(widthSpec, free)
            val height = getChildAt(0).measuredHeight + (openHeight * fullShare).roundToInt()
            setMeasuredDimension(MeasureSpec.getSize(widthSpec), height)
        }

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            header.layout(0, 0, width, header.measuredHeight)
            // Closed, the options stand a little under the header and are cut off with the card.
            val open = getChildAt(1)
            open.layout(0, header.measuredHeight, width, header.measuredHeight + open.measuredHeight)
            open.isVisible = fullShare > 0f || target > 0f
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
            host.setOnClickListener { shell.show(ShellScreen.Search(commands.tab?.takeUnless(Tab::isBlank)?.url.orEmpty())) }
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
            enable(copy, commands.page != null)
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

    /** The site in the middle of the row. One too long for it keeps its end, which names the site, and fades at its start. */
    private inner class HostText(context: Context) : View(context) {
        private val site = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = android.graphics.Typeface.create(android.graphics.Typeface.DEFAULT, 500, false) }
        private val note = Paint(Paint.ANTI_ALIAS_FLAG)
        private val fade = Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) }
        private val fadeMatrix = Matrix()
        private var text = ""
        private var isInsecure = false

        init {
            fade.shader = LinearGradient(0f, 0f, dp(16f), 0f, Color.TRANSPARENT, Color.BLACK, Shader.TileMode.CLAMP)
            themed { invalidate() }
        }

        /** [isScripted]: an empty page a site wrote into. It must not pass for the home. */
        fun show(url: String?, isScripted: Boolean) {
            text = if (isScripted) Tab.BLANK_URL else url?.let(PageCommands::displayAddress).orEmpty()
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
            canvas.drawText(text, width - siteWidth, baseline, site)
            fadeMatrix.setTranslate(prefixWidth, 0f)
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
