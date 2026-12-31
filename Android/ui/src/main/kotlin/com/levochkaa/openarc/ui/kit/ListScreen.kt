package com.levochkaa.openarc.ui.kit

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.text.InputType
import android.text.Layout
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import androidx.core.view.children
import androidx.core.view.isVisible
import androidx.core.widget.doAfterTextChanged
import androidx.recyclerview.widget.DefaultItemAnimator
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.ItemTouchHelper
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.levochkaa.openarc.ui.R
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.min

/** One row of a [ListScreen]. Rows with the same [id] are the same row across [ListScreen.reload]. */
sealed class ListRow {
    abstract val id: String

    /** The usual row: an icon, a title over a subtitle, a value and an accessory. */
    data class Item(
        override val id: String,
        val title: CharSequence,
        val subtitle: CharSequence? = null,
        val value: CharSequence? = null,
        val symbol: String? = null,
        /** A colored tile behind a white [symbol], as in Settings; null draws the glyph in the accent. */
        val tile: Int? = null,
        val image: Drawable? = null,
        /** A round or square picture's corner radius, dp. */
        val imageRadius: Float = 6f,
        val accessory: Accessory = Accessory.NONE,
        val role: Role = Role.NORMAL,
        val isEnabled: Boolean = true,
        /** How many lines the title may take; 0 for as many as it needs. */
        val titleLines: Int = 0,
        val subtitleLines: Int = 0,
        /** Folder levels before the row, 20 dp each. */
        val depth: Int = 0,
        /** Swiping toward the start shows the first one; all are actions of the row for TalkBack. */
        val swipe: List<SwipeAction> = emptyList(),
        /** What only TalkBack says: more about the row, and what a tap on it does. */
        val spoken: CharSequence? = null,
        val clickLabel: CharSequence? = null,
        val onLongClick: ((View) -> Unit)? = null,
        val onClick: ((View) -> Unit)? = null,
    ) : ListRow()

    data class Switch(
        override val id: String,
        val title: CharSequence,
        val isOn: Boolean,
        val subtitle: CharSequence? = null,
        val symbol: String? = null,
        val tile: Int? = null,
        val isEnabled: Boolean = true,
        val onChange: (Boolean) -> Unit,
    ) : ListRow()

    /** A text field. The row keeps the text; read it from [onChange]. */
    data class Field(
        override val id: String,
        val hint: CharSequence,
        val text: String,
        val title: CharSequence? = null,
        val inputType: Int = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES,
        val imeAction: Int = EditorInfo.IME_ACTION_DONE,
        val takesFocus: Boolean = false,
        val onSubmit: (() -> Unit)? = null,
        val onChange: (String) -> Unit,
    ) : ListRow()

    /** Any view, made once for the [id]. [isPlain] drops the row's background, [isWide] its margins too. */
    class Custom(
        override val id: String,
        val isWide: Boolean = false,
        val isPlain: Boolean = isWide,
        val swipe: List<SwipeAction> = emptyList(),
        val make: (Context) -> View,
    ) : ListRow()

    /** [MENU] is a row that opens a menu of its values. */
    enum class Accessory { NONE, CHEVRON, CHECK, EXTERNAL, MENU }

    enum class Role { NORMAL, ACTION, DESTRUCTIVE }
}

class SwipeAction(val title: CharSequence, val symbol: String, val isDestructive: Boolean = false, val onClick: () -> Unit)

/** [isTitled] sets the header as large as a title, for a part of the list on its own. */
class ListSection(
    val id: String,
    val rows: List<ListRow>,
    val header: CharSequence? = null,
    val footer: CharSequence? = null,
    val isTitled: Boolean = false,
    /** The space above a section without a header, dp; null for the usual one. */
    val gap: Int? = null,
)

/** Collects a [ListScreen]'s sections. */
class ListBuilder {
    internal val sections = mutableListOf<ListSection>()

    fun section(
        id: String = "section${sections.size}",
        header: CharSequence? = null,
        footer: CharSequence? = null,
        isTitled: Boolean = false,
        gap: Int? = null,
        rows: MutableList<ListRow>.() -> Unit,
    ) {
        sections += ListSection(id, buildList(rows), header, footer, isTitled, gap)
    }
}

/** A grouped list, as iOS settings are: [build] says what it shows now, and [reload] shows the difference. */
abstract class ListScreen(context: Context) : Screen(context) {
    protected abstract fun ListBuilder.build()

    /** Shown over an empty list. */
    protected open val emptyText: CharSequence? get() = null

    /** Puts a search field over the list, which stays while the rows scroll; [query] is its text. */
    protected open val searchHint: CharSequence? get() = null

    protected var query = ""
        private set

    private val list by lazy(LazyThreadSafetyMode.NONE) {
        GroupedList(context, checkName).apply {
            searchHint?.let { hint ->
                addSearch(hint) {
                    query = it.trim()
                    this@ListScreen.reload(animated = false)
                }
            }
        }
    }

    protected val recycler: RecyclerView get() = list.recycler

    override fun createView(): View {
        reload(animated = false)
        return list
    }

    fun reload(animated: Boolean = true) {
        list.emptyText = emptyText
        searchHint?.let(list::setSearchHint)
        list.set(ListBuilder().apply { build() }.sections, animated)
    }
}

/** The list of a [ListScreen], for a screen with more than a list. */
class GroupedList(context: Context, private val checkName: String = "browser.sheet") : FrameLayout(context) {
    private sealed interface Entry {
        val id: String

        data class Header(override val id: String, val text: CharSequence?, val isTitle: Boolean, val gap: Int?) : Entry

        data class Footer(override val id: String, val text: CharSequence) : Entry

        class Cell(val row: ListRow, val isFirst: Boolean, val isLast: Boolean) : Entry {
            override val id get() = "row:" + row.id
        }
    }

    private var entries: List<Entry> = emptyList()
    private val adapter = Adapter()
    private val swipes = ItemTouchHelper(Swipe())
    private val empty = context.text(TextStyle.BODY) { it.secondaryLabel }.apply {
        centered()
        padding(dp(32), dp(32))
        isVisible = false
    }

    var emptyText: CharSequence? = null

    val recycler = RecyclerView(context).apply {
        layoutManager = LinearLayoutManager(context)
        adapter = this@GroupedList.adapter
        clipToPadding = false
        isVerticalScrollBarEnabled = true
    }

    private val animator = DefaultItemAnimator().apply { supportsChangeAnimations = false }

    init {
        recycler.checkId = "${checkName}List"
        addView(recycler, frame())
        addView(empty, frame())
        recycler.addItemDecoration(Gaps())
        swipes.attachToRecyclerView(recycler)
        themed { adapter.refresh() }
    }

    private var search: SearchBar? = null

    override fun addChildrenForAccessibility(out: ArrayList<View>) {
        search?.let { out.addForAccessibility(it) }
        out.addForAccessibility(recycler, empty)
    }

    private val searchHeight: Int get() = if (search == null) 0 else dp(56)

    fun addSearch(hint: CharSequence, onChange: (String) -> Unit) {
        val bar = SearchBar(context, onChange).also { search = it }
        bar.setHint(hint)
        addView(bar, frame(height = dp(56)))
        recycler.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrollStateChanged(recycler: RecyclerView, state: Int) {
                if (state == RecyclerView.SCROLL_STATE_DRAGGING) context.window.hideKeyboard()
            }
        })
        setPadding(0, 0, 0, 0)
    }

    fun setSearchHint(hint: CharSequence) {
        search?.setHint(hint)
    }

    /** The sheet insets the screen; the rows scroll under its bars. */
    override fun setPadding(left: Int, top: Int, right: Int, bottom: Int) {
        super.setPadding(0, 0, 0, 0)
        recycler.setPadding(left, top + searchHeight, right, bottom + dp(24))
        empty.setPadding(dp(32), top + searchHeight, dp(32), bottom)
        requestLayout()
    }

    override fun getPaddingTop() = if (childCount == 0) 0 else recycler.paddingTop - searchHeight

    override fun getPaddingBottom() = if (childCount == 0) 0 else recycler.paddingBottom - dp(24)

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        // FrameLayout would take the padding it reports off its children.
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            child.measure(
                MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(if (child === search) searchHeight else height, MeasureSpec.EXACTLY),
            )
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            val y = if (child === search) paddingTop else 0
            child.layout(0, y, right - left, y + child.measuredHeight)
        }
    }

    fun set(sections: List<ListSection>, animated: Boolean) {
        val old = entries
        val new = buildList {
            for (section in sections) {
                add(Entry.Header("header:${section.id}", section.header, section.isTitled, section.gap))
                section.rows.forEachIndexed { index, row ->
                    add(Entry.Cell(row, index == 0, index == section.rows.lastIndex))
                }
                section.footer?.let { add(Entry.Footer("footer:${section.id}", it)) }
            }
        }
        entries = new
        empty.text = emptyText
        empty.isVisible = emptyText != null && sections.all { it.rows.isEmpty() }
        // Never all at once: that makes new views for the rows, and a field being typed in loses the keyboard.
        recycler.itemAnimator = animator.takeIf { animated }
        DiffUtil.calculateDiff(object : DiffUtil.Callback() {
            override fun getOldListSize() = old.size

            override fun getNewListSize() = new.size

            override fun areItemsTheSame(before: Int, after: Int) = old[before].id == new[after].id

            // Rows hold closures, so a row that stays is bound again rather than compared.
            override fun areContentsTheSame(before: Int, after: Int) = old[before] !is Entry.Cell && old[before] == new[after]
        }).dispatchUpdatesTo(adapter)
    }

    /** Fills what opens between two rows of a group while the ones below move to a new place. */
    private inner class Gaps : RecyclerView.ItemDecoration() {
        private val fill = Paint()

        override fun onDraw(canvas: Canvas, list: RecyclerView, state: RecyclerView.State) {
            if (list.itemAnimator?.isRunning != true) return
            fill.color = Palette.of(context).groupedRow
            for (index in 1 until list.childCount) {
                val row = list.getChildAt(index)
                val above = list.getChildAt(index - 1)
                if (row !is CellFrame || row.isFirst || row.isPlain || above !is CellFrame) continue
                // Under the row above too: it may be fading in.
                canvas.drawRect(dp(16f), above.y + above.height / 2, list.width - dp(16f), row.y + row.height / 2, fill)
            }
        }
    }

    private inner class Holder(val content: View) : RecyclerView.ViewHolder(content)

    private inner class Adapter : RecyclerView.Adapter<Holder>() {
        /** Custom rows keep their view; each has a type of its own. */
        private val customTypes = mutableMapOf<String, Int>()

        @SuppressLint("NotifyDataSetChanged")
        fun refresh() = notifyDataSetChanged()

        override fun getItemCount() = entries.size

        override fun getItemViewType(position: Int): Int = when (val entry = entries[position]) {
            is Entry.Header -> if (entry.isTitle) 5 else 0
            is Entry.Footer -> 1
            is Entry.Cell -> when (entry.row) {
                is ListRow.Item -> 2
                is ListRow.Switch -> 3
                is ListRow.Field -> 4
                is ListRow.Custom -> customTypes.getOrPut(entry.row.id) { 100 + customTypes.size }
            }
        }

        override fun onCreateViewHolder(parent: ViewGroup, type: Int): Holder {
            val view: View = when (type) {
                0, 1 -> context.text(TextStyle.FOOTNOTE) { it.secondaryLabel }.alongRow()
                2, 3 -> ItemCell(context)
                4 -> FieldCell(context)
                5 -> context.text(TextStyle.TITLE3).alongRow()
                else -> {
                    val id = customTypes.entries.first { it.value == type }.key
                    val row = entries.firstNotNullOf { ((it as? Entry.Cell)?.row as? ListRow.Custom)?.takeIf { row -> row.id == id } }
                    CellFrame(context).apply {
                        isPlain = row.isPlain
                        if (row.isWide) padding(0)
                        addView(row.make(context), linear())
                    }
                }
            }
            view.layoutParams = RecyclerView.LayoutParams(MATCH, WRAP)
            return Holder(view)
        }

        override fun onBindViewHolder(holder: Holder, position: Int) {
            when (val entry = entries[position]) {
                is Entry.Header -> (holder.content as TextView).apply {
                    layoutParams = layoutParams.apply { height = entry.gap?.let { dp(it) } ?: WRAP }
                    text = entry.text
                    val isHeading = entry.text != null
                    ViewCompat.setAccessibilityHeading(this, isHeading)
                    importantForAccessibility =
                        if (isHeading) IMPORTANT_FOR_ACCESSIBILITY_YES else IMPORTANT_FOR_ACCESSIBILITY_NO
                    setPaddingRelative(dp(32), dp(if (position == 0) 8 else if (entry.isTitle) 40 else 24), dp(32), dp(if (entry.isTitle) 12 else if (isHeading) 7 else 0))
                }
                is Entry.Footer -> (holder.content as TextView).apply {
                    text = entry.text
                    movementMethod = if (entry.text is android.text.Spanned) android.text.method.LinkMovementMethod.getInstance() else null
                    setPaddingRelative(dp(32), dp(7), dp(32), 0)
                }
                is Entry.Cell -> {
                    holder.content.checkId = "$checkName.${entry.row.id}"
                    (holder.content as CellFrame).setPlace(entry.isFirst, entry.isLast)
                    when (val row = entry.row) {
                        is ListRow.Item -> (holder.content as ItemCell).bind(row)
                        is ListRow.Switch -> (holder.content as ItemCell).bind(row)
                        is ListRow.Field -> (holder.content as FieldCell).bind(row)
                        is ListRow.Custom -> holder.content.run { setActions(getChildAt(0), row.swipe) }
                    }
                }
            }
        }
    }

    /** A swipe toward the start runs the row's first action past a third of the width, or on a fling. */
    private inner class Swipe : ItemTouchHelper.SimpleCallback(0, ItemTouchHelper.START) {
        private val fill = Paint()

        private fun action(holder: RecyclerView.ViewHolder): SwipeAction? {
            val entry = entries.getOrNull(holder.bindingAdapterPosition) as? Entry.Cell
            return when (val row = entry?.row) {
                is ListRow.Item -> row.swipe
                is ListRow.Custom -> row.swipe
                else -> emptyList()
            }.firstOrNull()
        }

        override fun getSwipeDirs(recycler: RecyclerView, holder: RecyclerView.ViewHolder) =
            if (action(holder) == null) 0 else super.getSwipeDirs(recycler, holder)

        override fun onMove(list: RecyclerView, from: RecyclerView.ViewHolder, to: RecyclerView.ViewHolder) = false

        override fun getSwipeThreshold(holder: RecyclerView.ViewHolder) = 0.35f

        override fun onSwiped(holder: RecyclerView.ViewHolder, direction: Int) {
            val id = entries.getOrNull(holder.bindingAdapterPosition)?.id
            action(holder)?.onClick?.invoke()
            // The action takes the row away by reloading; one that keeps it, or asks first, gets it back.
            recycler.post {
                if (entries.none { it.id == id }) return@post
                val row = holder.itemView
                val from = row.translationX
                // The helper holds a swiped row aside until it lets go of the whole list.
                swipes.attachToRecyclerView(null)
                swipes.attachToRecyclerView(recycler)
                row.translationX = from
                row.animate().translationX(0f)
            }
        }

        override fun onChildDraw(
            canvas: Canvas, list: RecyclerView, holder: RecyclerView.ViewHolder, dx: Float, dy: Float, state: Int, isActive: Boolean,
        ) {
            val action = action(holder)
            if (action != null && dx != 0f) {
                val palette = Palette.of(context)
                val row = holder.itemView
                val inset = dp(16f)
                fill.color = if (action.isDestructive) palette.red else palette.blue
                val left = if (dx < 0) row.right - inset + dx else inset
                val right = if (dx < 0) row.right - inset else inset + dx
                canvas.save()
                canvas.clipRect(left, row.top.toFloat(), right, row.bottom.toFloat())
                canvas.drawRoundRect(left, row.top.toFloat(), right, row.bottom.toFloat(), dp(12f), dp(12f), fill)
                val icon = Symbols.drawable(context, action.symbol, 20f, SymbolWeight.MEDIUM).apply { setTint(Color.WHITE) }
                val center = if (dx < 0) right - min(abs(dx) / 2, dp(32f)) else left + min(abs(dx) / 2, dp(32f))
                val half = icon.intrinsicWidth / 2
                val middle = (row.top + row.bottom) / 2
                icon.setBounds(center.toInt() - half, middle - half, center.toInt() + half, middle + half)
                icon.draw(canvas)
                canvas.restore()
            }
            super.onChildDraw(canvas, list, holder, dx, dy, state, isActive)
        }
    }
}

/** The search field over a list, on the sheet bar's color so the rows pass under it. */
@SuppressLint("ViewConstructor")
private class SearchBar(context: Context, onChange: (String) -> Unit) : FrameLayout(context) {
    private val field = EditText(context).apply {
        background = null
        textStyle(TextStyle.BODY)
        themed {
            setTextColor(it.label)
            setHintTextColor(it.secondaryLabel)
        }
        setSingleLine()
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        imeOptions = EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        padding(0, 0)
        setOnEditorActionListener { _, _, _ ->
            context.window.hideKeyboard()
            true
        }
    }

    init {
        val clear = context.symbolButton("xmark.circle.fill", 15f, context.getString(R.string.oa_clear_text), color = { it.secondaryLabel }) {
            field.setText("")
        }
        clear.isVisible = false
        field.doAfterTextChanged {
            clear.isVisible = !it.isNullOrEmpty()
            onChange(it.toString())
        }
        themed { setBackgroundColor(it.groupedBackground) }
        blockTouches()
        addView(context.row {
            themed { background = rounded(it.tertiaryFill, dp(12f)) }
            addView(context.symbol("magnifyingglass", 16f) { it.secondaryLabel }, linear(dp(20), dp(20)).apply {
                marginStart = dp(12)
                marginEnd = dp(8)
            })
            addView(field, linear(0, MATCH, 1f))
            addView(clear, linear(dp(48), dp(48)))
        }, frame(height = dp(44)).apply {
            marginStart = dp(16)
            marginEnd = dp(16)
        })
    }

    fun setHint(hint: CharSequence) {
        field.hint = hint
    }
}

/** A row's rounded place in its group, 16 dp from the list's edges, with the hairline above every row but the first. */
private open class CellFrame(context: Context) : LinearLayout(context) {
    var isFirst = true
        private set
    private var isLast = true
    protected var hairlineInset = dp(16)
    private val line = Paint()
    var isPlain = false

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setWillNotDraw(false)
        padding(dp(16))
    }

    private var actionIds = emptyList<Int>()

    /** [actions] for TalkBack on [view], the row or what is in it. */
    fun setActions(view: View, actions: List<SwipeAction>) {
        for (id in actionIds) ViewCompat.removeAccessibilityAction(view, id)
        actionIds = actions.map { action ->
            ViewCompat.addAccessibilityAction(view, action.title) { _, _ ->
                action.onClick()
                true
            }
        }
    }

    fun setPlace(isFirst: Boolean, isLast: Boolean) {
        this.isFirst = isFirst
        this.isLast = isLast
        val palette = Palette.of(context)
        line.color = palette.separator
        if (isPlain) return
        fun shape(color: Int) = GradientDrawable().apply {
            setColor(color)
            val top = if (isFirst) dp(12f) else 0f
            val bottom = if (isLast) dp(12f) else 0f
            cornerRadii = floatArrayOf(top, top, top, top, bottom, bottom, bottom, bottom)
        }
        val margin = dp(16)
        background = android.graphics.drawable.InsetDrawable(shape(palette.groupedRow), margin, 0, margin, 0)
        foreground = android.graphics.drawable.InsetDrawable(pressable(palette.pressed, shape(Color.WHITE)), margin, 0, margin, 0)
        // Setting an inset background takes its padding.
        padding(margin)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (isFirst || isPlain) return
        val start = dp(16) + hairlineInset
        val left = if (isRtl) dp(16) else start
        val right = width - if (isRtl) start else dp(16)
        canvas.drawRect(left.toFloat(), 0f, right.toFloat(), maxOf(1f, dp(0.5f)), line)
    }
}

private class ItemCell(context: Context) : CellFrame(context) {
    private val icon = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
    private val title = context.text(TextStyle.BODY).alongRow()
    private val subtitle = context.text(TextStyle.FOOTNOTE) { it.secondaryLabel }.alongRow()
    private val value = context.text(TextStyle.BODY) { it.secondaryLabel }.apply {
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
        textAlignment = TEXT_ALIGNMENT_VIEW_END
    }
    private val accessory = ImageView(context)
    private val toggle = Toggle(context)
    private var switchState: Boolean? = null

    init {
        addView(icon, linear(dp(30), dp(30)).apply { marginStart = dp(14) })
        addView(
            context.column {
                addView(title, linear())
                addView(subtitle, linear().apply { topMargin = dp(2) })
            },
            linear(0, WRAP, 1f).apply {
                marginStart = dp(16)
                marginEnd = dp(8)
                topMargin = dp(11)
                bottomMargin = dp(11)
            },
        )
        addView(value, linear(WRAP, WRAP).apply { marginEnd = dp(8) })
        addView(toggle, linear(WRAP, WRAP).apply { marginEnd = dp(16) })
        addView(accessory, linear(dp(20), dp(20)).apply { marginEnd = dp(12) })
        minimumHeight = dp(48)
    }

    /** The title comes first: the value gets what a title on one line leaves, and 2/5 of the room beside a long one. */
    override fun measureChildWithMargins(child: View, widthSpec: Int, usedWidth: Int, heightSpec: Int, usedHeight: Int) {
        if (child !== value) return super.measureChildWithMargins(child, widthSpec, usedWidth, heightSpec, usedHeight)
        var room = MeasureSpec.getSize(widthSpec) - paddingLeft - paddingRight - dp(16 + 8 + 8)
        if (icon.isVisible) room -= icon.layoutParams.width + (icon.layoutParams as LayoutParams).marginStart
        room -= if (accessory.isVisible) dp(20 + 12) else dp(8)
        val wanted = ceil(Layout.getDesiredWidth(title.text, title.paint)).toInt()
        value.measure(
            MeasureSpec.makeMeasureSpec(maxOf(room - wanted, room * 2 / 5, 0), MeasureSpec.AT_MOST),
            MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED),
        )
    }

    fun bind(row: ListRow.Item) {
        switchState = null
        val palette = Palette.of(context)
        val color = when {
            row.role == ListRow.Role.DESTRUCTIVE -> palette.red
            row.role == ListRow.Role.ACTION -> palette.blue
            else -> palette.label
        }
        // A large font leaves a title no room beside its value, so the value goes under it.
        val isStacked = row.value != null && row.subtitle == null && resources.configuration.fontScale >= 1.3f
        val below = if (isStacked) row.value else row.subtitle
        common(row.title, below, row.symbol, row.tile, row.image, row.imageRadius, row.isEnabled, color)
        for ((label, lines) in listOf(title to row.titleLines, subtitle to row.subtitleLines)) {
            label.maxLines = if (lines == 0) Int.MAX_VALUE else lines
            label.ellipsize = if (lines == 0) null else TextUtils.TruncateAt.END
        }
        (icon.layoutParams as LayoutParams).marginStart = dp(14 + 20 * row.depth)
        value.text = row.value
        value.isVisible = row.value != null && !isStacked
        toggle.isVisible = false
        val glyph = when (row.accessory) {
            ListRow.Accessory.NONE -> null
            ListRow.Accessory.CHEVRON -> "chevron.forward"
            ListRow.Accessory.CHECK -> "checkmark"
            ListRow.Accessory.EXTERNAL -> "arrow.up.right"
            ListRow.Accessory.MENU -> "chevron.up.chevron.down"
        }
        accessory.isVisible = glyph != null
        (value.layoutParams as LayoutParams).marginEnd = dp(if (glyph == null) 16 else 8)
        if (glyph != null) {
            val isCheck = row.accessory == ListRow.Accessory.CHECK
            accessory.setImageDrawable(Symbols.drawable(context, glyph, if (isCheck) 17f else 13f, SymbolWeight.SEMIBOLD))
            accessory.imageTintList = tintOf(if (isCheck) palette.blue else palette.tertiaryLabel)
            // A row that waits off the list does not know its own direction yet.
            val pointsLeft = resources.configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL
            accessory.scaleX = if (glyph == "chevron.forward" && pointsLeft) -1f else 1f
            accessory.scaleType = ImageView.ScaleType.CENTER
        }
        isSelected = row.accessory == ListRow.Accessory.CHECK
        setOnClickListener(row.onClick.takeIf { row.isEnabled })
        isClickable = row.onClick != null && row.isEnabled
        val hold = row.onLongClick
        setOnLongClickListener(
            if (hold == null) null else OnLongClickListener {
                Haptics.medium(it)
                hold(it)
                true
            },
        )
        isLongClickable = hold != null
        setActions(this, row.swipe)
        ViewCompat.setStateDescription(this, row.spoken)
        ViewCompat.replaceAccessibilityAction(this, AccessibilityActionCompat.ACTION_CLICK, row.clickLabel, null)
    }

    fun bind(row: ListRow.Switch) {
        val isSameRow = switchState != null && title.text.toString() == row.title.toString()
        switchState = row.isOn
        common(row.title, row.subtitle, row.symbol, row.tile, null, 6f, row.isEnabled, Palette.of(context).label)
        value.isVisible = false
        accessory.isVisible = false
        toggle.isVisible = true
        toggle.set(row.isOn, animated = isSameRow && toggle.isOn != row.isOn)
        setOnClickListener {
            val new = !toggle.isOn
            toggle.set(new, animated = true)
            switchState = new
            Haptics.light(this)
            row.onChange(new)
        }
        isClickable = row.isEnabled
    }

    private fun common(
        title: CharSequence, subtitle: CharSequence?, symbol: String?, tile: Int?, image: Drawable?, radius: Float,
        isEnabled: Boolean, color: Int,
    ) {
        this.title.text = title
        this.title.setTextColor(color)
        this.subtitle.text = subtitle
        this.subtitle.isVisible = !subtitle.isNullOrEmpty()
        icon.isVisible = symbol != null || image != null
        hairlineInset = if (icon.isVisible) dp(60) else dp(16)
        icon.background = null
        icon.imageTintList = null
        icon.clipToOutline = false
        if (symbol != null) {
            val isTile = tile != null
            icon.setImageDrawable(Symbols.drawable(context, symbol, if (isTile) 16f else 20f, SymbolWeight.MEDIUM))
            icon.scaleType = ImageView.ScaleType.CENTER
            if (!symbol.startsWith(Symbols.EMOJI)) {
                icon.imageTintList = tintOf(if (isTile) Color.WHITE else if (color == Palette.of(context).red) color else Palette.of(context).blue)
            }
            if (tile != null) icon.background = rounded(tile, dp(7f))
        } else if (image != null) {
            icon.setImageDrawable(image)
            icon.scaleType = ImageView.ScaleType.FIT_CENTER
            icon.roundCorners(dp(radius))
        }
        this.isEnabled = isEnabled
        // The row's own background stays the card's.
        for (part in children) part.alpha = if (isEnabled) 1f else 0.4f
    }

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        switchState?.let { Toggle.describe(info, it) }
    }
}

private class FieldCell(context: Context) : CellFrame(context) {
    private val title = context.text(TextStyle.BODY)
    private val field = EditText(context).apply {
        background = null
        textStyle(TextStyle.BODY)
        themed {
            setTextColor(it.label)
            setHintTextColor(it.placeholder)
        }
        setSingleLine()
        padding(0, dp(12))
    }
    private var row: ListRow.Field? = null
    private var isBinding = false

    init {
        field.id = generateViewId()
        title.labelFor = field.id
        addView(title, linear(WRAP, WRAP).apply { marginStart = dp(16) })
        addView(field, linear(0, WRAP, 1f).apply {
            marginStart = dp(16)
            marginEnd = dp(16)
        })
        minimumHeight = dp(48)
        field.doAfterTextChanged { if (!isBinding) row?.onChange?.invoke(it.toString()) }
        field.setOnEditorActionListener { _, _, _ ->
            row?.onSubmit?.invoke()
            row?.onSubmit != null
        }
        isClickable = false
    }

    fun bind(row: ListRow.Field) {
        val isNew = this.row?.id != row.id
        this.row = row
        isBinding = true
        title.text = row.title
        title.isVisible = row.title != null
        field.hint = row.hint
        if (field.inputType != row.inputType) {
            field.inputType = row.inputType
            field.font(TextStyle.BODY.size)
        }
        field.imeOptions = row.imeAction or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        // Typing goes on while the list reloads under it.
        if (field.text.toString() != row.text) {
            field.setText(row.text)
            field.setSelection(field.length())
        }
        isBinding = false
        if (isNew && row.takesFocus) field.showKeyboard()
    }
}

/** Starts where the row does, also when a Latin name stands in a right-to-left list. */
internal fun TextView.alongRow() = apply { textAlignment = View.TEXT_ALIGNMENT_VIEW_START }
