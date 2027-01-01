package com.levochkaa.openarc.data.workspace

import android.app.Activity
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Rect
import android.net.Uri
import android.os.Bundle
import com.levochkaa.openarc.data.ArchiveEntry
import com.levochkaa.openarc.data.ArchiveException
import com.levochkaa.openarc.data.ArchivePage
import com.levochkaa.openarc.data.ClosedTabs
import com.levochkaa.openarc.data.DropPosition
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.SearchCandidate
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.Sidebar
import com.levochkaa.openarc.data.SidebarRow
import com.levochkaa.openarc.data.Space
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.data.WorkspaceState
import com.levochkaa.openarc.data.ai.ChatFiles
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.data.profile.ProfileDocument
import com.levochkaa.openarc.data.profile.TabAddress
import com.levochkaa.openarc.data.profile.addPage
import com.levochkaa.openarc.data.profile.canDrop
import com.levochkaa.openarc.data.profile.createFolder
import com.levochkaa.openarc.data.profile.createSpace
import com.levochkaa.openarc.data.profile.deleteFolder
import com.levochkaa.openarc.data.profile.deleteSpace
import com.levochkaa.openarc.data.profile.drop
import com.levochkaa.openarc.data.profile.folders
import com.levochkaa.openarc.data.profile.move
import com.levochkaa.openarc.data.profile.moved
import com.levochkaa.openarc.data.profile.page
import com.levochkaa.openarc.data.profile.pageNames
import com.levochkaa.openarc.data.profile.pageTitle
import com.levochkaa.openarc.data.profile.removePage
import com.levochkaa.openarc.data.profile.renameFolder
import com.levochkaa.openarc.data.profile.renamePage
import com.levochkaa.openarc.data.profile.renameSpace
import com.levochkaa.openarc.data.profile.setFolderExpanded
import com.levochkaa.openarc.data.profile.setPageTitles
import com.levochkaa.openarc.data.profile.sidebar
import com.levochkaa.openarc.data.search.AddressResolver
import com.levochkaa.openarc.data.search.RemovedSuggestions
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.PageAuthentication
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.PageState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import uniffi.openarc_core.CoreSessionSnapshot
import uniffi.openarc_core.CoreSwitcherTab
import uniffi.openarc_core.CoreTabArchiveCloseKind
import uniffi.openarc_core.CoreTabArchiveCursor
import uniffi.openarc_core.CoreTabArchiveEntry
import uniffi.openarc_core.CoreTabArchiveGroupKind
import uniffi.openarc_core.CoreTabPlacement
import uniffi.openarc_core.coreMobileSwitcherOrder

/**
 * One window over the shared [ProfileDocument]. The document's tabs show in every window, each window with its own
 * selection, order and pages; private tabs belong to this window and live only in its memory.
 *
 * A tab gets a page in the engine when it is first shown, from its saved history or else from its address. With an
 * extension on, the others get theirs after the launch, without loading: an extension sees only tabs with a page.
 */
class BrowserWorkspace internal constructor(
    private val context: Context,
    private val window: WindowMemory,
    override val engine: PageEngine,
    override val extensions: EngineExtensions?,
    private val settings: Settings,
    private val loadProfile: suspend () -> ProfileDocument,
    private val scope: CoroutineScope,
    private val copyChat: (String) -> String?,
    private val opensPrivately: (String) -> Boolean,
    private val clock: () -> Long = System::currentTimeMillis,
) : Workspace {
    /** A tab as this window holds it. */
    private class Entry(var tab: Tab) {
        /** The engine has the page. */
        var isOpen = false

        /** The document's address as this window last saw it; another one means another window navigated. */
        var savedUrl = tab.url

        /** The page repeats a navigation of another window, so its redirects are not written back. */
        var isFollowing = false

        /** The page's history changed after it was saved. */
        var isDirty = false

        /** The page is of no use and closes in a moment. */
        var isLeaving = false
        val id get() = tab.id
    }

    private class Spaces(
        val snapshot: CoreSessionSnapshot, val selected: String?, val list: List<Space>, val sidebar: Sidebar,
        /** By address. */
        val pageNames: Map<String, String>,
    )

    private val resolver = AddressResolver(settings)
    private val removedSuggestions = RemovedSuggestions(settings)

    private var document: ProfileDocument? = null
    private var entries = listOf<Entry>()
    private var selectedTabId: String? = null
    private var recent = listOf<String>()
    private var switcher = listOf<String>()
    private var selectedSpaceId = window.spaceId
    private var spaces: Spaces? = null
    private var isRestoring = false
    private var isReady = false
    private var isClosed = false
    private var isActive = false
    private var keepsOrder = false
    private var popupPageId: String? = null
    private var restoreError: String? = null
    private var navigationError: String? = null
    private var navigationErrorCount = 0
    private var openedLinkCount = 0
    private var pendingLinks = listOf<Pair<String, Boolean>>()
    private val permissions = mutableListOf<PagePermissionRequest>()

    /** Pinned private tabs; the profile knows the others. */
    private var privatePins = listOf<String>()
    private var saving: Job? = null
    private var hasExtensions = false
    private var opening: Job? = null

    private val shown = MutableStateFlow(WorkspaceState())
    private val shownDialog = MutableStateFlow<PageDialog?>(null)
    private val shownAuthentication = MutableStateFlow<PageAuthentication?>(null)
    private val shownPermission = MutableStateFlow<PagePermissionRequest?>(null)

    override val state: StateFlow<WorkspaceState> = shown.asStateFlow()
    override val dialog: StateFlow<PageDialog?> = shownDialog.asStateFlow()
    override val authentication: StateFlow<PageAuthentication?> = shownAuthentication.asStateFlow()
    override val permission: StateFlow<PagePermissionRequest?> = shownPermission.asStateFlow()
    override var listener: Workspace.Listener? = null

    private val selected: Entry? get() = entries.firstOrNull { it.id == selectedTabId }
    private val canEdit: Boolean get() = isReady && !isClosed && document?.canEdit == true

    init {
        engine.listener = PageEvents()
        extensions?.let {
            scope.launch {
                it.installed.collect { all ->
                    hasExtensions = all.any { it.isEnabled }
                    openWaiting()
                }
            }
        }
    }

    /** Keeps which window this is through the activity's recreation and the process's death. */
    fun save(outState: Bundle) = outState.putString(WINDOW_KEY, window.id)

    // Launch

    override suspend fun restore() {
        if (isClosed || isReady || isRestoring) return
        isRestoring = true
        restoreError = null
        publish()
        try {
            val document = loadProfile()
            if (isClosed) return
            this.document = document
            // Until its tabs are back, no window may archive what this one is about to show.
            updateLease()
            document.pageStates.preload((listOfNotNull(window.tabId) + window.recent).distinct().take(PRELOADED_TABS))
            if (isClosed) return
            document.observe(profileObserver)
            recent = window.recent
            switcher = window.switcher
            selectedTabId = window.tabId?.takeIf { document.tab(it) != null }
                ?: recent.firstOrNull { document.tab(it) != null } ?: document.tabs.lastOrNull()?.id
            isRestoring = false
            isReady = true
            applyProfile()
            recordActivity()
            pendingLinks.also { pendingLinks = emptyList() }.forEach { (url, isForBrowser) -> openLinkFromAnotherApp(url, isForBrowser) }
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            restoreError = text(R.string.oa_tabs_could_not_be_loaded_try_again)
        } finally {
            isRestoring = false
            publish()
        }
    }

    private val profileObserver = { applyProfile() }

    /** Takes the document's tabs over, keeping what this window's pages show, and moves the selection off a closed one. */
    private fun applyProfile() {
        val document = document ?: return
        if (isClosed || !isReady) return
        val previous = entries.associateBy { it.id }
        val oldIndex = entries.indexOfFirst { it.id == selectedTabId }.coerceAtLeast(0)
        val reload = mutableListOf<Entry>()
        val shared = document.tabs.map { (id, record) ->
            val known = previous[id]
            val entry = known ?: Entry(newTab(id, record.urlString)).also {
                // The page a popup brought is already in the engine.
                popupPageId?.let { page ->
                    it.tab = it.tab.copy(pageId = page)
                    it.isOpen = true
                }
            }
            if (record.urlString != entry.savedUrl) {
                entry.savedUrl = record.urlString
                if (record.urlString != entry.tab.url) {
                    entry.tab = entry.tab.copy(url = record.urlString, title = "")
                    if (entry.isOpen) reload.add(entry)
                }
            }
            if (!entry.isOpen || entry.tab.title.isEmpty()) {
                // The title another window or launch read, until this window's page reports its own.
                record.title?.let { entry.tab = entry.tab.copy(title = it) }
            }
            entry
        }
        entries = shared + entries.filter { it.tab.isPrivate }
        val ids = entries.mapTo(HashSet()) { it.id }
        previous.values.filter { it.id !in ids }.forEach(::closePage)
        recent = recent.filter(ids::contains)
        for (entry in reload) follow(entry)
        if (selectedTabId !in ids) {
            choose(recent.firstOrNull() ?: entries.getOrNull(oldIndex.coerceAtMost(entries.lastIndex))?.id)
        }
        if (entries.isEmpty() && canEdit) {
            // A window always holds a tab. A blank one is not archived, so this adds nothing anywhere else.
            document.createTab(Tab.BLANK_URL)
            return applyProfile()
        }
        arrangeSwitcher()
        showSelectedPage()
        publish()
        openWaiting()
    }

    private fun newTab(id: String, url: String, isPrivate: Boolean = false): Tab {
        val isKnown = TabAddress.isLoadable(url) || TabAddress.isChat(url)
        val error = if (isKnown) null else {
            PageError(PageError.Kind.OTHER, text(R.string.oa_this_address_is_unavailable_on_this_device))
        }
        return Tab(id, ProfileDocument.newId(), url, OpenedFiles.name(url).orEmpty(), PageState(url = url, error = error), isPrivate)
    }

    /** Another window changed the address of a tab that has a page here. */
    private fun follow(entry: Entry) {
        if (entry.id == selectedTabId && TabAddress.isLoadable(entry.tab.url)) {
            entry.isFollowing = true
            engine.load(entry.tab.pageId, entry.tab.url)
        } else {
            // It opens at the new address when this window shows it.
            closePage(entry)
            entry.tab = newTab(entry.id, entry.tab.url).copy(title = entry.tab.title, openerId = entry.tab.openerId)
        }
    }

    private fun closePage(entry: Entry) {
        val pageId = entry.tab.pageId
        permissions.removeAll { it.pageId == pageId }
        if (shownDialog.value?.pageId == pageId) shownDialog.value = null
        if (shownAuthentication.value?.pageId == pageId) shownAuthentication.value = null
        if (!entry.isOpen) return
        entry.isOpen = false
        engine.close(pageId)
    }

    // Selection

    private fun choose(id: String?) {
        if (id == selectedTabId) return
        selectedTabId = id
        if (id != null && !keepsOrder) {
            recent = listOf(id) + (recent - id)
            if (movesRecent && switcher.lastOrNull() != id && id in switcher) switcher = switcher - id + id
            pinnedFirst()
        }
    }

    /** The stack puts the tab on screen last; the grid leaves tabs in place. */
    private val movesRecent: Boolean get() = settings.movesRecent

    private fun arrangeSwitcher() {
        val ids = entries.map { it.id }
        val listed = if (switcher.isNotEmpty() || !movesRecent) ids else {
            val tabs = entries.map {
                val activity = document?.tab(it.id)?.record?.lastActivityAt ?: 0.0
                CoreSwitcherTab(it.id, temporary = true, unloaded = false, activity = activity)
            }
            coreMobileSwitcherOrder(tabs, recent).map { ids[it.toInt()] }
        }
        val added = LinkedHashSet(listed)
        val kept = switcher.filter(added::remove)
        switcher = kept + added
        selectedTabId?.let { if (!keepsOrder && movesRecent && it in added) switcher = switcher - it + it }
        pinnedFirst()
    }

    private val pinned: List<String> get() = document?.pinnedTabIds.orEmpty() + privatePins

    private fun pinnedFirst() {
        val first = pinned.filter { it in switcher }
        if (first.isNotEmpty()) switcher = first + (switcher - first.toSet())
    }

    override var onLeaving: (Tab) -> Unit = {}

    /** The tab whose page the engine shows. */
    private var showing: Entry? = null

    private fun showSelectedPage() {
        val entry = selected
        showing?.takeIf { it !== entry && it.isOpen && it in entries }?.let {
            onLeaving(it.tab)
            // A page scrolls without a word, and the engine hears where to up to a second late.
            if (!it.tab.isPrivate) {
                saving?.cancel()
                saving = null
                pageDidChange(it)
            }
        }
        showing = entry
        val tab = entry?.tab
        if (entry != null && tab != null && !entry.isOpen && !tab.isBlank && TabAddress.isLoadable(tab.url)) {
            // Before the call: the engine may answer at once.
            entry.isOpen = true
            val history = history(tab)
            if (history == null) engine.createPage(tab.pageId, tab.url, tab.isPrivate)
            else engine.restorePage(tab.pageId, tab.url, tab.title, history)
        }
        engine.select(selected?.takeIf { it.isOpen }?.tab?.pageId)
        selectionDidChange()
    }

    private fun history(tab: Tab): ByteArray? = if (tab.isPrivate) null else document?.pageStates?.read(tab.id, tab.url)

    /** Gives the tabs nobody has shown yet their pages, one at a time, so that the window stays quick. */
    private fun openWaiting() {
        if (!hasExtensions || opening?.isActive == true || waiting() == null) return
        opening = scope.launch {
            delay(OPEN_DELAY)
            while (hasExtensions) {
                val entry = waiting() ?: break
                document?.pageStates?.preload(listOf(entry.id))
                if (entry === waiting()) {
                    entry.isOpen = true
                    entry.tab.let { engine.restorePage(it.pageId, it.url, it.title, history(it)) }
                }
                delay(OPEN_INTERVAL)
            }
        }
    }

    private fun waiting(): Entry? =
        if (canEdit) entries.firstOrNull { !it.isOpen && !it.tab.isPrivate && TabAddress.isWeb(it.tab.url) } else null

    private fun selectionDidChange() {
        val pageId = selected?.tab?.pageId
        shownDialog.value?.let {
            if (it.pageId != pageId) {
                shownDialog.value = null
                engine.answer(it.id, PageDialogResponse.Cancel)
            }
        }
        shownAuthentication.value?.let {
            if (it.pageId != pageId) {
                shownAuthentication.value = null
                engine.answer(it.id, PageAuthenticationResponse.Cancel)
            }
        }
        showPermission()
        val privateIds = entries.filter { it.tab.isPrivate }.mapTo(HashSet()) { it.id }
        if (selectedTabId !in privateIds) window.tabId = selectedTabId
        window.recent = recent.filter { it !in privateIds }
        saveSwitcher()
        updateLease()
    }

    private fun saveSwitcher() {
        val privateIds = entries.filter { it.tab.isPrivate }.mapTo(HashSet()) { it.id }
        window.switcher = switcher.filter { it !in privateIds }
    }

    private fun showPermission() {
        val pageId = selected?.tab?.pageId
        shownPermission.value = permissions.firstOrNull { it.pageId == pageId }
    }

    private fun updateLease() {
        document?.updateLease(this, ProfileDocument.Lease(selectedTabId, isActive, isReady))
    }

    /** Both the tab left and the one shown count as used now. */
    private fun recordActivity(previousId: String? = null) {
        if (!isActive || !isReady || isClosed) return
        document?.recordActivity(
            entries.filter { !it.tab.isPrivate && (it.id == selectedTabId || it.id == previousId) }.mapTo(HashSet()) { it.id },
        )
    }

    private fun publish() {
        val document = document
        if (document != null) {
            val snapshot = document.snapshot
            val known = snapshot.spaces.orEmpty()
            val spaceId = document.currentSpaceId(selectedSpaceId)
                ?.takeIf { id -> known.any { it.id == id } } ?: known.firstOrNull()?.id
            if (spaces.let { it == null || it.snapshot !== snapshot || it.selected != spaceId }) {
                spaces = Spaces(
                    snapshot, spaceId,
                    known.map { Space(it.id, it.title, it.systemImageName) },
                    document.sidebar(spaceId), document.pageNames(),
                )
                selectedSpaceId = spaceId
                window.spaceId = spaceId
            }
        }
        val names = spaces?.pageNames.orEmpty()
        val pins = pinned.toSet()
        shown.value = WorkspaceState(
            isReady = isReady, isRestoring = isRestoring,
            tabs = entries.map { it.tab.copy(name = if (it.tab.isPrivate) null else names[it.tab.url], isPinned = it.id in pins) },
            selectedTabId = selectedTabId, switcherTabIds = switcher,
            spaces = spaces?.list.orEmpty(), selectedSpaceId = selectedSpaceId,
            sidebar = spaces?.sidebar ?: Sidebar(),
            canEdit = canEdit, navigationError = navigationError, navigationErrorCount = navigationErrorCount,
            sessionError = restoreError ?: document?.takeIf { it.hasUncommittedWrites }?.let {
                text(if (it.canEdit) R.string.oa_tabs_could_not_be_saved_try_again else R.string.oa_changes_could_not_be_saved)
            },
            canManageArchive = canEdit && document?.canManageArchive == true,
            archiveRevision = document?.archiveRevision ?: 0, archiveError = document?.archiveError,
            tabLifetimeError = document?.tabLifetimeError,
            openedLinkCount = openedLinkCount,
        )
    }

    private fun fail(message: Int) {
        navigationError = text(message)
        navigationErrorCount++
        publish()
    }

    private fun text(id: Int, vararg arguments: Any): String = context.getString(id, *arguments)

    // Tabs

    override fun newTab() {
        if (canEdit) openTab(Tab.BLANK_URL)
    }

    override fun newPrivateTab() {
        if (canEdit) openPrivateTab(Tab.BLANK_URL)
    }

    /** Adds a tab and shows it. */
    private fun openTab(url: String, title: String? = null) {
        navigationError = null
        if (TabAddress.isWeb(url) && opensPrivately(url)) return openPrivateTab(url)
        document?.createTab(url, title ?: OpenedFiles.name(url))?.let(::select)
    }

    private fun openPrivateTab(url: String, selects: Boolean = true, pageId: String? = null) {
        val entry = Entry(newTab(ProfileDocument.newId(), url, isPrivate = true))
        if (pageId != null) {
            entry.tab = entry.tab.copy(pageId = pageId)
            entry.isOpen = true
        }
        entries = entries + entry
        arrangeSwitcher()
        if (selects) select(entry.id) else publish()
    }

    override fun submit(input: String) {
        if (!canEdit) return
        val url = resolver.resolve(input)?.url
            ?: return fail(R.string.oa_this_address_cannot_be_opened_in_this_browser_use_an_http_or_https_addre)
        load(url)
    }

    /** Opens [url] in the selected tab. */
    private fun load(url: String) {
        val entry = selected ?: return openTab(url)
        if (!entry.tab.isPrivate && TabAddress.isWeb(url) && opensPrivately(url)) return openPrivateTab(url)
        navigationError = null
        entry.isFollowing = false
        if (entry.tab.url != url) entry.tab = newTab(entry.id, url, entry.tab.isPrivate).copy(pageId = entry.tab.pageId)
        val wasOpen = entry.isOpen
        // Before the page loads: it may report a redirect at once, and that address is the newer one.
        if (!entry.tab.isPrivate) saveAddress(entry)
        if (wasOpen) engine.load(entry.tab.pageId, url) else showSelectedPage()
        publish()
    }

    override fun forgetHistory() {
        document?.pageStates?.clear()
    }

    private fun saveAddress(entry: Entry) {
        // While the disk takes nothing the profile keeps the old address, which must not come back into the page.
        val document = document?.takeIf { it.canEdit } ?: return
        entry.savedUrl = entry.tab.url
        document.navigateTab(entry.id, entry.tab.url)
        OpenedFiles.name(entry.tab.url)?.let { document.setTabTitle(entry.id, it) }
    }

    override fun submitInNewTab(input: String, isPrivate: Boolean) {
        if (!canEdit) return
        val url = resolver.resolve(input)?.url
            ?: return fail(R.string.oa_this_address_cannot_be_opened_in_this_browser_use_an_http_or_https_addre)
        if (selected.let { it != null && it.tab.isBlank && it.tab.isPrivate == isPrivate }) return load(url)
        if (isPrivate) openPrivateTab(url) else openTab(url)
    }

    override fun openLink(url: String, inBackground: Boolean, isPrivate: Boolean) {
        if (!canEdit || !TabAddress.isLoadable(url)) return
        if (inBackground) listener?.onTabOpensInBackground() else listener?.onPageOpensTab()
        // A link from a private page stays private.
        val private = isPrivate || selected?.tab?.isPrivate == true || TabAddress.isWeb(url) && opensPrivately(url)
        openFromPage {
            when {
                private -> openPrivateTab(url, selects = !inBackground)
                inBackground -> document?.createTab(url)
                else -> openTab(url)
            }
        }
    }

    /** The tab [open] selects remembers the one on screen before it. */
    private fun openFromPage(open: () -> Unit) {
        val openerId = selectedTabId
        open()
        if (selectedTabId != openerId) setOpener(openerId)
    }

    private fun setOpener(id: String?) {
        val entry = selected ?: return
        entry.tab = entry.tab.copy(openerId = id)
        publish()
    }

    override fun openLinkFromAnotherApp(url: String, isForBrowser: Boolean) {
        if (isClosed || !TabAddress.isWeb(url) && !OpenedFiles.isFile(url)) return
        if (!canEdit) {
            if (!isReady) pendingLinks = pendingLinks + (url to isForBrowser)
            return
        }
        openedLinkCount++
        if (selected.let { it != null && it.tab.isBlank && !it.tab.isPrivate }) load(url) else openTab(url)
        if (!isForBrowser) selected?.takeIf { it.isOpen && it.tab.url == url }?.let { engine.onSentByApp(it.tab.pageId, url) }
    }

    override fun openChat(id: String) {
        if (canEdit) openTab(Tab.CHAT_PREFIX + id, CHAT_TITLE)
    }

    override fun selectTab(id: String) {
        if (canEdit) select(id)
    }

    override fun selectTabInPlace(id: String) {
        keepsOrder = true
        try {
            selectTab(id)
        } finally {
            keepsOrder = false
        }
    }

    private fun select(id: String) {
        if (entries.none { it.id == id }) return
        val previousId = selectedTabId
        choose(id)
        navigationError = null
        showSelectedPage()
        recordActivity(previousId)
        publish()
    }

    override fun closeTab(id: String): String? {
        val entry = entries.firstOrNull { it.id == id }
        if (!canEdit || entry == null) return null
        val previousId = selectedTabId
        if (entry.tab.isPrivate) {
            removePrivate(entry)
            return null
        }
        saveHistory(entry)
        val archiveId = document?.closeTab(id, archives = true, displayTitle = entry.tab.title.takeIf { entry.tab.url == entry.savedUrl })
        if (selectedTabId != previousId) recordActivity()
        return archiveId
    }

    private fun removePrivate(entry: Entry) {
        closePage(entry)
        entries = entries - entry
        privatePins = privatePins - entry.id
        // The document did not change, so nothing else brings the window up to date.
        applyProfile()
    }

    override fun closeTabs(ids: List<String>, showing: String?): ClosedTabs? {
        if (!canEdit) return null
        val order = switcher
        val selected = selectedTabId
        val before = entries.mapTo(HashSet()) { it.id }
        showing?.takeIf { it !in ids }?.let(::selectTabInPlace)
        // The one on screen goes last, so the others do not load in its place.
        val archived = entries.filter { it.id in ids }.sortedBy { it.id == selectedTabId }
            .mapNotNull { entry -> closeTab(entry.id)?.let { entry.id to it } }
        val blank = entries.firstOrNull { it.id !in before && it.tab.isBlank }
        return ClosedTabs(archived.toMap(), order, selected, blank?.id)
    }

    override fun reopen(closed: ClosedTabs): Map<String, String> {
        val document = document
        if (!canEdit || document == null) return emptyMap()
        val opened = LinkedHashMap<String, String>()
        for (id in closed.order) {
            val archiveId = closed.archiveIds[id] ?: continue
            opened[id] = document.restoreArchivedTab(archiveId) ?: continue
        }
        if (opened.isEmpty()) return opened
        val before = closed.order.map { opened[it] ?: it }
        switcher = before.filter { it in switcher } + (switcher - before.toSet())
        pinnedFirst()
        val shown = closed.selectedId?.let { opened[it] ?: it }?.takeIf { id -> entries.any { it.id == id } }
        if (shown != null) selectTabInPlace(shown) else publish()
        // The person may have opened a page in it meanwhile.
        entries.firstOrNull { it.id == closed.blankId && it.id != selectedTabId && it.tab.isBlank }
            ?.let { document.closeTab(it.id, archives = false, displayTitle = null) }
        return opened
    }

    override fun setTabPinned(id: String, isPinned: Boolean) {
        val entry = entries.firstOrNull { it.id == id }
        if (!canEdit || entry == null) return
        if (!entry.tab.isPrivate) return document?.setTabPinned(id, isPinned) ?: Unit
        privatePins = if (isPinned) privatePins - id + id else privatePins - id
        pinnedFirst()
        publish()
    }

    override fun moveTab(id: String, before: String?, isPinned: Boolean) {
        val entry = entries.firstOrNull { it.id == id }
        if (!canEdit || entry == null || id !in switcher) return
        if (isPinned) {
            if (!entry.tab.isPrivate) return document?.movePinnedTab(id, before) ?: Unit
            privatePins = (if (id in privatePins) privatePins else privatePins + id).moved(id, before)
        } else {
            switcher = switcher.moved(id, before)
            privatePins = privatePins - id
            if (id in pinned) {
                saveSwitcher()
                return document?.setTabPinned(id, false) ?: Unit
            }
        }
        pinnedFirst()
        saveSwitcher()
        publish()
    }

    override fun duplicateTab(id: String) {
        val tab = entries.firstOrNull { it.id == id }?.tab
        if (!canEdit || tab == null) return
        val chatId = tab.chatId
        when {
            chatId != null -> copyChat(chatId)?.let(::openChat) ?: fail(R.string.oa_tabs_could_not_be_saved_try_again)
            !TabAddress.isLoadable(tab.url) -> Unit
            tab.isPrivate -> openPrivateTab(tab.url)
            else -> openTab(tab.url)
        }
    }

    // The selected page

    override fun goBack() {
        openPage()?.let { if (it.page.canGoBack) engine.goBack(it.pageId) }
    }

    override fun goForward() {
        openPage()?.let { if (it.page.canGoForward) engine.goForward(it.pageId) }
    }

    override fun reload() {
        openPage()?.let { engine.reload(it.pageId) }
    }

    override fun reloadOrStop() {
        openPage()?.let { if (it.page.isLoading) engine.stop(it.pageId) else engine.reload(it.pageId) }
    }

    private fun openPage(): Tab? = selected?.takeIf { it.isOpen && canEdit }?.tab

    override fun snapshot(tabId: String, area: Rect?, width: Int, completion: (Bitmap?) -> Unit) {
        val entry = entries.firstOrNull { it.id == tabId && it.isOpen } ?: return completion(null)
        engine.snapshot(entry.tab.pageId, area, width, completion)
    }

    override fun picture(tabId: String, width: Int, completion: (Bitmap?) -> Unit) {
        val entry = entries.firstOrNull { it.id == tabId && it.isOpen } ?: return completion(null)
        engine.picture(entry.tab.pageId, width, completion)
    }

    override fun answer(dialogId: String, response: PageDialogResponse) {
        if (shownDialog.value?.id != dialogId) return
        shownDialog.value = null
        engine.answer(dialogId, response)
    }

    override fun answer(authenticationId: String, response: PageAuthenticationResponse) {
        if (shownAuthentication.value?.id != authenticationId) return
        shownAuthentication.value = null
        engine.answer(authenticationId, response)
    }

    override fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean) {
        if (!permissions.removeAll { it.id == requestId }) return
        showPermission()
        engine.answerPermission(requestId, granted, remember)
    }

    private inner class PageEvents : PageEngine.Listener {
        override fun onState(pageId: String, state: PageState) {
            val entry = entry(pageId) ?: return
            val old = entry.tab
            state.url?.takeIf { old.isBlank && TabAddress.isExtensionSettings(it) }?.let { return showExtensionSettings(entry, it) }
            // A page that has an address never goes back to a blank one: the engine reports it before a load starts.
            val url = state.url?.takeIf { TabAddress.isLoadable(it) && (it != Tab.BLANK_URL || old.isBlank || state.isScripted) } ?: old.url
            val title = state.title.ifEmpty { if (url == old.url) old.title else OpenedFiles.name(url).orEmpty() }
            entry.tab = old.copy(url = url, title = title, page = state)
            if (url != old.url || old.page.isLoading && !state.isLoading) pageDidChange(entry)
            if (!old.isPrivate) {
                if (url != old.url && !entry.isFollowing) saveAddress(entry)
                if (title != old.title && title.isNotEmpty()) {
                    if (entry.savedUrl == url) document?.setTabTitle(old.id, title)
                    // Pages of a Space never load here, so the open page names the ones at its address.
                    document?.setPageTitles(url, title)
                }
            }
            if (old.page.isLoading && !state.isLoading) entry.isFollowing = false
            publish()
        }

        /** The tab an extension opened for them goes away: Settings show the same. */
        private fun showExtensionSettings(entry: Entry, url: String) {
            if (entry.isLeaving) return
            entry.isLeaving = true
            // Chromium is still busy with the tab it reports.
            scope.launch(Dispatchers.Main) {
                if (entry !in entries || !canEdit) return@launch
                if (entry.tab.isPrivate) removePrivate(entry) else document?.closeTab(entry.id, archives = false, displayTitle = null)
                listener?.onExtensionSettings(TabAddress.shownExtension(url))
            }
        }

        override fun onClosed(pageId: String) {
            val entry = entry(pageId) ?: return
            entry.isOpen = false
            // A page that closes itself leaves nothing in the archive.
            if (entry.tab.isPrivate) removePrivate(entry) else document?.closeTab(entry.id, archives = false, displayTitle = null)
        }

        override fun onPopupCreated(pageId: String, url: String?, openerId: String?, inBackground: Boolean) {
            if (entry(pageId) != null) return
            val address = url ?: Tab.BLANK_URL
            if (!canEdit || !TabAddress.isLoadable(address)) {
                engine.close(pageId)
                if (canEdit && TabAddress.isExtensionSettings(address)) listener?.onExtensionSettings(TabAddress.shownExtension(address))
                return
            }
            if (inBackground) listener?.onTabOpensInBackground() else listener?.onPageOpensTab()
            openFromPage {
                if (engine.isPrivate(pageId)) openPrivateTab(address, selects = !inBackground, pageId = pageId)
                else adopt(pageId, address, selects = !inBackground)
            }
        }

        private fun adopt(pageId: String, address: String, selects: Boolean) {
            popupPageId = pageId
            val id = try {
                document?.createTab(address)
            } finally {
                popupPageId = null
            }
            if (id == null) engine.close(pageId) else if (selects) select(id)
        }

        override fun onDialog(dialog: PageDialog) {
            if (canEdit && isOnScreen(dialog.pageId) && isFree()) shownDialog.value = dialog
            else engine.answer(dialog.id, PageDialogResponse.Cancel)
        }

        override fun onDialogGone(id: String) {
            if (shownDialog.value?.id == id) shownDialog.value = null
        }

        override fun onAuthentication(request: PageAuthentication) {
            if (canEdit && isOnScreen(request.pageId) && isFree()) shownAuthentication.value = request
            else engine.answer(request.id, PageAuthenticationResponse.Cancel)
        }

        override fun onAuthenticationGone(id: String) {
            if (shownAuthentication.value?.id == id) shownAuthentication.value = null
        }

        private fun isOnScreen(pageId: String) = selected?.tab?.pageId == pageId

        private fun isFree() = shownDialog.value == null && shownAuthentication.value == null

        override fun onOpenInNewTab(url: String, inBackground: Boolean, isPrivate: Boolean) =
            openLink(url, inBackground, isPrivate)

        override fun onActivate(pageId: String) {
            entry(pageId)?.let { selectTab(it.id) }
        }

        override fun onPermissionRequest(request: PagePermissionRequest) {
            if (entry(request.pageId) == null) return engine.answerPermission(request.id, emptySet(), remember = false)
            permissions.add(request)
            showPermission()
        }

        override fun onPermissionRequestGone(id: String) {
            if (permissions.removeAll { it.id == id }) showPermission()
        }

        override fun onLongPress(hit: PageHit) {
            listener?.onLongPress(hit)
        }

        override fun onPasswordField(pageId: String) {
            if (isOnScreen(pageId) && !engine.isPrivate(pageId)) listener?.onPasswordField()
        }

        override fun onPasskeyRefused(pageId: String) {
            if (isOnScreen(pageId)) listener?.onPasskeyRefused()
        }

        override fun onAppLink(pageId: String, app: String, open: () -> Unit) {
            if (isOnScreen(pageId)) listener?.onAppLink(pageId, app, open)
        }

        override fun onFullscreen(pageId: String, isFullscreen: Boolean) {
            listener?.onFullscreen(pageId, isFullscreen)
        }

        override fun onScroll(pageId: String, scroll: PageScroll) {
            listener?.onScroll(pageId, scroll)
        }

        override fun onBar(pageId: String, down: Int) {
            listener?.onBar(pageId, down)
        }

        override fun onPull(pageId: String, distance: Float, released: Boolean) {
            listener?.onPull(pageId, distance, released)
        }

        private fun entry(pageId: String) = entries.firstOrNull { it.tab.pageId == pageId }
    }

    // Page history

    private fun pageDidChange(entry: Entry) {
        if (entry.tab.isPrivate) return
        entry.isDirty = true
        if (saving?.isActive == true) return
        saving = scope.launch {
            delay(SAVE_DELAY)
            saveHistories()
        }
    }

    /** A page scrolls without a word, so the one on screen is saved again when its window or tab is left. */
    private fun saveHistories(isLeaving: Boolean = false) {
        for (entry in entries) if (entry.isDirty || isLeaving && entry === showing) saveHistory(entry)
    }

    private fun saveHistory(entry: Entry) {
        if (!entry.isOpen || entry.tab.isPrivate) return
        entry.isDirty = false
        engine.saveState(entry.tab.pageId)?.let { document?.pageStates?.save(entry.id, entry.tab.url, it) }
    }

    // Spaces

    override fun selectSpace(id: String) {
        val document = document
        if (!canEdit || document?.snapshot?.spaces.orEmpty().none { it.id == id }) return
        selectedSpaceId = id
        publish()
    }

    override fun openSidebarPage(id: String) {
        val document = document
        val page = document?.page(id)
        if (!canEdit || page == null) return
        if (!TabAddress.isLoadable(page.urlString) && !TabAddress.isChat(page.urlString)) {
            return fail(R.string.oa_this_address_is_unavailable_on_this_device)
        }
        val open = entries.firstOrNull { !it.tab.isPrivate && it.tab.url == page.urlString }
        if (open != null) select(open.id) else openTab(page.urlString, document.pageTitle(page))
    }

    override fun createSpace(title: String, icon: String): String? = edit { createSpace(title, icon) }

    override fun renameSpace(id: String, title: String): Boolean = edit { renameSpace(id, title) } == true

    override fun deleteSpace(id: String): Boolean {
        val spaces = state.value.spaces
        val index = spaces.indexOfFirst { it.id == id }
        if (!canEdit || index < 0 || spaces.size < 2) return false
        if (state.value.selectedSpaceId == id) selectSpace(spaces[if (index > 0) index - 1 else 1].id)
        return edit { deleteSpace(id) } == true
    }

    override fun createFolder(title: String, spaceId: String, parentId: String?): String? =
        edit { createFolder(title, spaceId, parentId) }

    override fun renameFolder(id: String, title: String): Boolean = edit { renameFolder(id, title) } == true

    override fun setFolderExpanded(id: String, isExpanded: Boolean): Boolean =
        edit { setFolderExpanded(id, isExpanded) } == true

    override fun deleteFolder(id: String): Boolean = edit { deleteFolder(id) } == true

    override fun renamePage(id: String, title: String?): Boolean = edit { renamePage(id, title) } == true

    override fun removePage(id: String): Boolean = edit { removePage(id) } == true

    override fun sidebar(spaceId: String, expanded: Set<String>): Sidebar = document?.sidebar(spaceId, expanded) ?: Sidebar()

    override fun folders(spaceId: String): List<SidebarRow.Folder> = document?.folders(spaceId).orEmpty()

    override fun move(rowIds: List<String>, target: PinTarget, beforeId: String?): Boolean {
        val spaceId = state.value.selectedSpaceId ?: return false
        return edit { move(rowIds, target, beforeId, spaceId, clock()) } == true
    }

    override fun canDrop(rowIds: List<String>, anchorId: String, position: DropPosition): Boolean =
        canEdit && document?.canDrop(rowIds, anchorId, position) == true

    override fun drop(rowIds: List<String>, anchorId: String, position: DropPosition): Boolean =
        edit { drop(rowIds, anchorId, position, clock()) } == true

    override fun pin(target: PinTarget): Boolean = selected?.let { pinTab(it.id, target) } == true

    override fun pinTab(id: String, target: PinTarget): Boolean {
        val tab = entries.firstOrNull { it.id == id }?.tab ?: return false
        val spaceId = state.value.selectedSpaceId ?: return false
        if (tab.isPrivate || !TabAddress.isWeb(tab.url)) return false
        return edit { addPage(tab.url, tab.title, target, spaceId, clock()) } != null
    }

    override fun pinnedPageId(url: String): String? =
        document?.snapshot?.tabs?.firstOrNull { it.placement == CoreTabPlacement.SPACE_PINNED && it.urlString == url }?.id

    override fun pinnedPageId(url: String, spaceId: String): String? =
        document?.snapshot?.tabs?.firstOrNull { it.placement == CoreTabPlacement.SPACE_PINNED && it.spaceId == spaceId && it.urlString == url }?.id

    private inline fun <T> edit(change: ProfileDocument.() -> T): T? = document?.takeIf { canEdit }?.change()

    // Search

    override fun searchCandidates(): List<SearchCandidate> {
        val document = document ?: return emptyList()
        val tab = text(R.string.oa_tab)
        val open = state.value.switcherTabs.reversed().filter { !it.isPrivate }.sortedByDescending { it.id == selectedTabId }
            .map { SearchCandidate(it.id, it.name ?: it.title, it.url, tab) }
        val listed = open.mapTo(HashSet()) { it.url }
        val spaceTitles = state.value.spaces.associate { it.id to it.title }
        val pinned = document.snapshot.tabs.filter { it.placement != CoreTabPlacement.TEMPORARY && it.urlString !in listed }
            .mapNotNull { page ->
                val place = text(if (page.placement == CoreTabPlacement.APP) R.string.oa_favorites else R.string.oa_pinned)
                val location = spaceTitles[page.spaceId]?.let { text(R.string.oa_arg_in_arg, place, it) } ?: place
                page.id?.let { SearchCandidate(it, document.pageTitle(page), page.urlString, location) }
            }
        return (open + pinned).filter { it.url != Tab.BLANK_URL && it.url !in removedSuggestions }
    }

    override suspend fun searchArchive(query: String, limit: Int): List<SearchCandidate> {
        val document = document
        if (document == null || query.isBlank() || limit <= 0) return emptyList()
        val open = entries.mapTo(HashSet()) { it.tab.url }
        val location = text(R.string.oa_archive)
        return try {
            document.loadArchive(query, null, ProfileDocument.ARCHIVE_PAGE).entries
                .filter { it.group == null && it.tab.urlString !in open && it.tab.urlString !in removedSuggestions }
                .distinctBy { it.tab.urlString }.take(limit)
                .map { SearchCandidate(ARCHIVE_PREFIX + it.id, archiveTitle(it), it.tab.urlString, location) }
        } catch (_: ArchiveException) {
            emptyList()
        }
    }

    override fun openSearchCandidate(id: String) {
        val archiveId = id.removePrefix(ARCHIVE_PREFIX)
        when {
            archiveId != id -> restoreArchived(archiveId)
            entries.any { it.id == id } -> selectTab(id)
            else -> openSidebarPage(id)
        }
    }

    // Archive

    override suspend fun loadArchive(query: String, cursor: String?): ArchivePage {
        val document = document ?: throw ArchiveException(text(R.string.oa_the_archive_could_not_be_loaded_try_again), true)
        val before = cursor?.let {
            val (date, id) = it.split('|', limit = 2)
            CoreTabArchiveCursor(date.toDouble(), id)
        }
        val page = document.loadArchive(query, before, ProfileDocument.ARCHIVE_PAGE)
        return ArchivePage(page.entries.map(::archiveEntry), page.nextCursor?.let { "${it.archivedAt}|${it.id}" })
    }

    private fun archiveEntry(entry: CoreTabArchiveEntry) = ArchiveEntry(
        id = entry.id, title = archiveTitle(entry), url = entry.tab.urlString, archivedAt = (entry.archivedAt * 1000).toLong(),
        closedBy = when (entry.closedBy) {
            CoreTabArchiveCloseKind.AUTOMATIC -> ArchiveEntry.CloseKind.AUTOMATIC
            CoreTabArchiveCloseKind.DELETED_CONTAINER -> ArchiveEntry.CloseKind.DELETED_CONTAINER
            else -> ArchiveEntry.CloseKind.MANUAL
        },
        group = entry.group?.let {
            ArchiveEntry.Group(it.kind == CoreTabArchiveGroupKind.SPACE, it.title, it.systemImageName, it.tabs.size)
        },
    )

    private fun archiveTitle(entry: CoreTabArchiveEntry): String {
        val url = entry.tab.urlString
        return entry.title?.ifEmpty { null } ?: entry.tab.userTitleOverride?.ifEmpty { null } ?: entry.tab.pageTitle?.ifEmpty { null }
            ?: if (TabAddress.isChat(url)) CHAT_TITLE else Uri.parse(url).host ?: url
    }

    override fun restoreArchived(id: String, openerId: String?): Boolean {
        val tabId = (if (canEdit) document?.restoreArchivedTab(id) else null) ?: return false
        select(tabId)
        if (openerId != null) setOpener(openerId)
        return true
    }

    override suspend fun deleteArchived(id: String): Boolean = canEdit && document?.deleteArchived(id) == true

    override suspend fun clearArchive(): Boolean = clearArchive(archiveBoundary())

    override suspend fun archiveBoundary(): Long = document?.archiveBoundary()
        ?: throw ArchiveException(text(R.string.oa_the_archive_could_not_be_changed_try_again), canRetry = true)

    override suspend fun clearArchive(boundary: Long): Boolean = canEdit && document?.clearArchive(boundary) == true

    override var tabLifetime: String?
        get() = document?.tabLifetime
        set(value) {
            if (canEdit) document?.tabLifetime = value
        }

    override suspend fun reloadTabLifetime() {
        document?.reloadTabLifetime()
    }

    // Lifecycle

    override fun setActive(isActive: Boolean) {
        if (isClosed || this.isActive == isActive) return
        // A tab read for hours counts as used when its window leaves the front too.
        if (!isActive) recordActivity()
        this.isActive = isActive
        if (isActive) recordActivity() else saveHistories(isLeaving = true)
        updateLease()
        if (!isActive) document?.publishTabsNow()
    }

    override suspend fun flush(): Boolean {
        saveHistories()
        return document?.flush() ?: false
    }

    override suspend fun retryPersistence(): Boolean {
        if (!isReady) {
            restore()
            return isReady
        }
        return document?.retryPersistence() == true
    }

    override fun shutdown() {
        if (isClosed) return
        saveHistories()
        document?.publishTabsNow()
        isClosed = true
        isReady = false
        engine.listener = null
        document?.removeObserver(profileObserver)
        document?.removeLease(this)
        window.detach()
        shownDialog.value = null
        shownAuthentication.value = null
        shownPermission.value = null
        engine.shutdown()
        scope.cancel()
        publish()
    }

    companion object {
        private const val WINDOW_KEY = "BrowserWorkspace.window"
        private const val ARCHIVE_PREFIX = "archive:"
        private const val CHAT_TITLE = "OpenArc Chat"
        private const val PRELOADED_TABS = 20
        private const val SAVE_DELAY = 2_000L

        /** By then the launch has settled. */
        private const val OPEN_DELAY = 3_000L
        private const val OPEN_INTERVAL = 60L

        /**
         * The workspace of [activity]'s window; call [restore] next and [shutdown] in `onDestroy`. [savedInstanceState]
         * tells which window it is after [save]. [opensPrivately] names sites that always open in private tabs.
         */
        fun create(
            activity: Activity, savedInstanceState: Bundle?, engine: BrowserEngine, settings: Settings,
            opensPrivately: (String) -> Boolean = { false },
        ): BrowserWorkspace {
            val application = activity.applicationContext
            return BrowserWorkspace(
                context = activity,
                window = WindowMemory.attach(
                    settings.preferences, savedInstanceState?.getString(WINDOW_KEY), ProfileDocument::newId,
                ),
                engine = engine.createPageEngine(activity),
                extensions = engine.extensions,
                settings = settings,
                loadProfile = { ProfileDocument.shared(application) },
                scope = MainScope(),
                copyChat = ChatFiles(application)::copy,
                opensPrivately = opensPrivately,
            )
        }
    }
}
