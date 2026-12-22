package com.levochkaa.openarc.data

import android.graphics.Bitmap
import android.graphics.Rect
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.PageAuthentication
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.engine.PageState
import kotlinx.coroutines.flow.StateFlow

/** One tab of this device. [id] is stable across launches; [pageId] is its page in this window's engine. */
data class Tab(
    val id: String,
    val pageId: String,
    val url: String,
    val title: String,
    val page: PageState,
    val isPrivate: Boolean = false,
) {
    val isBlank: Boolean get() = url == BLANK_URL

    /** The chat this tab shows in place of a page, from `openarc://chat/<id>`. */
    val chatId: String? get() = url.removePrefix(CHAT_PREFIX).takeIf { it != url }

    companion object {
        const val BLANK_URL = "about:blank"
        const val CHAT_PREFIX = "openarc://chat/"
    }
}

/** What a window shows. A new value replaces the old one whole. */
data class WorkspaceState(
    val isReady: Boolean = false,
    val isRestoring: Boolean = false,
    /** Oldest first: this device's tabs, then the window's private ones. */
    val tabs: List<Tab> = emptyList(),
    val selectedTabId: String? = null,
    /** The switcher's order, oldest to newest (`coreMobileSwitcherOrder`). */
    val switcherTabIds: List<String> = emptyList(),
    /** The computers' Spaces, for the Spaces sheet. */
    val spaces: List<Space> = emptyList(),
    val selectedSpaceId: String? = null,
    /** The selected Space's rows and the Favorites, in order. */
    val sidebar: Sidebar = Sidebar(),
    val canEdit: Boolean = true,
    val navigationError: String? = null,
    val sessionError: String? = null,
) {
    val selectedTab: Tab? get() = tabs.firstOrNull { it.id == selectedTabId }

    val switcherTabs: List<Tab> get() = switcherTabIds.mapNotNull { id -> tabs.firstOrNull { it.id == id } }
}

/** [icon] is an SF Symbol's name or an emoji, as the computers store it. */
data class Space(val id: String, val title: String, val icon: String)

data class Sidebar(
    val favorites: List<SidebarRow.Page> = emptyList(),
    val pinned: List<SidebarRow> = emptyList(),
    val today: List<SidebarRow.Page> = emptyList(),
)

sealed interface SidebarRow {
    val id: String

    /** Folder levels above the row. */
    val depth: Int

    data class Page(
        override val id: String,
        override val depth: Int,
        val title: String,
        val url: String,
        val folderId: String?,
    ) : SidebarRow

    data class Folder(
        override val id: String,
        override val depth: Int,
        val title: String,
        val icon: String?,
        val isExpanded: Boolean,
        val parentId: String?,
    ) : SidebarRow
}

/** Where a page goes when it is pinned. */
sealed interface PinTarget {
    data object Favorites : PinTarget

    data class Pinned(val spaceId: String, val folderId: String? = null) : PinTarget
}

/** One row of the Archive. */
data class ArchiveEntry(
    val id: String,
    val title: String,
    val url: String,
    val archivedAt: Long,
    val closedBy: CloseKind,
    /** Set when the row is a deleted Space or folder with its tabs. */
    val group: Group? = null,
) {
    enum class CloseKind { MANUAL, AUTOMATIC, DELETED_CONTAINER }

    data class Group(val isSpace: Boolean, val title: String, val icon: String?, val tabCount: Int)
}

/** [cursor] reads the next page; null after the last. */
data class ArchivePage(val entries: List<ArchiveEntry>, val cursor: String?)

/**
 * One window's tabs, and the profile every window shares behind them. It is the iOS app's `BrowserMobileWorkspace` with
 * the parts of `BrowserMobileProfileDocument` a window needs. Main thread only; [state] changes before a call returns.
 */
interface Workspace {
    val state: StateFlow<WorkspaceState>

    val engine: PageEngine

    val extensions: EngineExtensions?

    /** Requests waiting for the person, one at a time. */
    val dialog: StateFlow<PageDialog?>
    val authentication: StateFlow<PageAuthentication?>
    val permission: StateFlow<PagePermissionRequest?>

    var listener: Listener?

    interface Listener {
        /** The selected page opened a tab, which is about to be selected; its page can fly into the tab stack. */
        fun onPageOpensTab() {}

        /** A tab joined the stack without being shown. */
        fun onTabOpensInBackground() {}
    }

    suspend fun restore()

    // Tabs
    fun newTab()

    fun newPrivateTab()

    /** Resolves [input] as the address bar does: an address, a site search or a web search. */
    fun submit(input: String)

    fun submitInNewTab(input: String, isPrivate: Boolean = false)

    fun openLink(url: String, inBackground: Boolean, isPrivate: Boolean = false)

    fun openLinkFromAnotherApp(url: String)

    fun openChat(id: String)

    fun selectTab(id: String)

    /** Selects without changing the switcher's order. */
    fun selectTabInPlace(id: String)

    /** Returns the archive entry's id, for Undo. */
    fun closeTab(id: String): String?

    fun closeOtherTabs(id: String)

    fun closeAllTabs(isPrivate: Boolean)

    fun duplicateTab(id: String)

    /** Brings back the tab closed last. */
    fun reopenClosedTab(): Boolean

    // The selected page
    fun goBack()

    fun goForward()

    fun reload()

    fun reloadOrStop()

    fun snapshot(tabId: String, area: Rect?, width: Int, completion: (Bitmap?) -> Unit)

    fun answer(dialogId: String, response: PageDialogResponse)

    fun answer(authenticationId: String, response: PageAuthenticationResponse)

    fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean)

    // Spaces
    fun selectSpace(id: String)

    /** Opens a sidebar page's address as a tab, or selects the tab that shows it. */
    fun openSidebarPage(id: String)

    fun createSpace(title: String, icon: String = "globe"): String?

    fun renameSpace(id: String, title: String): Boolean

    fun deleteSpace(id: String): Boolean

    fun createFolder(title: String, spaceId: String, parentId: String? = null): String?

    fun renameFolder(id: String, title: String): Boolean

    fun setFolderExpanded(id: String, isExpanded: Boolean): Boolean

    fun deleteFolder(id: String): Boolean

    fun renamePage(id: String, title: String?): Boolean

    fun removePage(id: String): Boolean

    fun sidebar(spaceId: String): Sidebar

    /** Every folder of a Space with its level, for Move To and Pin menus. */
    fun folders(spaceId: String): List<SidebarRow.Folder>

    fun move(rowIds: List<String>, target: PinTarget, beforeId: String?): Boolean

    /** Adds the selected page as a copy; the tab stays. */
    fun pin(target: PinTarget): Boolean

    /** The sidebar page showing this address, which Unpin removes. */
    fun pinnedPageId(url: String): String?

    // Archive
    fun archivePage(query: String, cursor: String? = null): ArchivePage

    fun restoreArchived(id: String): Boolean

    suspend fun deleteArchived(id: String): Boolean

    suspend fun clearArchive(): Boolean

    /** Null keeps inactive tabs. The keys are the iOS app's: `12h`, `24h`, `3d`, `7d`, `30d`. */
    var tabLifetime: String?

    // Lifecycle
    fun setActive(isActive: Boolean)

    suspend fun flush(): Boolean

    fun shutdown()
}
