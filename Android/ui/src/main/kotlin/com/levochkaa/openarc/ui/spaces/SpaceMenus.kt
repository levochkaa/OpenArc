package com.levochkaa.openarc.ui.spaces

import android.content.Context
import android.view.View
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.SidebarRow
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.AlertField
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus

/** The menus of the Spaces sheet: a Space's, a page's and a folder's. */
internal class SpaceMenus(private val context: Context, private val workspace: Workspace, private val onSelect: (String) -> Unit) {
    private val canEdit get() = workspace.state.value.canEdit

    private fun text(id: Int, vararg arguments: Any) = context.getString(id, *arguments)

    /** [listsSpaces] is for where no rail shows them all. */
    fun showSpace(anchor: View, listsSpaces: Boolean) {
        val state = workspace.state.value
        val current = state.spaces.firstOrNull { it.id == state.selectedSpaceId }
        Menus.show(anchor, buildList {
            if (listsSpaces) state.spaces.mapTo(this) { space ->
                MenuItem(space.title, space.icon, isChecked = space.id == current?.id) { onSelect(space.id) }
            }
            if (isNotEmpty()) add(MenuItem.divider())
            add(edit(R.string.oa_new_space, "plus", ::askForSpace))
            if (current == null) return@buildList
            add(edit(R.string.oa_rename_space, "pencil") {
                ask(R.string.oa_rename_space, current.title) { workspace.renameSpace(current.id, it) }
            })
            add(edit(R.string.oa_new_folder, "folder.badge.plus") {
                ask(R.string.oa_new_folder) { workspace.createFolder(it, current.id) }
            })
            add(MenuItem(text(R.string.oa_delete_space), "trash", isDestructive = true, isEnabled = canEdit && state.spaces.size > 1) {
                confirm(
                    R.string.oa_delete_space,
                    text(R.string.oa_deleting_arg_removes_its_pinned_tabs_folders_and_today_tabs_favorites_ar, current.title),
                ) { deleteSpace(current.id) }
            })
        })
    }

    fun askForSpace() = ask(R.string.oa_new_space) { title -> workspace.createSpace(title)?.let(workspace::selectSpace) }

    private fun deleteSpace(id: String) {
        val spaces = workspace.state.value.spaces
        val index = spaces.indexOfFirst { it.id == id }
        if (index < 0 || spaces.size < 2) return
        // Its neighbor shows next, as when a tab closes.
        if (workspace.state.value.selectedSpaceId == id) workspace.selectSpace(spaces[if (index > 0) index - 1 else 1].id)
        workspace.deleteSpace(id)
    }

    fun showRow(row: SidebarRow, spaceId: String, anchor: View): () -> Unit = Menus.show(
        anchor,
        when (row) {
            is SidebarRow.Page -> page(row, spaceId)
            is SidebarRow.Folder -> folder(row, spaceId)
        },
    )

    private fun page(row: SidebarRow.Page, spaceId: String): List<MenuItem> = buildList {
        val sidebar = workspace.sidebar(spaceId)
        val isFavorite = sidebar.favorites.any { it.id == row.id }
        val isToday = sidebar.today.any { it.id == row.id }
        fun move(target: PinTarget): () -> Unit = { workspace.move(listOf(row.id), target, null) }
        if (isToday) add(edit(R.string.oa_pin, "pin", move(PinTarget.Pinned(spaceId))))
        else if (!isFavorite) add(edit(R.string.oa_unpin, "pin.slash", move(PinTarget.Today(spaceId))))
        if (isFavorite) add(edit(R.string.oa_remove_from_favorites, "star", move(PinTarget.Today(spaceId))))
        else add(edit(R.string.oa_add_to_favorites, "star", move(PinTarget.Favorites)))
        add(edit(R.string.oa_rename, "pencil") {
            // An empty name brings the page's own title back.
            ask(R.string.oa_rename, row.title, allowsEmpty = true) { workspace.renamePage(row.id, it.ifEmpty { null }) }
        })
        add(moveTo(row))
        add(MenuItem(text(if (isToday) R.string.oa_close_tab else R.string.oa_remove), "xmark", isDestructive = true, isEnabled = canEdit) {
            workspace.removePage(row.id)
        })
    }

    private fun folder(row: SidebarRow.Folder, spaceId: String): List<MenuItem> = listOf(
        edit(R.string.oa_rename, "pencil") { ask(R.string.oa_rename, row.title) { workspace.renameFolder(row.id, it) } },
        edit(R.string.oa_new_folder, "folder.badge.plus") {
            ask(R.string.oa_new_folder) { workspace.createFolder(it, spaceId, row.id) }
        },
        moveTo(row),
        MenuItem(text(R.string.oa_delete_folder_and_contents), "trash", isDestructive = true, isEnabled = canEdit) {
            confirm(R.string.oa_delete_folder_and_contents, row.title) { workspace.deleteFolder(row.id) }
        },
    )

    /** Every Space with its pinned pages, Today and each folder by its path. A folder cannot go to Today or into itself. */
    private fun moveTo(row: SidebarRow): MenuItem {
        fun target(title: String, target: PinTarget) =
            MenuItem(title, isEnabled = canEdit) { workspace.move(listOf(row.id), target, null) }
        return MenuItem(text(R.string.oa_move_to), "folder", isEnabled = canEdit, submenu = workspace.state.value.spaces.map { space ->
            val folders = workspace.folders(space.id)
            MenuItem(space.title, space.icon, submenu = buildList {
                add(target(text(R.string.oa_pinned), PinTarget.Pinned(space.id)))
                if (row is SidebarRow.Page) add(target(text(R.string.oa_today), PinTarget.Today(space.id)))
                for (folder in folders) {
                    if (folders.around(folder).any { it.id == row.id }) continue
                    add(target(folders.path(folder), PinTarget.Pinned(space.id, folder.id)))
                }
            })
        })
    }

    private fun edit(title: Int, symbol: String, run: () -> Unit) = MenuItem(text(title), symbol, isEnabled = canEdit, onClick = run)

    private fun ask(title: Int, value: String = "", allowsEmpty: Boolean = false, onSave: (String) -> Unit) {
        Alert(
            context, text(title), fields = listOf(AlertField("", value, id = "browser.prompt.name")),
            actions = listOf(
                AlertAction(text(R.string.oa_cancel), AlertAction.Role.CANCEL),
                AlertAction(text(R.string.oa_save), AlertAction.Role.PREFERRED) { texts ->
                    val name = texts.first().trim()
                    if (allowsEmpty || name.isNotEmpty()) onSave(name)
                },
            ),
        ).show()
    }

    private fun confirm(title: Int, message: String, onDelete: () -> Unit) {
        Alert(
            context, text(title), message,
            actions = listOf(
                AlertAction(text(R.string.oa_cancel), AlertAction.Role.CANCEL),
                AlertAction(text(R.string.oa_delete), AlertAction.Role.DESTRUCTIVE) { onDelete() },
            ),
        ).show()
    }
}

/** [folder] and the folders around it, the innermost first. */
private fun List<SidebarRow.Folder>.around(folder: SidebarRow.Folder): List<SidebarRow.Folder> =
    generateSequence(folder) { inner -> firstOrNull { it.id == inner.parentId } }.take(size).toList()

/** The names of the folders around [folder] and its own, "Work / Docs", for menus. */
internal fun List<SidebarRow.Folder>.path(folder: SidebarRow.Folder): String =
    around(folder).reversed().joinToString(" / ") { it.title }
