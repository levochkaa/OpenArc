package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.StateListDrawable
import android.text.SpannableString
import android.text.Spanned
import android.text.TextDirectionHeuristics
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.graphics.drawable.toDrawable
import androidx.core.view.isVisible
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.levochkaa.openarc.data.search.SearchSuggestions
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import com.levochkaa.openarc.ui.switcher.Favicons

/** A row of the search panel's list. */
internal class SuggestionRow(
    val title: String,
    val subtitle: String? = null,
    val symbol: String = "globe",
    /** The page whose icon stands in place of [symbol]. */
    val iconPage: String? = null,
    /** The pill at the row's end, such as Ask ChatGPT. */
    val note: String? = null,
    /** How much of the title was typed; a suggested search shows it dimmed. */
    val typedLength: Int = 0,
    /** What the row puts in the field as the list's wheel turns; null for rows after the wheel's. */
    val slotText: String? = null,
    val onHold: ((View) -> Unit)? = null,
    val onClick: (View) -> Unit,
)

/**
 * The suggestions. With text typed they also scroll up through the field like a picker's wheel: slot 0 is the typed
 * text and slot n the n-th row, whose middle then stands at the list's top edge, behind the middle of the field.
 */
@SuppressLint("ViewConstructor")
internal class SuggestionList(context: Context, private val favicons: Favicons) : RecyclerView(context) {
    var rows: List<SuggestionRow> = emptyList()
        @SuppressLint("NotifyDataSetChanged")
        set(value) {
            field = value
            slotCount = value.count { it.slotText != null }
            list.notifyDataSetChanged()
        }

    /** How many rows go through the field. */
    var slotCount = 0
        private set
    var rowHeight = 0
        @SuppressLint("NotifyDataSetChanged")
        set(value) {
            if (field == value) return
            field = value
            list.notifyDataSetChanged()
        }

    var ink = SearchInk(1f)
        @SuppressLint("NotifyDataSetChanged")
        set(value) {
            if (field.darkness == value.darkness) return
            field = value
            list.notifyDataSetChanged()
        }

    private val list = Rows()

    init {
        layoutManager = LinearLayoutManager(context)
        adapter = list
        itemAnimator = null
        clipToPadding = false
        overScrollMode = OVER_SCROLL_NEVER
        setHasFixedSize(true)
    }

    /** How far the rows have moved from where they start. */
    val scrolled: Int
        get() {
            val first = getChildAt(0) ?: return 0
            return paddingTop + getChildAdapterPosition(first).coerceAtLeast(0) * rowHeight - first.top
        }

    fun slotOffset(slot: Int): Int = if (slot <= 0) 0 else paddingTop + (slot - 1) * rowHeight + rowHeight / 2

    fun nearestSlot(offset: Int): Int = SearchWheel.nearest(offset, paddingTop, rowHeight, slotCount)

    /** Room under the last slot, so it too can reach the field. */
    fun bottomRoom(height: Int): Int =
        if (slotCount == 0) 0 else (height - rowHeight / 2 - (rows.size - slotCount) * rowHeight).coerceAtLeast(0)

    fun reloadIcons(host: String) {
        for (index in 0 until childCount) (getChildViewHolder(getChildAt(index)) as Holder).cell.reloadIcon(host)
    }

    private class Holder(val cell: Cell) : ViewHolder(cell)

    private inner class Rows : Adapter<Holder>() {
        override fun getItemCount() = rows.size

        override fun onCreateViewHolder(parent: ViewGroup, type: Int) = Holder(Cell(parent.context))

        override fun onBindViewHolder(holder: Holder, position: Int) {
            holder.cell.layoutParams = LayoutParams(MATCH, rowHeight)
            holder.cell.show(rows[position])
        }
    }

    private inner class Cell(context: Context) : LinearLayout(context) {
        private val icon = ImageView(context).apply { roundCorners(dp(4f)) }
        private val title = line(17f)
        private val subtitle = line(13f)
        private val note = line(13f, 500).apply {
            gravity = Gravity.CENTER
            minimumHeight = dp(24)
            setPadding(dp(10), dp(3), dp(10), dp(3))
        }
        private var row: SuggestionRow? = null

        init {
            gravity = Gravity.CENTER_VERTICAL
            asButton()
            addView(icon, linear(dp(20), dp(20)).apply { marginStart = dp(19) })
            addView(context.column {
                addView(title, linear())
                addView(subtitle, linear())
            }, linear(0, WRAP, 1f).apply { marginStart = dp(10) })
            addView(note, linear(WRAP).apply { marginStart = dp(8) })
            setPaddingRelative(0, 0, dp(16), 0)
        }

        private fun line(size: Float, weight: Int = 400) = TextView(context).apply {
            maxLines = 1
            isSingleLine = true
            ellipsize = TextUtils.TruncateAt.END
            includeFontPadding = false
            // A Latin title keeps beside its icon in a right-to-left window.
            textAlignment = TEXT_ALIGNMENT_VIEW_START
            themed { font(size, weight) }
        }

        private var shownInk: SearchInk? = null

        private fun applyInk() {
            if (shownInk === ink) return
            shownInk = ink
            title.setTextColor(ink.text)
            subtitle.setTextColor(ink.secondary)
            note.setTextColor(ink.symbol)
            note.background = rounded(ink.pill, dp(12f))
            val plate = InsetDrawable(rounded(ink.pressed, dp(12f)), dp(10), dp(2), dp(10), dp(2))
            background = StateListDrawable().apply {
                addState(intArrayOf(android.R.attr.state_pressed), plate)
                addState(intArrayOf(android.R.attr.state_focused), plate)
            }
        }

        fun show(row: SuggestionRow) {
            this.row = row
            applyInk()
            title.text = if (row.typedLength == 0) row.title else SpannableString(row.title).apply {
                setSpan(ForegroundColorSpan(ink.secondary), 0, row.typedLength, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            subtitle.text = row.subtitle
            subtitle.isVisible = row.subtitle != null
            note.text = row.note
            note.isVisible = row.note != null
            note.maxWidth = ((this@SuggestionList.width - dp(65)) * 0.6f).toInt()
            contentDescription = listOfNotNull(row.title, row.subtitle, row.note).joinToString(", ")
            setOnClickListener { row.onClick(this) }
            setOnLongClickListener(row.onHold?.let { hold ->
                OnLongClickListener {
                    hold(it)
                    true
                }
            })
            isLongClickable = row.onHold != null
            showIcon()
        }

        fun reloadIcon(host: String) {
            if (Favicons.host(row?.iconPage) == host) showIcon()
        }

        private fun showIcon() {
            val row = row ?: return
            val picture = row.iconPage?.let(if (ink.isDark) favicons::iconOnDark else favicons::icon)
            icon.clipToOutline = picture != null
            if (picture != null) {
                icon.scaleType = ImageView.ScaleType.FIT_CENTER
                icon.imageTintList = null
                icon.setImageDrawable(picture.toDrawable(resources))
            } else {
                icon.scaleType = ImageView.ScaleType.CENTER
                icon.setImageDrawable(Symbols.drawable(context, row.symbol, 20f, SymbolWeight.REGULAR))
                icon.imageTintList = tintOf(ink.symbol)
            }
        }
    }
}

/** The wheel's arithmetic, in the list's pixels. */
internal object SearchWheel {
    /** The slot whose resting place is nearest: slot 0 rests at 0, slot n with its row's middle at the list's top edge. */
    fun nearest(offset: Int, top: Int, rowHeight: Int, count: Int): Int {
        if (count == 0 || rowHeight == 0) return 0
        val first = top + rowHeight / 2
        if (offset * 2 <= first) return 0
        return (Math.floorDiv(offset - first + rowHeight / 2, rowHeight) + 1).coerceIn(1, count)
    }
}

/** The slots' texts passing through the field while the list moves. */
@SuppressLint("ViewConstructor")
internal class SlotStrip(context: Context, private val list: SuggestionList, private val field: AddressField) : View(context) {
    /** Slot 0's text. */
    var typed = ""
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

    init {
        isVisible = false
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    override fun onDraw(canvas: Canvas) {
        paint.set(field.paint)
        paint.color = field.currentTextColor
        canvas.clipRect(0, 0, width, height)
        val middle = height / 2f - (paint.ascent() + paint.descent()) / 2
        val offset = list.scrolled
        for (slot in 0..list.slotCount) {
            val y = (list.slotOffset(slot) - offset).toFloat()
            if (y < -height || y > height) continue
            val text = if (slot == 0) typed else list.rows[slot - 1].slotText.orEmpty()
            val isRtl = TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(text, 0, text.length)
            canvas.drawText(text, if (isRtl) width - paint.measureText(text) else 0f, middle + y, paint)
        }
    }
}
