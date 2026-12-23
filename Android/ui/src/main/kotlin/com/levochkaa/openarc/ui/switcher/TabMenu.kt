package com.levochkaa.openarc.ui.switcher

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.view.View
import androidx.core.net.toUri
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.MenuItem

/** What a tab's card offers when held. */
internal object TabMenu {
    fun items(
        context: Context,
        shell: Shell,
        tab: Tab,
        anchor: View,
        duplicate: () -> Unit,
        close: () -> Unit,
        /** Closes these tabs with the given action of the workspace. */
        closeMany: (ids: List<String>, action: () -> Unit) -> Unit,
    ): List<MenuItem> = buildList {
        val workspace = shell.workspace
        val isWeb = Favicons.host(tab.url) != null
        val spaceId = workspace.state.value.run { selectedSpaceId ?: spaces.firstOrNull()?.id }
        if (isWeb && !tab.isPrivate && spaceId != null) {
            val pinned = workspace.pinnedPageId(tab.url, spaceId)
            add(MenuItem(context.getString(if (pinned == null) R.string.oa_pin else R.string.oa_unpin), if (pinned == null) "pin" else "pin.slash") {
                if (pinned == null) workspace.pinTab(tab.id, PinTarget.Pinned(spaceId)) else workspace.removePage(pinned)
            })
        }
        if (isWeb) {
            add(MenuItem(context.getString(R.string.oa_share), "square.and.arrow.up") { shell.share(tab.url, tab.title, anchor) })
            add(MenuItem.divider())
            add(MenuItem(context.getString(R.string.oa_copy_link), "link") {
                context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newRawUri(null, tab.url.toUri()))
            })
        }
        add(MenuItem(context.getString(R.string.oa_browser_menu_duplicate_tab), "plus.square.on.square", onClick = duplicate))
        add(MenuItem.divider())
        add(MenuItem(context.getString(R.string.oa_close_tab), "xmark", isDestructive = true, onClick = close))
        val alike = workspace.state.value.switcherTabs.filter { it.isPrivate == tab.isPrivate }.map { it.id }
        if (alike.size > 1) {
            add(MenuItem(context.getString(R.string.oa_close_other_tabs), "xmark.rectangle", isDestructive = true) {
                closeMany(alike - tab.id) { workspace.closeOtherTabs(tab.id) }
            })
            add(MenuItem(context.getString(R.string.oa_close_all_tabs), "xmark.circle", isDestructive = true) {
                closeMany(alike) { workspace.closeAllTabs(tab.isPrivate) }
            })
        }
    }
}
