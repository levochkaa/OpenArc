package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.graphics.drawable.BitmapDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import androidx.core.view.isVisible
import androidx.recyclerview.widget.DefaultItemAnimator
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.levochkaa.openarc.data.Sidebar
import com.levochkaa.openarc.data.SidebarRow
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.alongRow
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.tintOf
import com.levochkaa.openarc.ui.switcher.Favicons

/** One Space's rows: Favorites, pinned pages with their folders, a line and Today. A held row opens its menu or drags. */
@SuppressLint("ViewConstructor")
internal class SpacePage(context: Context, val spaceId: String, private val favicons: Favicons, private val actions: Actions) :
    FrameLayout(context) {
    interface Actions {
        fun onClick(row: SidebarRow)

        /** Shows the row's menu and returns what closes it. */
        fun onMenu(row: SidebarRow, view: View): () -> Unit

        fun rows(spaceId: String, expanded: Set<String>): Sidebar

        val canEdit: Boolean

        val drops: DropRules
    }

    sealed interface Entry {
        data class Row(val row: SidebarRow, val section: Int) : Entry

        /** Between the pinned pages and Today. */
        data object Line : Entry
    }

    var entries = emptyList<Entry>()
        private set
    private var selectedUrl: String? = null

    /** The first row at the open tab's address. */
    private var selectedId: String? = null

    /** Tabs that failed to load, by address. */
    private var failedUrls = emptySet<String>()

    private val adapter = Adapter()
    val list = RecyclerView(context).apply {
        checkId = "browser.tabs"
        layoutManager = LinearLayoutManager(context)
        adapter = this@SpacePage.adapter
        clipToPadding = false
        isVerticalScrollBarEnabled = false
        overScrollMode = OVER_SCROLL_NEVER
        itemAnimator = FoldAnimator()
    }
    private val drag = SpaceDrag(this, actions)

    init {
        // Under the drag's line and lifted rows.
        addView(list, 0, frame())
        list.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(list: RecyclerView, dx: Int, dy: Int) = drag.onScrolled()
        })
    }

    /** The bars over the list's ends, and the Spaces' rail at its [end]. */
    fun setBars(top: Int, bottom: Int, end: Int) {
        if (list.paddingTop == top && list.paddingBottom == bottom && list.paddingEnd == end) return
        val isAtTop = !list.canScrollVertically(-1)
        list.setPaddingRelative(0, top, end, bottom)
        if (isAtTop) list.scrollToPosition(0)
    }

    fun update(selectedUrl: String?, failedUrls: Set<String>) {
        // Rows hold still under a finger; it asks again when it ends.
        if (drag.isHolding) return
        this.selectedUrl = selectedUrl
        this.failedUrls = failedUrls
        show(actions.rows(spaceId, emptySet()))
    }

    fun show(sidebar: Sidebar, animated: Boolean = isAttachedToWindow) {
        val old = entries
        val before = Triple(selectedId, failedUrls, old)
        entries = buildList {
            sidebar.favorites.mapTo(this) { Entry.Row(it, 0) }
            sidebar.pinned.mapTo(this) { Entry.Row(it, 1) }
            if (isNotEmpty() && sidebar.today.isNotEmpty()) add(Entry.Line)
            sidebar.today.mapTo(this) { Entry.Row(it, 2) }
        }
        selectedId = entries.firstNotNullOfOrNull { entry ->
            ((entry as? Entry.Row)?.row as? SidebarRow.Page)?.takeIf { it.url == selectedUrl }?.id
        }
        if (before == Triple(selectedId, failedUrls, entries)) return
        (list.itemAnimator as FoldAnimator).isClosing = entries.size < old.size
        if (animated) diff(old, entries).dispatchUpdatesTo(adapter) else refresh()
    }

    @SuppressLint("NotifyDataSetChanged")
    fun refresh() = adapter.notifyDataSetChanged()

    /** An icon came for [host]. */
    fun refreshIcons(host: String) {
        entries.forEachIndexed { index, entry ->
            val page = (entry as? Entry.Row)?.row as? SidebarRow.Page
            if (page != null && Favicons.host(page.url) == host) adapter.notifyItemChanged(index, ICON)
        }
    }

    val isDragging: Boolean get() = drag.isDragging

    fun cancelDrag() = drag.cancel()

    fun view(row: SidebarRow): SpaceRow? = (0 until list.childCount).map(list::getChildAt)
        .firstOrNull { it is SpaceRow && it.row?.id == row.id } as SpaceRow?

    private fun diff(old: List<Entry>, new: List<Entry>) = DiffUtil.calculateDiff(object : DiffUtil.Callback() {
        override fun getOldListSize() = old.size

        override fun getNewListSize() = new.size

        override fun areItemsTheSame(before: Int, after: Int): Boolean {
            val from = old[before]
            val to = new[after]
            return if (from is Entry.Row && to is Entry.Row) from.row.id == to.row.id else from == to
        }

        // The selected plate and the error mark are not in the entry, so every row is bound again.
        override fun areContentsTheSame(before: Int, after: Int) = old[before] is Entry.Line

        override fun getChangePayload(before: Int, after: Int) = CONTENT
    })

    override fun dispatchTouchEvent(event: MotionEvent): Boolean = drag.onTouch(event) || super.dispatchTouchEvent(event)

    /** What a finger does to the list before the drag takes it. */
    fun passTouch(event: MotionEvent) = super.dispatchTouchEvent(event)

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        if (visibility != VISIBLE) drag.cancel()
    }

    override fun onDetachedFromWindow() {
        drag.cancel()
        super.onDetachedFromWindow()
    }

    private inner class Adapter : RecyclerView.Adapter<Holder>() {
        override fun getItemCount() = entries.size

        override fun getItemViewType(position: Int) = if (entries[position] is Entry.Row) 0 else 1

        override fun onCreateViewHolder(parent: ViewGroup, type: Int) = Holder(
            (if (type == 0) SpaceRow(context) else FrameLayout(context).apply {
                minimumHeight = dp(21)
                addView(View(context).apply { setBackgroundColor(Color.argb(0.14f, 1f, 1f, 1f)) }, frame(height = dp(1), gravity = Gravity.CENTER).apply {
                    marginStart = dp(29)
                    marginEnd = dp(29)
                })
            }).apply { layoutParams = RecyclerView.LayoutParams(MATCH, WRAP) },
        )

        override fun onBindViewHolder(holder: Holder, position: Int) {
            val row = (entries[position] as? Entry.Row)?.row ?: return
            bind(holder.itemView as SpaceRow, row)
        }
    }

    private fun bind(view: SpaceRow, row: SidebarRow) {
        val icon = (row as? SidebarRow.Page)?.let { if (it.url in failedUrls) null else favicons.iconOnDark(it.url) }
        view.bind(row, icon?.let { BitmapDrawable(resources, it) }, isFailed = row is SidebarRow.Page && row.url in failedUrls)
        view.isSelected = row.id == selectedId
        view.alpha = drag.alpha(row.id)
        view.setOnClickListener { actions.onClick(row) }
        // A finger's long press is the drag's. TalkBack, a mouse and the keyboard come here.
        view.setOnContextClickListener {
            actions.onMenu(row, view)
            true
        }
        ViewCompat.replaceAccessibilityAction(view, AccessibilityActionCompat.ACTION_LONG_CLICK, null) { _, _ ->
            actions.onMenu(row, view)
            true
        }
    }

    private class Holder(view: View) : RecyclerView.ViewHolder(view)

    /** A folder's rows make room and fade in over 0.25 s, and close up in 0.2. */
    private class FoldAnimator : DefaultItemAnimator() {
        var isClosing = false
            set(value) {
                field = value
                val time = if (value) 200L else 250L
                addDuration = time
                removeDuration = if (value) 120 else time
                moveDuration = time
            }

        init {
            supportsChangeAnimations = false
        }

        // The default waits for the moves to end before it fades rows in; here both run together.
        override fun animateAdd(holder: RecyclerView.ViewHolder): Boolean {
            holder.itemView.alpha = 0f
            holder.itemView.animate().alpha(1f).setDuration(addDuration).setInterpolator(OPEN)
                .withEndAction { holder.itemView.alpha = 1f }.start()
            dispatchAddFinished(holder)
            return false
        }
    }

    companion object {
        private const val ICON = "icon"
        private const val CONTENT = "content"
        private val OPEN = Curves.cubic(0.25f, 0.1f, 0.25f, 1f)
    }
}

/** A page or a folder: 56 dp high, an icon in a 24 dp box and one line of text, 20 dp further in with every folder. */
@SuppressLint("ViewConstructor")
internal class SpaceRow(context: Context) : LinearLayout(context) {
    var row: SidebarRow? = null
        private set
    private val image = ImageView(context)
    private val folder = FolderIcon(context)
    private val title = context.text(TextStyle.BODY).alongRow().apply {
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
    }
    private val icon = FrameLayout(context).apply {
        addView(image, frame(dp(22), dp(22), Gravity.CENTER))
        addView(folder, frame(WRAP, WRAP, Gravity.CENTER))
    }

    /** A drag would go into this folder. */
    var isDropTarget = false
        set(value) {
            if (field == value) return
            field = value
            showPlate()
        }

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(56)
        addView(icon, linear(dp(24), dp(24)))
        addView(title, linear(0, WRAP, 1f).apply { marginStart = dp(10) })
        foreground = plate(pressable(PLATE, rounded(Color.WHITE, dp(12f))))
        asButton()
    }

    fun bind(row: SidebarRow, favicon: BitmapDrawable?, isFailed: Boolean) {
        this.row = row
        checkId = (if (row is SidebarRow.Folder) "browser.folder." else "browser.tab.") + row.id
        val ownIcon = (row as? SidebarRow.Folder)?.icon
        folder.isVisible = row is SidebarRow.Folder && ownIcon == null
        image.isVisible = !folder.isVisible
        image.imageTintList = null
        image.clipToOutline = false
        when {
            row is SidebarRow.Folder && ownIcon == null -> folder.show(row.id, row.isExpanded)
            favicon != null -> {
                image.scaleType = ImageView.ScaleType.FIT_CENTER
                image.setImageDrawable(favicon)
                image.roundCorners(dp(4f))
            }
            else -> {
                val name = ownIcon ?: if (isFailed) "exclamationmark.circle" else "globe"
                image.scaleType = ImageView.ScaleType.CENTER
                image.setImageDrawable(Symbols.drawable(context, name, 18f, SymbolWeight.MEDIUM))
                if (!name.startsWith(Symbols.EMOJI)) image.imageTintList = tintOf(Color.WHITE)
            }
        }
        title.text = when (row) {
            is SidebarRow.Page -> row.title
            is SidebarRow.Folder -> row.title
        }
        ViewCompat.setStateDescription(
            this, (row as? SidebarRow.Folder)?.let { context.getString(if (it.isExpanded) R.string.oa_expanded else R.string.oa_collapsed) },
        )
        setPaddingRelative(dp(28 + INDENT * row.depth), 0, dp(28), 0)
        isDropTarget = false
        showPlate()
    }

    override fun setSelected(selected: Boolean) {
        super.setSelected(selected)
        showPlate()
    }

    private fun showPlate() {
        val color = if (isDropTarget) DROP_FILL else if (isSelected) PLATE else Color.TRANSPARENT
        val start = paddingStart
        val end = paddingEnd
        background = plate(rounded(color, dp(12f)))
        // A background with insets brings its own padding.
        setPaddingRelative(start, 0, end, 0)
    }

    private fun plate(drawable: android.graphics.drawable.Drawable) =
        android.graphics.drawable.InsetDrawable(drawable, dp(12), dp(2), dp(12), dp(2))

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.isSelected = isSelected
    }

    companion object {
        const val INDENT = 20
        private const val PLATE = 0x14FFFFFF
        private const val DROP_FILL = 0x290A84FF
    }
}
