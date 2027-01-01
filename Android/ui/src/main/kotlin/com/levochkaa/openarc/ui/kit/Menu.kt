package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.graphics.Canvas
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.text.InputType
import android.text.Layout
import android.text.TextUtils
import android.util.Size
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewStructure
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.core.view.ViewCompat
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.R
import kotlin.math.max
import kotlin.math.min

/** One line of a menu. [isDivider] items split groups. */
class MenuItem(
    val title: CharSequence,
    val symbol: String? = null,
    val subtitle: CharSequence? = null,
    val isChecked: Boolean? = null,
    val isDestructive: Boolean = false,
    val isEnabled: Boolean = true,
    /** Opens in place of the menu. */
    val submenu: List<MenuItem> = emptyList(),
    val onClick: () -> Unit = {},
) {
    var isDivider = false
        private set

    /** Names what the menu is about: gray, and does nothing. */
    var isHeading = false
        private set

    companion object {
        fun heading(title: CharSequence) = MenuItem(title, isEnabled = false).apply { isHeading = true }

        fun divider() = MenuItem("").apply { isDivider = true }
    }
}

/** How dark the page gets around what a menu is about, of 255. */
private const val SHADE = 56

/**
 * What a menu is about, live above it or beside it. A tap closes the menu and calls [onClick]; [onGone] ends the view.
 * In a card hardly narrower than the [page] of the window it is laid out as large as that page and shown a little
 * smaller, cut off below, so it looks the same once it is the page.
 */
class MenuPreview(val view: View, val label: CharSequence, val page: Size, val onClick: () -> Unit, val onGone: () -> Unit) {
    /** The view is as large as the page in the window. */
    var isWhole = false
        internal set

    /** The page goes on elsewhere, so the card is gone before the rest of the menu. */
    var leavesFirst = false

    internal companion object {
        /** A card this much of the page's width or more shows the page as the window will. */
        const val NEARLY_WHOLE = 0.8f
    }
}

/** A glass menu growing out of the control it belongs to, inside the window. What [show] returns closes it. */
object Menus {
    /** With [lifts] the page darkens around the [anchor], a capsule, which stays bright. */
    fun show(
        anchor: View, items: List<MenuItem>, lifts: Boolean = false, isDark: Boolean = anchor.context.isNight,
        onDismiss: () -> Unit = {},
    ): () -> Unit {
        val at = IntArray(2)
        anchor.getLocationInWindow(at)
        val area = RectF(at[0].toFloat(), at[1].toFloat(), at[0] + anchor.width * anchor.scaleX, at[1] + anchor.height * anchor.scaleY)
        return show(anchor.context, area, items, lifts = lifts, isDark = isDark, onDismiss = onDismiss)
    }

    /**
     * [area] is in the window, in pixels; a point is an empty one. The menu goes next to it with [isBeside], else below
     * or above. A tap on the area closes the menu and calls [onAreaClick]. Out of a panel with a look of its own the menu
     * takes that look with [isDark].
     */
    fun show(
        context: Context,
        area: RectF,
        items: List<MenuItem>,
        isBeside: Boolean = false,
        onAreaClick: (() -> Unit)? = null,
        preview: MenuPreview? = null,
        lifts: Boolean = false,
        isDark: Boolean = context.isNight,
        onDismiss: () -> Unit = {},
    ): () -> Unit {
        if (items.isEmpty()) return {}
        val look = if (isDark == context.isNight) context else context.withNight(isDark)
        val menu = MenuOverlay(look, area, items, isBeside, onAreaClick, preview, lifts, onDismiss)
        context.window.show(menu)
        return menu::close
    }
}

private class MenuOverlay(
    context: Context,
    private val area: RectF,
    items: List<MenuItem>,
    private val isBeside: Boolean,
    onAreaClick: (() -> Unit)?,
    private val preview: MenuPreview?,
    private val lifts: Boolean,
    private val onDismiss: () -> Unit,
) : FrameLayout(context), WindowView.Overlay {
    private val window = context.window
    private val pane = GlassView(context).apply {
        // A sheet is not in the scene, so over one the pane is opaque.
        if (!window.hasOverlays) backdrop = window.scene
        setCorners(dp(18f))
        elevation = dp(12f)
        themed { style = GlassStyle.menu(it.isDark) }
        blockTouches()
    }
    private val card = preview?.let { CardView(context, it) }
    private val around: View = object : View(context) {
        private val hole = Path().apply { addRoundRect(area, area.height() / 2, area.height() / 2, Path.Direction.CW) }

        override fun onDraw(canvas: Canvas) {
            if (!lifts) return
            canvas.clipOutPath(hole)
            canvas.drawColor((SHADE * growth.value.coerceIn(0f, 1f)).toInt() shl 24)
        }
    }.apply {
        contentDescription = context.getString(R.string.oa_close)
        setOnClickListener { close() }
    }

    /** Over what the menu came from. */
    private val source = onAreaClick?.let { click ->
        View(context).apply {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            setOnClickListener {
                close()
                click()
            }
        }
    }
    private val lines = context.column { padding(0, dp(6)) }
    private val stack = mutableListOf(items)
    override var isClosing = false
        private set
    private val growth = SpringValue(0f) {
        pane.scaleX = lerp(0.3f, 1f, it)
        pane.scaleY = lerp(0.3f, 1f, it)
        pane.alpha = (it * 2).coerceIn(0f, 1f)
        if (lifts) around.invalidate()
        card?.run {
            scaleX = lerp(0.6f, 1f, it)
            scaleY = lerp(0.6f, 1f, it)
            alpha = (if (preview?.leavesFirst == true) it * 3 - 2 else it * 2).coerceIn(0f, 1f)
        }
    }

    override val view: View get() = this

    init {
        addView(around)
        pane.addView(ScrollView(context).apply {
            isVerticalScrollBarEnabled = false
            addView(lines)
        }, frame(height = WRAP))
        source?.let(::addView)
        card?.let(::addView)
        addView(pane)
        fill()
        window.onEdges(this) { requestLayout() }
        growth.snapTo(0f)
        post { growth.animateTo(1f, Spring(0.3f, 0.12f), threshold = 0.001f) }
    }

    private fun fill() {
        lines.removeAllViews()
        if (stack.size > 1) {
            lines.addView(line(MenuItem(context.getString(R.string.oa_back), "chevron.backward") {}) {
                stack.removeAt(stack.lastIndex)
                fill()
            })
            lines.addView(divider())
        }
        for (item in stack.last()) {
            lines.addView(
                if (item.isDivider) divider() else line(item) {
                    if (item.submenu.isNotEmpty()) {
                        stack += item.submenu
                        fill()
                    } else {
                        close()
                        item.onClick()
                    }
                },
            )
        }
    }

    private fun divider() = View(context).apply {
        themed { setBackgroundColor(it.separator) }
        layoutParams = linear(height = max(1, dp(0.5f).toInt())).apply {
            topMargin = dp(6)
            bottomMargin = dp(6)
            marginStart = dp(18)
            marginEnd = dp(18)
        }
    }

    private fun line(item: MenuItem, onClick: () -> Unit) = context.row {
        val color = { palette: Palette ->
            if (item.isDestructive) palette.red else if (item.isHeading) palette.secondaryLabel else palette.label
        }
        minimumHeight = dp(48)
        padding(dp(18), dp(8))
        themed { background = pressable(it.pressed) }
        // A menu with a checked line leaves room for the mark in every line.
        if (stack.last().any { it.isChecked != null }) {
            addView(context.symbol("checkmark", 14f, SymbolWeight.SEMIBOLD, color).apply {
                isVisible = item.isChecked == true
                if (!isVisible) visibility = INVISIBLE
            }, linear(dp(20), dp(20)).apply { marginEnd = dp(8) })
        }
        addView(context.column {
            addView(context.text(TextStyle.BODY, item.title, color).alongRow().apply {
                if (item.isHeading) {
                    maxLines = 2
                    ellipsize = TextUtils.TruncateAt.END
                }
            }, linear())
            item.subtitle?.let { addView(context.text(TextStyle.FOOTNOTE, it) { palette -> palette.secondaryLabel }.alongRow(), linear()) }
        }, linear(0, WRAP, 1f))
        if (item.submenu.isNotEmpty()) {
            addView(
                context.symbol("chevron.forward", 13f, SymbolWeight.SEMIBOLD) { it.secondaryLabel },
                linear(dp(16), dp(24)).apply { marginStart = dp(12) },
            )
        }
        item.symbol?.let {
            addView(context.symbol(it, 18f, color = color), linear(dp(24), dp(24)).apply { marginStart = dp(16) })
        }
        alpha = if (item.isEnabled || item.isHeading) 1f else 0.4f
        isEnabled = item.isEnabled
        isSelected = item.isChecked == true
        if (item.isHeading) {
            ViewCompat.setAccessibilityHeading(this, true)
        } else {
            asButton()
            setOnClickListener { onClick() }
        }
        layoutParams = LinearLayout.LayoutParams(MATCH, WRAP)
    }

    override fun addChildrenForAccessibility(out: ArrayList<View>) {
        super.addChildrenForAccessibility(out)
        out.readLast(around)
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val room = room(width, height).height() - dp(24)
        lines.measure(MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        val wide = lines.measuredWidth.coerceIn(dp(230), max(dp(230), min(dp(320), width - dp(32))))
        pane.measure(MeasureSpec.makeMeasureSpec(wide, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(max(0, room), MeasureSpec.AT_MOST))
        card?.let { measure(it, room(width, height)) }
    }

    /** The card stands over the menu, or beside it in a window too low for both. */
    private fun measure(card: View, room: Rect) {
        val wide = room.width() - dp(32)
        val above = room.height() - dp(24 + 12) - pane.measuredHeight
        isCardBeside = above < dp(200) && wide - pane.measuredWidth - dp(12) >= dp(200)
        val cardWidth = min(dp(400), if (isCardBeside) wide - pane.measuredWidth - dp(12) else wide)
        val cardHeight = min((cardWidth * 1.25f).toInt(), if (isCardBeside) room.height() - dp(24) else above)
        card.isVisible = cardHeight >= dp(96)
        card.measure(
            MeasureSpec.makeMeasureSpec(max(0, cardWidth), MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(max(0, cardHeight), MeasureSpec.EXACTLY),
        )
    }

    private var isCardBeside = false

    private fun room(width: Int, height: Int) = window.edges.side(area.centerX(), area.centerY(), width, height)

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        around.layout(0, 0, width, height)
        source?.layout(area.left.toInt(), area.top.toInt(), area.right.toInt(), area.bottom.toInt())
        if (card?.isVisible == true) return layout(card)
        if (isBeside) return layoutBeside()
        val gap = dp(8)
        val room = room(width, height)
        val lowest = room.bottom - dp(12) - pane.measuredHeight
        val below = area.bottom + gap
        val above = area.top - gap - pane.measuredHeight
        val y = (if (below <= lowest) below else if (above >= room.top + dp(12)) above else lowest.toFloat())
        val alignsStart = area.centerX() < width / 2f
        val x = (if (alignsStart) area.left else area.right - pane.measuredWidth)
            .coerceIn(room.left + dp(12f), max(room.left + dp(12f), room.right - dp(12f) - pane.measuredWidth))
        pane.layout(x.toInt(), y.toInt(), x.toInt() + pane.measuredWidth, y.toInt() + pane.measuredHeight)
        pane.pivotX = (area.centerX() - x).coerceIn(0f, pane.measuredWidth.toFloat())
        pane.pivotY = if (y >= area.centerY()) 0f else pane.measuredHeight.toFloat()
    }

    private fun layout(card: View) {
        val room = room(width, height)
        val gap = dp(12)
        val cardWidth = card.measuredWidth
        val cardHeight = card.measuredHeight
        if (isCardBeside) {
            val x = room.centerX() - (cardWidth + gap + pane.measuredWidth) / 2
            val cardX = if (isRtl) x + pane.measuredWidth + gap else x
            val paneX = if (isRtl) x else x + cardWidth + gap
            card.place(cardX, room.centerY() - cardHeight / 2)
            pane.place(paneX, room.centerY() - max(pane.measuredHeight, cardHeight) / 2)
        } else {
            val x = room.centerX() - cardWidth / 2
            val y = room.centerY() - (cardHeight + gap + pane.measuredHeight) / 2
            card.place(x, y)
            pane.place(if (area.centerX() < room.centerX()) x else x + cardWidth - pane.measuredWidth, y + cardHeight + gap)
        }
        // Both grow out of the link.
        for (view in listOf(card, pane)) {
            view.pivotX = (area.centerX() - view.left).coerceIn(0f, view.width.toFloat())
            view.pivotY = (area.centerY() - view.top).coerceIn(0f, view.height.toFloat())
        }
    }

    private fun View.place(x: Int, y: Int) = layout(x, y, x + measuredWidth, y + measuredHeight)

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        preview?.onGone?.invoke()
    }

    private inner class CardView(context: Context, private val preview: MenuPreview) : FrameLayout(context) {
        init {
            roundCorners(dp(18f))
            elevation = dp(12f)
            themed { setBackgroundColor(it.background) }
            contentDescription = preview.label
            asButton()
            addView(preview.view, FrameLayout.LayoutParams(MATCH, MATCH))
            setOnClickListener {
                close()
                preview.onClick()
            }
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            super.onMeasure(widthSpec, heightSpec)
            val share = measuredWidth / preview.page.width.coerceAtLeast(1).toFloat()
            preview.isWhole = isVisible && share in MenuPreview.NEARLY_WHOLE..1f
            val scale = if (preview.isWhole) share else 1f
            preview.view.run {
                pivotX = 0f
                pivotY = 0f
                scaleX = scale
                scaleY = scale
                if (preview.isWhole) measure(
                    MeasureSpec.makeMeasureSpec(preview.page.width, MeasureSpec.EXACTLY),
                    MeasureSpec.makeMeasureSpec(preview.page.height, MeasureSpec.EXACTLY),
                )
            }
        }

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) =
            preview.view.run { layout(0, 0, measuredWidth, measuredHeight) }

        override fun onInterceptTouchEvent(event: MotionEvent) = true
    }

    private fun layoutBeside() {
        val gap = dp(12f)
        val edges = window.edges
        val end = area.right + gap
        val start = area.left - gap - pane.measuredWidth
        val fitsEnd = end + pane.measuredWidth <= width - edges.bars.right - gap
        val fitsStart = start >= edges.bars.left + gap
        val x = if (fitsEnd && (!isRtl || !fitsStart)) end else max(start, edges.bars.left + gap)
        val y = area.top.coerceIn(
            edges.bars.top + gap,
            max(edges.bars.top + gap, height - edges.bottom - gap - pane.measuredHeight),
        )
        pane.layout(x.toInt(), y.toInt(), x.toInt() + pane.measuredWidth, y.toInt() + pane.measuredHeight)
        pane.pivotX = if (x >= area.centerX()) 0f else pane.measuredWidth.toFloat()
        pane.pivotY = 0f
    }

    override fun onShowPage() = close()

    fun close() {
        if (isClosing) return
        isClosing = true
        growth.animateTo(0f, Spring(0.22f), threshold = 0.01f) { window.remove(this) }
        onDismiss()
    }

    override fun onBack(): Boolean {
        if (stack.size > 1) {
            stack.removeAt(stack.lastIndex)
            fill()
        } else {
            close()
        }
        return true
    }
}

/** A button of an [Alert]. */
class AlertAction(
    val title: CharSequence,
    val role: Role = Role.NORMAL,
    /** Gets the fields' texts. */
    val onClick: (List<String>) -> Unit = {},
) {
    enum class Role { NORMAL, PREFERRED, CANCEL, DESTRUCTIVE }
}

class AlertField(
    val hint: CharSequence,
    val text: String = "",
    val isSecret: Boolean = false,
    /** The site this signs in to: the phone offers what it saved for it, and the field is emptied with the alert. */
    val signInHost: String? = null,
    /** The view's [checkId]. */
    val id: String? = null,
    /** How much of [text] is selected from its start, for the first key to replace. None puts the cursor at the end. */
    val selected: Int = 0,
)

private class AlertInput(context: Context, val signInHost: String?, private val title: CharSequence?) : EditText(context) {
    /** A field without a hint is called by the question, or a screen reader says no more than "edit box". */
    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        if (hint.isNullOrEmpty()) info.hintText = title
    }

    override fun onProvideAutofillStructure(structure: ViewStructure, flags: Int) {
        super.onProvideAutofillStructure(structure, flags)
        signInHost?.let(structure::setWebDomain)
    }
}

/** A question in the middle of the window that waits for an answer. Back takes the Cancel action when there is one. */
class Alert(
    private val context: Context,
    private val title: CharSequence?,
    private val message: CharSequence? = null,
    private val fields: List<AlertField> = emptyList(),
    private val actions: List<AlertAction>,
    /** Back means this and not Cancel, where Cancel says more than "not now". */
    private val onBack: (() -> Unit)? = null,
) {
    private var overlay: AlertOverlay? = null

    fun show(): Alert = apply {
        overlay = AlertOverlay(context, title, message, fields, actions, onBack).also { context.window.show(it) }
    }

    /** Takes the alert away without an answer. */
    fun dismiss() {
        overlay?.close()
    }
}

private class AlertOverlay(
    context: Context,
    title: CharSequence?,
    message: CharSequence?,
    fields: List<AlertField>,
    private val actions: List<AlertAction>,
    private val onBackPressed: (() -> Unit)?,
) : FrameLayout(context), WindowView.Overlay {
    private val window = context.window
    private val pane = GlassView(context).apply {
        // A sheet is not in the scene, so over one the pane is opaque.
        if (!window.hasOverlays) backdrop = window.scene
        setCorners(dp(28f))
        elevation = dp(16f)
        themed { style = GlassStyle.menu(it.isDark) }
        blockTouches()
    }
    private val inputs = fields.map { field ->
        AlertInput(context, field.signInHost, title).apply {
            checkId = field.id
            hint = field.hint
            setText(field.text)
            setSingleLine()
            if (field.isSecret) {
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            } else if (field.signInHost != null) {
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            }
            if (field.signInHost != null) setAutofillHints(if (field.isSecret) AUTOFILL_HINT_PASSWORD else AUTOFILL_HINT_USERNAME)
            // Last: the lines above put the cursor back at the start.
            if (field.selected > 0) setSelection(0, min(field.selected, length())) else setSelection(length())
            textStyle(TextStyle.BODY)
            themed {
                setTextColor(it.label)
                setHintTextColor(it.placeholder)
                background = rounded(it.tertiaryFill, dp(12f))
            }
            padding(dp(14), dp(11))
        }
    }
    override var isClosing = false
        private set
    private val share = SpringValue(0f) {
        pane.scaleX = lerp(1.12f, 1f, it)
        pane.scaleY = lerp(1.12f, 1f, it)
        pane.alpha = it.coerceIn(0f, 1f)
        background?.alpha = (it.coerceIn(0f, 1f) * 0.28f * 255).toInt()
    }

    override val view: View get() = this

    init {
        setBackgroundColor(0xFF000000.toInt())
        blockTouches()
        val content = context.column {
            padding(dp(20), dp(22))
            title?.let { addView(context.text(TextStyle.HEADLINE, it).apply { androidx.core.view.ViewCompat.setAccessibilityHeading(this, true) }) }
            message?.let {
                addView(context.text(TextStyle.SUBHEADLINE, it) { palette -> palette.secondaryLabel }, linear().apply { topMargin = dp(6) })
            }
            inputs.forEach { addView(it, linear().apply { topMargin = dp(12) }) }
        }
        content.addView(buttons(), linear().apply { topMargin = dp(18) })
        content.setPadding(dp(20), dp(22), dp(20), dp(18))
        pane.addView(ScrollView(context).apply { addView(content) }, frame(height = WRAP))
        addView(pane)
        androidx.core.view.ViewCompat.setAccessibilityPaneTitle(pane, title ?: message)
        inputs.lastOrNull()?.setOnEditorActionListener { _, _, _ ->
            answer(actions.firstOrNull { it.role == AlertAction.Role.PREFERRED } ?: return@setOnEditorActionListener false)
            true
        }
        window.onEdges(this) { requestLayout() }
        share.snapTo(0f)
        post {
            share.animateTo(1f, Spring(0.3f), threshold = 0.001f)
            inputs.firstOrNull()?.showKeyboard()
        }
    }

    private fun paneWidth(width: Int, height: Int) = min(dp(320), window.edges.middle(width, height).width() - dp(32))

    /** Two answers share a line when both fit on it; more, or long ones, stack with Cancel last. */
    private fun buttons(): View {
        val half = (paneWidth(window.width, window.height) - dp(2 * 20 + 10)) / 2 - dp(24)
        val paint = context.text(TextStyle.HEADLINE).paint
        val isPair = actions.size == 2 && actions.all { Layout.getDesiredWidth(it.title, paint) <= half }
        val ordered = if (isPair) actions.sortedBy { it.role != AlertAction.Role.CANCEL } else actions.sortedBy { it.role == AlertAction.Role.CANCEL }
        return LinearLayout(context).apply {
            orientation = if (isPair) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
            ordered.forEachIndexed { index, action ->
                val button = context.text(if (action.role == AlertAction.Role.CANCEL) TextStyle.BODY else TextStyle.HEADLINE, action.title) {
                    when (action.role) {
                        AlertAction.Role.PREFERRED -> 0xFFFFFFFF.toInt()
                        AlertAction.Role.DESTRUCTIVE -> it.red
                        else -> it.label
                    }
                }.apply {
                    gravity = Gravity.CENTER
                    minimumHeight = dp(48)
                    padding(dp(12), dp(8))
                    themed { background = rounded(if (action.role == AlertAction.Role.PREFERRED) it.blue else it.tertiaryFill, dp(24f)) }
                    asButton()
                    setOnClickListener { answer(action) }
                    PressFeedback(this, 0.97f)
                }
                addView(button, if (isPair) linear(0, MATCH, 1f).apply { if (index > 0) marginStart = dp(10) }
                else linear().apply { if (index > 0) topMargin = dp(8) })
            }
        }
    }

    private fun answer(action: AlertAction) {
        if (isClosing) return
        val texts = inputs.map { it.text.toString() }
        close()
        action.onClick(texts)
    }

    fun close() {
        if (isClosing) return
        isClosing = true
        window.hideKeyboard()
        inputs.forEach { if (it.signInHost != null) it.text.clear() }
        share.animateTo(0f, Spring(0.2f), threshold = 0.01f) { window.remove(this) }
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val room = window.edges.middle(width, height)
        pane.measure(
            MeasureSpec.makeMeasureSpec(paneWidth(width, height), MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(max(0, room.height() - dp(32)), MeasureSpec.AT_MOST),
        )
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val room = window.edges.middle(width, height)
        val x = room.centerX() - pane.measuredWidth / 2
        val y = room.centerY() - pane.measuredHeight / 2
        pane.layout(x, y, x + pane.measuredWidth, y + pane.measuredHeight)
    }

    override fun onBack(): Boolean {
        if (onBackPressed != null) {
            if (!isClosing) {
                close()
                onBackPressed()
            }
            return true
        }
        val cancel = actions.firstOrNull { it.role == AlertAction.Role.CANCEL } ?: actions.singleOrNull()
        cancel?.let { answer(it) }
        return true
    }
}
