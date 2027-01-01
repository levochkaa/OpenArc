package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.DropPosition
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.Sidebar
import com.levochkaa.openarc.data.SidebarRow
import com.levochkaa.openarc.data.Space
import com.levochkaa.openarc.data.WorkspaceState
import com.levochkaa.openarc.ui.kit.centered
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.alongRow
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.withNight
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/** The Spaces of the account's computers, on a dark sheet: a page for each, their names in the bar and a strip below or beside. */
class SpacesScreen(base: Context, private val shell: Shell) : Screen(base.withNight(true)) {
    private val workspace = shell.workspace
    private val menus = SpaceMenus(context, workspace, ::select)
    private val header by lazy(LazyThreadSafetyMode.NONE) { SpaceHeader(context, ::showMenu) }
    private val pager: SpacePager by lazy(LazyThreadSafetyMode.NONE) { SpacePager(context, ::makePage) }

    override val title get() = context.getString(R.string.oa_spaces)
    override val titleView: View get() = header
    override val background get() = SHEET_COLOR
    override val checkName get() = "browser.spaces"

    /** Beside a rail the Space's menu has a button of its own. */
    override val actions
        get() = if (hasRail) listOf(BarAction(context.getString(R.string.oa_spaces), "ellipsis", onClick = ::showMenu)) else emptyList()

    private var hasRail = false

    private fun showMenu(anchor: View) = menus.showSpace(anchor, listsSpaces = !hasRail)

    /** Back ends a drag before it closes the sheet. */
    override fun canClose() = pager.current?.cancelDrag() != true

    private lateinit var strip: SpaceStrip
    private val account = shell.services.account
    private val signIn by lazy(LazyThreadSafetyMode.NONE) {
        AccountButton(context, R.string.oa_sign_in, AccountButton.Look.PROMINENT_CAPSULE) { shell.show(ShellScreen.Account) }
    }
    private val newSpace by lazy(LazyThreadSafetyMode.NONE) {
        AccountButton(context, R.string.oa_new_space, AccountButton.Look.CAPSULE) { menus.askForSpace() }
    }
    /** New Space alone, with nobody to sign in. */
    private val onlyNewSpace by lazy(LazyThreadSafetyMode.NONE) {
        AccountButton(context, R.string.oa_new_space, AccountButton.Look.PROMINENT_CAPSULE) { menus.askForSpace() }
    }
    private val emptyHint by lazy(LazyThreadSafetyMode.NONE) { context.text(TextStyle.SUBHEADLINE) { it.secondaryLabel } }
    private val empty by lazy(LazyThreadSafetyMode.NONE) { makeEmpty() }
    private val content: SpacesLayout by lazy(LazyThreadSafetyMode.NONE) {
        val pages = FrameLayout(context).apply {
            addView(pager, frame())
            addView(empty, frame())
        }
        SpacesLayout(context, pages, { SpaceStrip(context, it).also { strip = it } }, ::setInsets) { hasRail ->
            this.hasRail = hasRail
            // The sheet is measuring itself now.
            pager.post(::updateBar)
        }
    }

    override fun createView(): View {
        val content = content
        pager.onSelect = workspace::selectSpace
        pager.onMove = {
            header.show(workspace.state.value.spaces, pager)
            pager.nearestId?.let(strip::select)
        }
        strip.onSelect = ::select
        content.whileAttached {
            launch { workspace.state.collect(::update) }
            launch { account.state.map { it.isSignedIn }.distinctUntilChanged().collect(::showEmptyFor) }
            launch { shell.services.favicons.changes.collect { host -> pager.shownPages.forEach { it.refreshIcons(host) } } }
            launch { workspace.state.map { it.sessionError }.distinctUntilChanged().collect { if (it != null) showError(it) } }
        }
        return content
    }

    private var topInset = 0
    private var bottomInset = 0
    private var endInset = 0

    private fun setInsets(top: Int, bottom: Int, end: Int) {
        topInset = top
        bottomInset = bottom
        endInset = end
        pager.shownPages.forEach { it.setBars(top, bottom, end) }
        empty.setPadding(empty.dp(24), top, empty.dp(24), bottom)
    }

    private fun makeEmpty() = context.column {
        gravity = Gravity.CENTER_HORIZONTAL
        addView(context.column { fillEmptyMessage() }, linear(height = 0, weight = 1f))
        addView(EmptyButtons(context, listOf(signIn, newSpace, onlyNewSpace)), linear().apply { topMargin = dp(12) })
        isVisible = false
    }

    private fun LinearLayout.fillEmptyMessage() {
        gravity = Gravity.CENTER
        addView(context.symbol("square.stack", 44f, SymbolWeight.LIGHT) { it.secondaryLabel }, linear())
        val title = context.text(TextStyle.TITLE3, context.getString(R.string.oa_no_spaces_yet))
        for ((label, gap) in listOf(title to 12, emptyHint to 6)) {
            label.centered()
            addView(label, linear().apply { topMargin = dp(gap) })
        }
    }

    /** By the thumb at the bottom, one over the other; side by side on a short screen. */
    private class EmptyButtons(context: Context, private val buttons: List<View>) : LinearLayout(context) {
        init {
            for (button in buttons) addView(button)
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val isRow = resources.configuration.screenHeightDp < 480
            orientation = if (isRow) HORIZONTAL else VERTICAL
            val shown = buttons.filter { it.isVisible }
            for (button in shown) {
                val gap = if (button === shown.first()) 0 else dp(10)
                button.layoutParams = if (isRow) linear(0, weight = 1f).apply { marginStart = gap } else linear().apply { topMargin = gap }
            }
            val width = min(MeasureSpec.getSize(widthSpec), dp(440))
            super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightSpec)
        }
    }

    private fun showEmptyFor(isSignedIn: Boolean) {
        signIn.isVisible = !isSignedIn
        newSpace.isVisible = !isSignedIn
        onlyNewSpace.isVisible = isSignedIn
        emptyHint.setText(
            if (isSignedIn) R.string.oa_create_a_space_to_pin_pages_to
            else R.string.oa_sign_in_to_keep_your_spaces_and_tabs_in_step_with_openarc_on_your_comput,
        )
    }

    private fun select(id: String) = pager.select(id)

    private fun update(state: WorkspaceState) {
        pager.update(state.spaces, state.selectedSpaceId)
        for (page in pager.shownPages) update(page, state)
        header.show(state.spaces, pager)
        strip.update(state.spaces, state.selectedSpaceId)
        empty.isVisible = state.isReady && state.spaces.isEmpty()
        content.updateInsets()
    }

    private fun showError(message: String) {
        Alert(
            context, message,
            actions = listOf(
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
                AlertAction(context.getString(R.string.oa_retry), AlertAction.Role.PREFERRED) {
                    context.activity.lifecycleScope.launch { workspace.retryPersistence() }
                },
            ),
        ).show()
    }

    private fun makePage(spaceId: String): SpacePage = SpacePage(context, spaceId, shell.services.favicons, PageActions(spaceId)).also {
        it.setBars(topInset, bottomInset, endInset)
        update(it, workspace.state.value)
    }

    private fun update(page: SpacePage, state: WorkspaceState) = page.update(
        selectedUrl = state.selectedTab?.takeIf { !it.isPrivate && !it.isBlank }?.url,
        failedUrls = state.tabs.filter { it.page.error != null }.mapTo(HashSet()) { it.url },
    )

    private inner class PageActions(private val spaceId: String) : SpacePage.Actions {
        override fun onClick(row: SidebarRow) {
            when (row) {
                is SidebarRow.Page -> {
                    workspace.openSidebarPage(row.id)
                    shell.showPage()
                }
                is SidebarRow.Folder -> workspace.setFolderExpanded(row.id, !row.isExpanded)
            }
        }

        override fun onMenu(row: SidebarRow, view: View) = menus.showRow(row, spaceId, view)

        override fun rows(spaceId: String, expanded: Set<String>): Sidebar = workspace.sidebar(spaceId, expanded)

        override val canEdit get() = workspace.state.value.canEdit

        override val drops = object : DropRules {
            override fun canDrop(rowIds: List<String>, anchorId: String, position: DropPosition) =
                workspace.canDrop(rowIds, anchorId, position)

            override fun drop(rowIds: List<String>, anchorId: String, position: DropPosition) =
                workspace.drop(rowIds, anchorId, position)

            override fun dropBelow(rowIds: List<String>, spaceId: String) =
                workspace.move(rowIds, PinTarget.Today(spaceId), null)

            override fun onDragEnd() = update(workspace.state.value)
        }
    }

    private companion object {
        const val SHEET_COLOR = 0xFF333333.toInt()
    }
}

/** The Space's name, which opens its menu. While the pages move, each name goes an eighth of its page's way and fades. */
@SuppressLint("ViewConstructor")
private class SpaceHeader(context: Context, onClick: (View) -> Unit) : FrameLayout(context) {
    private val names = mutableMapOf<String, TextView>()

    init {
        checkId = "browser.spaces"
        clipChildren = false
        asButton()
        setOnClickListener(onClick)
        ViewCompat.setAccessibilityHeading(this, true)
    }

    fun show(spaces: List<Space>, pager: SpacePager) {
        for (id in names.keys.filter { id -> spaces.none { it.id == id } }) removeView(names.remove(id))
        for (space in spaces) {
            val distance = pager.titleDistance(space.id)
            val opacity = max(0f, 1 - 2 * abs(distance))
            val name = names[space.id] ?: if (opacity == 0f) continue else name().also { names[space.id] = it }
            name.isVisible = opacity > 0f
            if (name.text != space.title) name.text = space.title
            name.alpha = opacity
            name.translationX = (if (isRtl) -1 else 1) * distance * pager.width / 8
        }
        contentDescription = spaces.firstOrNull { it.id == pager.selectedId }?.title ?: context.getString(R.string.oa_spaces)
        if (spaces.isEmpty() && names[""] == null) names[""] = name().apply { setText(R.string.oa_spaces) }
    }

    private fun name() = context.text(TextStyle.TITLE2).alongRow().apply {
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        this@SpaceHeader.addView(this, frame(height = WRAP, gravity = Gravity.CENTER_VERTICAL).apply { marginStart = dp(18) })
    }
}
