package com.levochkaa.openarc.data

import android.graphics.Bitmap
import android.graphics.Rect
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.PageAuthentication
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.engine.PageScroll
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
    /** What the person named the page of a Space this tab shows. It goes before [title]. */
    val name: String? = null,
    /** Kept at the start of the switcher, and open when the others close. */
    val isPinned: Boolean = false,
    /** The tab on screen as a page, or a link on it, opened this one: Back past the first page closes it and leads there. */
    val openerId: String? = null,
) {
    /** Shows no page: one a site opened empty and wrote into is a page all the same. */
    val isBlank: Boolean get() = url == BLANK_URL && !page.isScripted

    /** The chat this tab shows in place of a page, from `openarc://chat/<id>`. */
    val chatId: String? get() = url.removePrefix(CHAT_PREFIX).takeIf { it != url }

    companion object {
        const val BLANK_URL = "about:blank"
        const val CHAT_PREFIX = "openarc://chat/"
    }
}

/**
 * Tabs that closed together: archive entries by tab, the switcher as it was, the tab on screen, and the blank tab that
 * took their place when none stayed.
 */
class ClosedTabs internal constructor(
    val archiveIds: Map<String, String>, internal val order: List<String>, internal val selectedId: String?,
    internal val blankId: String?,
)

/** What a window shows. A new value replaces the old one whole. */
data class WorkspaceState(
    val isReady: Boolean = false,
    val isRestoring: Boolean = false,
    /** Oldest first: this device's tabs, then the window's private ones. */
    val tabs: List<Tab> = emptyList(),
    val selectedTabId: String? = null,
    /** The switcher's order: pinned tabs, then the others from oldest to newest (`coreMobileSwitcherOrder`). */
    val switcherTabIds: List<String> = emptyList(),
    /** The computers' Spaces, for the Spaces sheet. */
    val spaces: List<Space> = emptyList(),
    val selectedSpaceId: String? = null,
    /** The selected Space's rows and the Favorites, in order. */
    val sidebar: Sidebar = Sidebar(),
    val canEdit: Boolean = true,
    val navigationError: String? = null,
    /** Grows with each [navigationError]: two refused addresses in a row have the same text. */
    val navigationErrorCount: Int = 0,
    val sessionError: String? = null,
    /** False while changes wait for Retry or the archive is changing. */
    val canManageArchive: Boolean = true,
    /** Changes with every change of the archive: read its pages again. */
    val archiveRevision: Int = 0,
    val archiveError: String? = null,
    /** Auto-Archive could not save, load or check: set [Workspace.tabLifetime] again or call [Workspace.reloadTabLifetime]. */
    val tabLifetimeError: String? = null,
    /** Counts links other apps opened here, so a launch shows the page and not the search it opens with. */
    val openedLinkCount: Int = 0,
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

    /** Only for [Workspace.move]: a page of the sidebar goes to the Space's Today. */
    data class Today(val spaceId: String) : PinTarget
}

/** Where a dragged row lands beside or in another one. */
enum class DropPosition { BEFORE, AFTER, INSIDE }

/** A page the search panel can offer without the web: [id] goes to [Workspace.openSearchCandidate]. */
data class SearchCandidate(val id: String, val title: String, val url: String, val location: String)

/** One row of the Archive. */
data class ArchiveEntry(
    val id: String,
    val title: String,
    val url: String,
    /** Milliseconds since 1970. */
    val archivedAt: Long,
    val closedBy: CloseKind,
    /** Set when the row is a deleted Space or folder with its tabs. */
    val group: Group? = null,
) {
    enum class CloseKind { MANUAL, AUTOMATIC, DELETED_CONTAINER }

    data class Group(val isSpace: Boolean, val title: String, val icon: String?, val tabCount: Int)
}

/** [canRetry] is false when only another query helps. */
class ArchiveException(message: String, val canRetry: Boolean) : Exception(message)

/** [cursor] reads the next page; null after the last. */
data class ArchivePage(val entries: List<ArchiveEntry>, val cursor: String?)

/** What the pages of a window ask the person, one at a time. */
interface PageRequests {
    val engine: PageEngine

    val dialog: StateFlow<PageDialog?>
    val authentication: StateFlow<PageAuthentication?>
    val permission: StateFlow<PagePermissionRequest?>

    fun answer(dialogId: String, response: PageDialogResponse)

    fun answer(authenticationId: String, response: PageAuthenticationResponse)

    fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean)
}

/**
 * One window's tabs, and the profile every window shares behind them. It is the iOS app's `BrowserMobileWorkspace` with
 * the parts of `BrowserMobileProfileDocument` a window needs. Main thread only; [state] changes before a call returns.
 */
interface Workspace : PageRequests {
    val state: StateFlow<WorkspaceState>

    val extensions: EngineExtensions?

    var listener: Listener?

    interface Listener {
        /** The selected page opened a tab, which is about to be selected; its page can fly into the tab stack. */
        fun onPageOpensTab() {}

        /** A tab joined the stack without being shown. */
        fun onTabOpensInBackground() {}

        /** An extension sent the person to the browser's page of extensions, or of the one with [id]. */
        fun onExtensionSettings(id: String?) {}

        // The engine's events the model has no use for; see [PageEngine.Listener].
        fun onLongPress(hit: PageHit) {}

        /** The cursor of the selected, ordinary page came to a field for a password. */
        fun onPasswordField() {}

        /** The selected page's site asked for a passkey, and no password manager offered one. */
        fun onPasskeyRefused() {}

        /** The selected page follows a link [app] claims too; [open] hands it over. */
        fun onAppLink(pageId: String, app: String, open: () -> Unit) {}

        fun onFullscreen(pageId: String, isFullscreen: Boolean) {}

        fun onScroll(pageId: String, scroll: PageScroll) {}

        fun onBar(pageId: String, down: Int) {}

        fun onPull(pageId: String, distance: Float, released: Boolean) {}
    }

    suspend fun restore()

    // Tabs
    fun newTab()

    fun newPrivateTab()

    /** Resolves [input] as the address bar does: an address, a site search or a web search. */
    fun submit(input: String)

    fun submitInNewTab(input: String, isPrivate: Boolean = false)

    fun openLink(url: String, inBackground: Boolean, isPrivate: Boolean = false)

    /**
     * A web address, or a file's from [com.levochkaa.openarc.data.files.OpenedFiles]. [isForBrowser]: the app named this
     * browser, so where the link redirects stays here.
     */
    fun openLinkFromAnotherApp(url: String, isForBrowser: Boolean = false)

    fun openChat(id: String)

    fun selectTab(id: String)

    /** Selects without changing the switcher's order. */
    fun selectTabInPlace(id: String)

    /** Returns the archive entry's id, for Undo. */
    fun closeTab(id: String): String?

    /** Closes several tabs at once. [showing] is a tab that stays and comes on screen; null leaves the choice open. */
    fun closeTabs(ids: List<String>, showing: String? = null): ClosedTabs?

    /**
     * Opens the tabs of one [closeTabs] or of a single [closeTab] again, each in its place, and shows the one that
     * showed before. Returns their new ids by the old ones; private and blank tabs are gone.
     */
    fun reopen(closed: ClosedTabs): Map<String, String>

    /** Keeps a tab at the start of the switcher, or lets it go. */
    fun setTabPinned(id: String, isPinned: Boolean)

    /** Puts a tab before another one of the switcher, or last with null: among the pinned tabs or the others, which pins or unpins it. */
    fun moveTab(id: String, before: String?, isPinned: Boolean)

    fun duplicateTab(id: String)

    /** Forgets where each tab has been, as the person clears the history; the engine does it for the pages it holds. */
    fun forgetHistory() = Unit

    // The selected page
    fun goBack()

    fun goForward()

    fun reload()

    fun reloadOrStop()

    /** Called while the open tab's page still shows, right before another tab takes its place. */
    var onLeaving: (Tab) -> Unit

    fun snapshot(tabId: String, area: Rect?, width: Int, completion: (Bitmap?) -> Unit)

    /** See [com.levochkaa.openarc.engine.PageEngine.picture]. */
    fun picture(tabId: String, width: Int, completion: (Bitmap?) -> Unit) = snapshot(tabId, null, width, completion)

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

    /** The folders in [expanded] show their rows too, such as one a drag is held over. */
    fun sidebar(spaceId: String, expanded: Set<String> = emptySet()): Sidebar

    /** Every folder of a Space with its level, for Move To and Pin menus. */
    fun folders(spaceId: String): List<SidebarRow.Folder>

    fun move(rowIds: List<String>, target: PinTarget, beforeId: String?): Boolean

    /** Whether [rowIds], in sidebar order, may land at [anchorId]; with [DropPosition.INSIDE], also open that folder. */
    fun canDrop(rowIds: List<String>, anchorId: String, position: DropPosition): Boolean = false

    fun drop(rowIds: List<String>, anchorId: String, position: DropPosition): Boolean = false

    /** Adds the selected page as a copy; the tab stays. */
    fun pin(target: PinTarget): Boolean

    /** The page pinned in any Space at this address. Favorites are the computer's own. */
    fun pinnedPageId(url: String): String?

    /** [pin] for a tab of the switcher, which stays where it is. */
    fun pinTab(id: String, target: PinTarget): Boolean = false

    /** The page showing this address among the Space's pinned ones. */
    fun pinnedPageId(url: String, spaceId: String): String? = null

    // Search
    /** The tab on screen, the other open tabs from the top of the stack, then Favorites and pinned pages. */
    fun searchCandidates(): List<SearchCandidate> = emptyList()

    /** Archived pages that match, to list after [searchCandidates]. */
    suspend fun searchArchive(query: String, limit: Int = 3): List<SearchCandidate> = emptyList()

    /** Shows the tab, or opens the sidebar's or archive's page as one. */
    fun openSearchCandidate(id: String) {}

    // Archive
    /** Throws [ArchiveException] with a text to show. */
    suspend fun loadArchive(query: String, cursor: String? = null): ArchivePage

    fun restoreArchived(id: String, openerId: String? = null): Boolean

    suspend fun deleteArchived(id: String): Boolean

    suspend fun clearArchive(): Boolean

    /**
     * Marks the archive as it is now. Take it before asking, so tabs archived meanwhile stay. Throws [ArchiveException].
     */
    suspend fun archiveBoundary(): Long = Long.MAX_VALUE

    suspend fun clearArchive(boundary: Long): Boolean = clearArchive()

    /** Null keeps inactive tabs. The keys are the iOS app's: `12h`, `24h`, `3d`, `7d`, `30d`. */
    var tabLifetime: String?

    /** Reads [tabLifetime] again after [WorkspaceState.tabLifetimeError]. */
    suspend fun reloadTabLifetime() = Unit

    // Lifecycle
    fun setActive(isActive: Boolean)

    suspend fun flush(): Boolean

    /** Writes changes again after [WorkspaceState.sessionError]. */
    suspend fun retryPersistence(): Boolean = flush()

    fun shutdown()
}
