package com.levochkaa.openarc.data.profile

import android.net.Uri
import com.levochkaa.openarc.data.DropPosition
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.Sidebar
import com.levochkaa.openarc.data.SidebarRow
import com.levochkaa.openarc.data.Tab
import uniffi.openarc_core.CoreDropPlan
import uniffi.openarc_core.CoreDropPosition
import uniffi.openarc_core.CoreDropTarget
import uniffi.openarc_core.CoreFolderOperation
import uniffi.openarc_core.CoreIpadSidebarRow
import uniffi.openarc_core.CorePatch
import uniffi.openarc_core.CoreSessionSnapshot
import uniffi.openarc_core.CoreSyncEntityRef
import uniffi.openarc_core.CoreSyncEntityType
import uniffi.openarc_core.CoreSyncFolderCreate
import uniffi.openarc_core.CoreSyncFolderDestination
import uniffi.openarc_core.CoreSyncFolderPatch
import uniffi.openarc_core.CoreSyncFolderTabCreate
import uniffi.openarc_core.CoreSyncSpaceCreate
import uniffi.openarc_core.CoreSyncSpacePatch
import uniffi.openarc_core.CoreSyncTabCreate
import uniffi.openarc_core.CoreSyncTabPatch
import uniffi.openarc_core.CoreTabPlacement
import uniffi.openarc_core.CoreTabSnapshot
import uniffi.openarc_core.coreIpadSidebarRows
import uniffi.openarc_core.coreProfileDocumentApply
import uniffi.openarc_core.coreSidebarDropPlan
import uniffi.openarc_core.coreSidebarDropSource
import uniffi.openarc_core.coreSidebarDropTarget
import uniffi.openarc_core.coreSyncFormatActivity
import uniffi.openarc_core.coreTrimmedTitle

// The Spaces of the account's computers: what their sidebar shows, and its edits. The core decides both.

internal fun ProfileDocument.sidebar(spaceId: String?, expanded: Set<String> = emptySet()): Sidebar {
    val pages = snapshot.tabs.associateBy { it.id }
    val folders = snapshot.pinnedTabFolders.orEmpty().associateBy { it.id }
    val listed = snapshot.tabs.filter { it.placement == CoreTabPlacement.APP || it.spaceId == spaceId }.mapNotNull { it.id }
    val sections = coreIpadSidebarRows(snapshot, defaultSpaceTitle, spaceId, listed, expanded.toList()).map { rows ->
        rows.mapNotNull { row ->
            when (row) {
                is CoreIpadSidebarRow.Tab -> pages[row.id]?.let {
                    SidebarRow.Page(row.id, row.depth.toInt(), pageTitle(it), it.urlString, it.pinnedFolderId)
                }
                is CoreIpadSidebarRow.Folder -> folders[row.id]?.let {
                    SidebarRow.Folder(row.id, row.depth.toInt(), it.title, it.systemImageName, it.isExpanded || it.id in expanded, it.parentFolderId)
                }
            }
        }
    }
    return Sidebar(
        favorites = sections[0].filterIsInstance<SidebarRow.Page>(),
        pinned = sections[1],
        today = sections[2].filterIsInstance<SidebarRow.Page>(),
    )
}

internal fun ProfileDocument.folders(spaceId: String): List<SidebarRow.Folder> {
    val folders = snapshot.pinnedTabFolders.orEmpty().filter { it.spaceId == spaceId }.associateBy { it.id }
    return coreIpadSidebarRows(snapshot, defaultSpaceTitle, spaceId, emptyList(), folders.keys.toList())[1].filterIsInstance<CoreIpadSidebarRow.Folder>().mapNotNull { row ->
        folders[row.id]?.let {
            SidebarRow.Folder(it.id, row.depth.toInt(), it.title, it.systemImageName, it.isExpanded, it.parentFolderId)
        }
    }
}

/** The person's own name for the page, else the page's, else its host. */
internal fun ProfileDocument.pageTitle(page: CoreTabSnapshot): String =
    page.userTitleOverride?.ifEmpty { null } ?: page.pageTitle?.ifEmpty { null }
        ?: if (page.urlString == Tab.BLANK_URL) text(R.string.oa_new_tab) else Uri.parse(page.urlString).host ?: page.urlString

/** The names the person gave to pages, by address. The first page wins where two show one address. */
internal fun ProfileDocument.pageNames(): Map<String, String> = buildMap {
    for (page in snapshot.tabs) page.userTitleOverride?.ifEmpty { null }?.let { putIfAbsent(page.urlString, it) }
}

internal fun ProfileDocument.page(id: String): CoreTabSnapshot? = snapshot.tabs.firstOrNull { it.id == id }

private fun ProfileDocument.apply(vararg operations: CoreFolderOperation): Boolean = edit(change = applying(*operations))

private fun ProfileDocument.applying(vararg operations: CoreFolderOperation) = { spaces: CoreSessionSnapshot ->
    coreProfileDocumentApply(spaces, ProfileDocument.VERSION, operations.asList(), null, defaultSpaceTitle)
}

internal fun ProfileDocument.deleting(pageId: String) = applying(CoreFolderOperation.DeleteTab(pageId))

internal fun ProfileDocument.createSpace(title: String, icon: String): String? {
    val name = coreTrimmedTitle(title) ?: return null
    val id = ProfileDocument.newId()
    val space = CoreSyncSpaceCreate(name, icon, isPinnedSectionCollapsed = false, selectedTabId = null)
    return id.takeIf { apply(CoreFolderOperation.CreateSpace(id, space, null, null)) }
}

internal fun ProfileDocument.renameSpace(id: String, title: String): Boolean {
    val name = coreTrimmedTitle(title) ?: return false
    return apply(CoreFolderOperation.PatchSpace(id, CoreSyncSpacePatch(name, null, null, CorePatch.Unchanged)))
}

/** Deletes the Space with its pinned pages, folders and Today; Favorites stay, and so does the last Space. */
internal fun ProfileDocument.deleteSpace(id: String): Boolean =
    snapshot.spaces.orEmpty().size > 1 && apply(CoreFolderOperation.DeleteSpace(id))

internal fun ProfileDocument.createFolder(title: String, spaceId: String, parentId: String?): String? {
    val name = coreTrimmedTitle(title) ?: return null
    val id = ProfileDocument.newId()
    val folder = CoreSyncFolderCreate(spaceId, parentId, name, null, null)
    return id.takeIf { apply(CoreFolderOperation.CreateFolder(id, folder, null, null)) }
}

internal fun ProfileDocument.renameFolder(id: String, title: String): Boolean {
    val name = coreTrimmedTitle(title) ?: return false
    return apply(CoreFolderOperation.PatchFolder(id, CoreSyncFolderPatch(name, CorePatch.Unchanged, null, null)))
}

internal fun ProfileDocument.setFolderExpanded(id: String, isExpanded: Boolean): Boolean = edit { spaces ->
    val folder = spaces.pinnedTabFolders?.firstOrNull { it.id == id }
    if (folder == null || folder.isExpanded == isExpanded) null else {
        spaces.copy(pinnedTabFolders = spaces.pinnedTabFolders?.map { if (it.id == id) it.copy(isExpanded = isExpanded) else it })
    }
}

internal fun ProfileDocument.deleteFolder(id: String): Boolean = apply(CoreFolderOperation.DeleteFolder(id))

internal fun ProfileDocument.renamePage(id: String, title: String?): Boolean {
    val name = title?.let(::coreTrimmedTitle)
    return apply(
        CoreFolderOperation.PatchTab(id, tabPatch(userTitleOverride = name?.let { CorePatch.Set(it) } ?: CorePatch.Clear)),
    )
}

private fun tabPatch(userTitleOverride: CorePatch) = CoreSyncTabPatch(
    urlString = null, pinnedUrlString = CorePatch.Unchanged, title = CorePatch.Unchanged,
    userTitleOverride = userTitleOverride, faviconUrlString = CorePatch.Unchanged, lastActivityAt = CorePatch.Unchanged,
)

/** Removes the page from its Space on every computer; a Today page goes to the archive. */
internal fun ProfileDocument.removePage(id: String): Boolean {
    val page = page(id) ?: return false
    if (page.placement == CoreTabPlacement.TEMPORARY) return archiveTodayPage(id, pageTitle(page)) != null
    return apply(CoreFolderOperation.DeleteTab(id))
}

/** Adds a page to a Space and returns its id. */
internal fun ProfileDocument.addPage(url: String, title: String, target: PinTarget, spaceId: String, now: Long): String? {
    val destination = destination(target, spaceId)
    val id = ProfileDocument.newId()
    val tab = CoreSyncTabCreate(
        spaceId = destination.spaceId, placement = destination.placement, urlString = url, pinnedUrlString = null,
        title = null, userTitleOverride = null, faviconUrlString = null,
        lastActivityAt = coreSyncFormatActivity(now / 1000.0),
    )
    val create = CoreFolderOperation.CreateTab(id, CoreSyncFolderTabCreate(tab, destination.pinnedFolderId), null, null)
    if (!apply(create)) return null
    setPageTitles(url, title)
    return id
}

/** Names the sidebar's pages at [url] after the page this device loaded there. The titles stay on this device. */
internal fun ProfileDocument.setPageTitles(url: String, title: String) {
    val name = coreTrimmedTitle(title) ?: return
    val differs = { page: CoreTabSnapshot -> page.urlString == url && page.pageTitle != name }
    edit { spaces ->
        if (spaces.tabs.none(differs)) null
        else spaces.copy(tabs = spaces.tabs.map { if (differs(it)) it.copy(pageTitle = name) else it })
    }
}

private fun destination(target: PinTarget, spaceId: String) = when (target) {
    PinTarget.Favorites -> CoreSyncFolderDestination.Tabs(spaceId, CoreTabPlacement.APP, null)
    is PinTarget.Pinned -> CoreSyncFolderDestination.Tabs(target.spaceId, CoreTabPlacement.SPACE_PINNED, target.folderId)
    is PinTarget.Today -> CoreSyncFolderDestination.Tabs(target.spaceId, CoreTabPlacement.TEMPORARY, null)
}

private fun ProfileDocument.reference(id: String): CoreSyncEntityRef? = when {
    page(id) != null -> CoreSyncEntityRef(CoreSyncEntityType.TAB, id)
    snapshot.pinnedTabFolders.orEmpty().any { it.id == id } -> CoreSyncEntityRef(CoreSyncEntityType.FOLDER, id)
    else -> null
}

private fun ProfileDocument.dropPlan(rowIds: List<String>, target: CoreDropTarget): CoreDropPlan? {
    val items = rowIds.map { reference(it) ?: return null }
    val source = coreSidebarDropSource(items, snapshot, defaultSpaceTitle) ?: return null
    return coreSidebarDropPlan(source, target, snapshot, defaultSpaceTitle)
}

private fun ProfileDocument.anchor(id: String, position: DropPosition): CoreDropTarget? {
    val side = when (position) {
        DropPosition.BEFORE -> CoreDropPosition.BEFORE
        DropPosition.AFTER -> CoreDropPosition.AFTER
        DropPosition.INSIDE -> CoreDropPosition.INSIDE
    }
    return reference(id)?.let { coreSidebarDropTarget(it, side, snapshot, defaultSpaceTitle) }
}

private fun ProfileDocument.move(plan: CoreDropPlan, now: Long): Boolean {
    val operation = CoreFolderOperation.Move(plan.items, plan.destination, plan.before, plan.after)
    // Pages that move to Today start their Auto-Archive time now.
    return edit(move = plan.items) {
        coreProfileDocumentApply(it, ProfileDocument.VERSION, listOf(operation), now / 1000.0, defaultSpaceTitle)
    }
}

internal fun ProfileDocument.canDrop(rowIds: List<String>, anchorId: String, position: DropPosition): Boolean =
    canEdit && anchor(anchorId, position)?.let { dropPlan(rowIds, it) } != null

internal fun ProfileDocument.drop(rowIds: List<String>, anchorId: String, position: DropPosition, now: Long): Boolean =
    anchor(anchorId, position)?.let { dropPlan(rowIds, it) }?.let { move(it, now) } == true

internal fun ProfileDocument.move(rowIds: List<String>, target: PinTarget, beforeId: String?, spaceId: String, now: Long): Boolean {
    if (beforeId != null) return drop(rowIds, beforeId, DropPosition.BEFORE, now)
    return dropPlan(rowIds, CoreDropTarget(destination(target, spaceId), null, null))?.let { move(it, now) } == true
}
