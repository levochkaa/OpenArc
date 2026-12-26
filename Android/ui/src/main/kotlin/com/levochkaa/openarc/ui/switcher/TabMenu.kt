package com.levochkaa.openarc.ui.switcher

import android.content.Context
import android.view.View
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.system.Clipboard

/** What a tab's card offers when held. */
internal object TabMenu {
    fun items(
        context: Context,
        shell: Shell,
        tab: Tab,
        anchor: View,
        duplicate: () -> Unit,
        close: () -> Unit,
        /** Closes these tabs; [showing] is the one that comes on screen then. */
        closeMany: (ids: List<String>, showing: String?) -> Unit,
    ): List<MenuItem> = buildList {
        val workspace = shell.workspace
        val isWeb = Favicons.host(tab.url) != null
        val spaceId = workspace.state.value.run { selectedSpaceId ?: spaces.firstOrNull()?.id }
        add(MenuItem(context.getString(if (tab.isPinned) R.string.oa_unpin_tab else R.string.oa_pin_tab), if (tab.isPinned) "pin.slash" else "pin") {
            workspace.setTabPinned(tab.id, !tab.isPinned)
        })
        if (isWeb && !tab.isPrivate && spaceId != null) {
            val pinned = workspace.pinnedPageId(tab.url, spaceId)
            add(MenuItem(context.getString(if (pinned == null) R.string.oa_pin_to_space_2 else R.string.oa_unpin_from_space), "desktopcomputer") {
                if (pinned == null) workspace.pinTab(tab.id, PinTarget.Pinned(spaceId)) else workspace.removePage(pinned)
            })
        }
        if (isWeb) {
            add(MenuItem(context.getString(R.string.oa_share), "square.and.arrow.up") { shell.share(tab.url, tab.title, anchor) })
            add(MenuItem.divider())
            add(MenuItem(context.getString(R.string.oa_copy_link), "link") {
                Clipboard.copyLink(context, tab.url, shell)
            })
        } else if (OpenedFiles.isFile(tab.url)) {
            add(MenuItem(context.getString(R.string.oa_share), "square.and.arrow.up") { shell.share(tab.url, tab.title, anchor) })
            add(MenuItem.divider())
        }
        add(MenuItem(context.getString(R.string.oa_browser_menu_duplicate_tab), "plus.square.on.square", onClick = duplicate))
        add(MenuItem.divider())
        add(MenuItem(context.getString(R.string.oa_close_tab), "xmark", isDestructive = true, onClick = close))
        // Pinned tabs stay; only the one the menu is for goes with the rest.
        val others = workspace.state.value.switcherTabs.filter { it.isPrivate == tab.isPrivate && !it.isPinned && it.id != tab.id }.map { it.id }
        if (others.isNotEmpty()) {
            add(MenuItem(context.getString(R.string.oa_close_other_tabs), "xmark.rectangle", isDestructive = true) {
                closeMany(others, tab.id)
            })
            add(MenuItem(context.getString(R.string.oa_close_all_tabs), "xmark.circle", isDestructive = true) {
                closeMany(others + tab.id, null)
            })
        }
    }
}
