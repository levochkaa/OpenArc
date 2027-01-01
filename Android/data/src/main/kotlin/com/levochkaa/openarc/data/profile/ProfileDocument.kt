package com.levochkaa.openarc.data.profile

import android.content.Context
import android.os.Build
import android.util.AtomicFile
import com.levochkaa.openarc.data.ArchiveException
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.ai.ChatFiles
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.data.ai.replace
import com.levochkaa.openarc.data.sync.ProfileSync
import com.levochkaa.openarc.data.sync.SyncProfile
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.openarc_core.CoreMobileTabDevice
import uniffi.openarc_core.CoreMobileTabPublication
import uniffi.openarc_core.CoreSessionSnapshot
import uniffi.openarc_core.CoreSessionStore
import uniffi.openarc_core.CoreSessionWrite
import uniffi.openarc_core.CoreSessionWriteOrigin
import uniffi.openarc_core.CoreStoreException
import uniffi.openarc_core.CoreSyncEntityRef
import uniffi.openarc_core.CoreSyncExpirySchedulingState
import uniffi.openarc_core.CoreSyncMobileTabEntry
import uniffi.openarc_core.CoreSyncMobileTabRecord
import uniffi.openarc_core.CoreSyncMobileTabState
import uniffi.openarc_core.CoreSyncSpaceRename
import uniffi.openarc_core.CoreTabArchiveAction
import uniffi.openarc_core.CoreTabArchiveCloseKind
import uniffi.openarc_core.CoreTabArchiveCursor
import uniffi.openarc_core.CoreTabArchiveEntry
import uniffi.openarc_core.CoreTabArchivePage
import uniffi.openarc_core.CoreTabPlacement
import uniffi.openarc_core.CoreTabSnapshot
import uniffi.openarc_core.coreMobileLocalTabs
import uniffi.openarc_core.coreMobileTabNavigated
import uniffi.openarc_core.coreMobileTabPublication
import uniffi.openarc_core.coreMobileTabTitle
import uniffi.openarc_core.coreMobileTabsRecordActivity
import uniffi.openarc_core.coreProfileDocumentExpiredTabs
import uniffi.openarc_core.coreProfileDocumentIsValid
import uniffi.openarc_core.coreProfileDocumentRecordActivity
import uniffi.openarc_core.coreSessionSnapshotCurrentVersion
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors

/**
 * The profile every window shares: this device's tabs, the Spaces of the account's computers and the archive.
 *
 * The main thread edits memory and shows the edit at once; one other thread owns the database, writes the edits in
 * order and runs sync. An edit is kept as a function, so when sync replaces the Spaces, edits still waiting are done
 * again on top and nothing is lost. Main thread only, except where [SyncProfile] says otherwise.
 */
class ProfileDocument internal constructor(
    private val context: Context,
    override val store: CoreSessionStore,
    override val storeDispatcher: CoroutineDispatcher,
    private val scope: CoroutineScope,
    loaded: Loaded,
    private val device: CoreMobileTabDevice,
    internal val pageStates: PageStates,
    private val pins: PinnedTabs,
    private val deleteChat: (String) -> Unit,
    private val clock: () -> Long = System::currentTimeMillis,
) : SyncProfile {
    internal class Loaded(
        val snapshot: CoreSessionSnapshot,
        val tabs: List<CoreSyncMobileTabEntry>,
        /** Null when the settings could not be read. */
        val archival: Archival?,
    )

    internal data class Archival(val isOn: Boolean, val lifetime: String)

    /** What a window protects and allows: [isActive] in front, [isReady] with its tabs back. */
    internal data class Lease(val selectedTabId: String?, val isActive: Boolean, val isReady: Boolean)

    private sealed interface Write

    private class Edit(
        val move: List<CoreSyncEntityRef>?,
        /** The archive entry the edit makes, from the Spaces it is written over; null then drops the edit. */
        val archive: ((CoreSessionSnapshot) -> CoreTabArchiveEntry?)?,
        val change: (CoreSessionSnapshot) -> CoreSessionSnapshot?,
    ) : Write

    private class TabList(
        val tabs: List<CoreSyncMobileTabEntry>,
        val isClosing: Boolean = false,
        val archiving: CoreTabArchiveEntry? = null,
        val restoring: String? = null,
    ) : Write {
        val isPlain get() = !isClosing && archiving == null && restoring == null
    }

    /** The Spaces, with the edits still to be written. */
    internal var snapshot = loaded.snapshot
        private set

    /** This device's own tabs, the oldest first. */
    internal var tabs = loaded.tabs
        private set
    internal var archiveRevision = 0
        private set
    internal var archiveError: String? = null
        private set

    /** What went wrong with Auto-Archive; [tabLifetime] set again or [reloadTabLifetime] clears it. */
    internal var tabLifetimeError = if (loaded.archival != null) null else {
        context.getString(R.string.oa_auto_archive_settings_could_not_be_loaded_try_again)
    }
        private set
    private var isArchiveChanging = false
    private var archival = loaded.archival ?: Archival(false, DEFAULT_LIFETIME)
    private var knowsArchival = loaded.archival != null

    private val lock = Any()

    // Guarded by lock: what waits for the store's thread, and what the database holds.
    private val writes = ArrayDeque<Write>()
    private var writing: Write? = null
    private var storedSnapshot = loaded.snapshot
    private var storedTabs = loaded.tabs

    @Volatile private var hasFailed = false
    @Volatile private var expiry: CoreSyncExpirySchedulingState? = null
    @Volatile private var sync: ProfileSync? = null

    private val observers = LinkedHashSet<() -> Unit>()
    private var isNotifying = false
    private var notifiesAgain = false
    private val leases = LinkedHashMap<Any, Lease>()
    private var archivalTimer: Job? = null
    private var publishing: Job? = null
    private var lastActivityRefresh: Long? = null
    private val renamedSpaces = HashMap<String, String>()

    // Every entry a window can offer to restore, so restoring never waits for the database: all that closed in this
    // process, however many one Undo brings back, and what was listed lately.
    private val closedEntries = HashMap<String, CoreTabArchiveEntry>()
    private val listedEntries = object : LinkedHashMap<String, CoreTabArchiveEntry>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: Map.Entry<String, CoreTabArchiveEntry>) = size > LISTED_ENTRIES_LIMIT
    }

    internal val defaultSpaceTitle = defaultSpaceTitle(context)

    override val hasUncommittedWrites: Boolean get() = hasFailed

    /** Editing stops when the database cannot be written and too much waits in memory. */
    internal val canEdit: Boolean get() = !hasFailed || synchronized(lock) { writes.size } < MAX_FAILED_WRITES

    internal val canManageArchive: Boolean get() = !hasFailed && !isArchiveChanging

    // Observers

    internal fun observe(observer: () -> Unit) {
        observers.add(observer)
    }

    internal fun removeObserver(observer: () -> Unit) {
        observers.remove(observer)
    }

    private fun notifyObservers() {
        updateExpiry()
        notifiesAgain = true
        if (isNotifying) return
        isNotifying = true
        try {
            while (notifiesAgain) {
                notifiesAgain = false
                observers.toList().forEach { if (it in observers) it() }
            }
        } finally {
            isNotifying = false
        }
    }

    // This device's tabs

    internal fun tab(id: String): CoreSyncMobileTabEntry? = tabs.firstOrNull { it.id == id }

    /** The tabs pinned in the switcher, the first pinned first. */
    internal val pinnedTabIds: List<String> get() = pins.ids

    internal fun setTabPinned(id: String, isPinned: Boolean) {
        if (!canEdit || tab(id) == null || id in pins.ids == isPinned) return
        if (isPinned) pins.pin(id) else pins.unpin(id)
        notifyObservers()
    }

    internal fun movePinnedTab(id: String, before: String?) {
        if (!canEdit || tab(id) == null) return
        pins.move(id, before)
        notifyObservers()
    }

    /** Adds a tab after the others and returns its id. */
    internal fun createTab(url: String, title: String? = null): String? {
        if (!canEdit || url.isBlank()) return null
        val id = newId()
        saveTabs(tabs + CoreSyncMobileTabEntry(id, record(url, title)))
        return id
    }

    internal fun navigateTab(id: String, url: String) {
        if (!canEdit || url.isBlank() || tab(id).let { it == null || it.record.urlString == url }) return
        saveTabs(tabs.map {
            if (it.id == id) it.copy(record = coreMobileTabNavigated(it.record, url, referenceTime())) else it
        })
    }

    internal fun setTabTitle(id: String, title: String) {
        val clean = coreMobileTabTitle(title)
        if (!canEdit || tab(id).let { it == null || it.record.title == clean }) return
        saveTabs(tabs.map { if (it.id == id) it.copy(record = it.record.copy(title = clean)) else it })
    }

    /** Closes the tab in every window; returns its archive entry's id, or null when nothing was archived. */
    internal fun closeTab(id: String, archives: Boolean, displayTitle: String?): String? {
        if (!canEdit) return null
        val entry = tab(id) ?: return null
        val archived = if (!archives || entry.record.urlString == Tab.BLANK_URL) null else CoreTabArchiveEntry(
            id = newId(),
            tab = CoreTabSnapshot(
                id = id, urlString = entry.record.urlString, pinnedUrlString = null, userTitleOverride = null,
                placement = CoreTabPlacement.TEMPORARY, spaceId = null, pinnedFolderId = null, pinnedSiblingRank = null,
                lastActivityTimestamp = entry.record.lastActivityAt?.let { it + REFERENCE_DATE },
                pageTitle = entry.record.title, systemImageName = null,
            ),
            archivedAt = clock() / 1000.0,
            title = displayTitle?.ifBlank { null } ?: entry.record.title,
        )
        if (archived != null) {
            closedEntries[archived.id] = archived
            pageStates.move(id, archived.id)
            archiveRevision++
        } else {
            pageStates.delete(id)
        }
        pins.close(id, archived?.id)
        saveTabs(tabs.filter { it.id != id }, TabList(emptyList(), isClosing = true, archiving = archived))
        return archived?.id
    }

    /** Opens an archived tab again as a new tab and takes it out of the archive. */
    internal fun restoreArchivedTab(archiveId: String): String? {
        if (!canEdit || !canManageArchive) return null
        // One that is not known here was deleted or restored since.
        val entry = closedEntries[archiveId] ?: listedEntries[archiveId]
        if (entry == null || entry.group != null) {
            showArchiveError(text(R.string.oa_this_archived_tab_is_no_longer_available))
            return null
        }
        val id = newId()
        archiveError = null
        forgetEntry(archiveId)
        pageStates.move(archiveId, id)
        pins.restore(archiveId, id)
        archiveRevision++
        saveTabs(
            tabs + CoreSyncMobileTabEntry(id, record(entry.tab.urlString, entry.tab.pageTitle ?: entry.title)),
            TabList(emptyList(), restoring = archiveId),
        )
        return id
    }

    private fun forgetEntry(id: String) {
        closedEntries.remove(id)
        listedEntries.remove(id)
    }

    private fun record(url: String, title: String?) = CoreSyncMobileTabRecord(
        urlString = url, title = title?.let(::coreMobileTabTitle),
        createdAt = referenceTime(), lastActivityAt = referenceTime(),
    )

    private fun saveTabs(next: List<CoreSyncMobileTabEntry>, action: TabList? = null) {
        tabs = next
        enqueue(TabList(next, action?.isClosing == true, action?.archiving, action?.restoring))
        if (action?.isClosing != true) schedulePublishing()
        notifyObservers()
    }

    /** A loading page changes its address and title several times, so the synced list waits for a pause. */
    private fun schedulePublishing() {
        publishing?.cancel()
        publishing = scope.launch {
            delay(PUBLISH_DELAY)
            withContext(storeDispatcher) { publishTabs() }
        }
    }

    /** Queues tab changes that still wait for their pause, before the app may be suspended. */
    internal fun publishTabsNow() {
        if (publishing?.isActive != true) return
        publishing?.cancel()
        publishing = scope.launch(storeDispatcher) { publishTabs() }
    }

    internal fun recordActivity(tabIds: Set<String>) {
        if (!canEdit || tabIds.isEmpty()) return
        coreMobileTabsRecordActivity(tabs, tabIds.toList(), referenceTime())?.let { saveTabs(it.tabs) }
        val seconds = clock() / 1000.0
        // Without a Space tab among them there is nothing to ask the core for.
        if (snapshot.tabs.none { it.id in tabIds }) return
        edit { coreProfileDocumentRecordActivity(it, VERSION, tabIds.toList(), seconds, defaultSpaceTitle) }
    }

    // Spaces

    /** Shows an edit of the Spaces and writes it; false when it changes nothing or is not allowed. */
    internal fun edit(
        move: List<CoreSyncEntityRef>? = null,
        archive: ((CoreSessionSnapshot) -> CoreTabArchiveEntry?)? = null,
        change: (CoreSessionSnapshot) -> CoreSessionSnapshot?,
    ): Boolean {
        if (!canEdit) return false
        val next = change(snapshot) ?: return false
        snapshot = next
        enqueue(Edit(move, archive, change))
        notifyObservers()
        return true
    }

    /** Closes a Today page of a Space for every computer; it goes to this device's archive. */
    internal fun archiveTodayPage(id: String, title: String?, closedBy: CoreTabArchiveCloseKind? = null): String? {
        if (!canManageArchive) return null
        val archiveId = newId()
        val archivedAt = clock() / 1000.0
        val entry = { spaces: CoreSessionSnapshot ->
            spaces.tabs.firstOrNull { it.id == id && it.placement == CoreTabPlacement.TEMPORARY }
                ?.let { CoreTabArchiveEntry(archiveId, it, archivedAt, title?.ifBlank { null }, closedBy) }
        }
        val archived = entry(snapshot) ?: return null
        archiveError = null
        if (!edit(archive = entry, change = deleting(id))) return null
        closedEntries[archiveId] = archived
        archiveRevision++
        notifyObservers()
        return archiveId
    }

    /** The id a Space has now, after sync gave it another one. */
    internal fun currentSpaceId(id: String?): String? = renamedSpaces[id] ?: id

    // Archive

    internal suspend fun loadArchive(query: String, cursor: CoreTabArchiveCursor?, limit: Int): CoreTabArchivePage {
        try {
            val page = withContext(storeDispatcher) { store.loadArchivePage(query, cursor, limit.toLong()) }
            page.entries.forEach { listedEntries[it.id] = it }
            return page
        } catch (error: CoreStoreException) {
            throw ArchiveException(archiveText(error, R.string.oa_the_archive_could_not_be_loaded_try_again),
                canRetry = error !is CoreStoreException.InvalidArchiveQuery)
        }
    }

    internal suspend fun archiveBoundary(): Long? = try {
        withContext(storeDispatcher) { store.archiveClearBoundary() }
    } catch (_: CoreStoreException) {
        showArchiveError(text(R.string.oa_the_archive_could_not_be_changed_try_again))
        null
    }

    internal suspend fun deleteArchived(id: String): Boolean = changeArchive {
        val url = store.loadArchiveEntry(id)?.tab?.urlString
        store.removeArchiveEntry(id)
        Removed(listOfNotNull(url), listOf(id))
    }.also { if (it) pageStates.delete(id) }

    /** Removes what was archived up to [boundary]; later entries stay. */
    internal suspend fun clearArchive(boundary: Long): Boolean {
        val known = closedEntries.keys + listedEntries.keys
        return changeArchive {
            val chats = archived(Tab.CHAT_PREFIX)
            store.clearArchive(boundary)
            Removed(
                chats.filter { store.loadArchiveEntry(it.id) == null }.map { it.tab.urlString },
                known.filter { store.loadArchiveEntry(it) == null },
            )
        }.also { if (it) pageStates.prune(tabs.mapTo(HashSet()) { tab -> tab.id }) }
    }

    private fun archived(prefix: String): List<CoreTabArchiveEntry> = buildList {
        var cursor: CoreTabArchiveCursor? = null
        do {
            val page = store.loadArchivePage(prefix, cursor, ARCHIVE_PAGE.toLong())
            addAll(page.entries)
            cursor = page.nextCursor
        } while (cursor != null)
    }

    /** Deletes the files of tabs that are gone from here and from the archive. */
    internal suspend fun forgetUnusedFiles(files: OpenedFiles) {
        fun shown() = tabs.map { it.record.urlString }
        val before = shown()
        val archived = try {
            withContext(storeDispatcher) { archived(OpenedFiles.PREFIX) }
        } catch (_: CoreStoreException) {
            return
        }
        // A tab may have closed or come back meanwhile.
        files.keepOnly((before + archived.map { it.tab.urlString } + shown()).mapNotNullTo(HashSet()) { OpenedFiles.id(it) })
    }

    /** The addresses whose entries went, and the entries a window may still show. */
    private class Removed(val urls: List<String>, val entryIds: List<String>)

    /** [body] runs on the store's thread. */
    private suspend fun changeArchive(body: () -> Removed): Boolean {
        if (!canManageArchive) return false
        isArchiveChanging = true
        archiveError = null
        notifyObservers()
        try {
            val removed = withContext(storeDispatcher) { body() }
            removed.entryIds.forEach(::forgetEntry)
            archiveRevision++
            removed.urls.forEach(::deleteUnusedChat)
            return true
        } catch (error: CoreStoreException) {
            archiveError = archiveText(error, R.string.oa_the_archive_could_not_be_changed_try_again)
            return false
        } finally {
            isArchiveChanging = false
            notifyObservers()
        }
    }

    private fun deleteUnusedChat(url: String) {
        val id = TabAddress.chatId(url) ?: return
        if (tabs.none { it.record.urlString == url } && snapshot.tabs.none { it.urlString == url }) deleteChat(id)
    }

    private fun showArchiveError(message: String) {
        archiveError = message
        notifyObservers()
    }

    private fun archiveText(error: CoreStoreException, fallback: Int): String = text(
        when (error) {
            is CoreStoreException.ArchiveAlreadyRestored, is CoreStoreException.ArchiveEntryMissing ->
                R.string.oa_this_archived_tab_is_no_longer_available
            is CoreStoreException.InvalidArchiveQuery -> R.string.oa_use_a_shorter_search
            else -> fallback
        },
    )

    // Auto-Archive

    /** How long an unused Today tab stays, as the keys of [LIFETIMES]; null keeps it. */
    internal var tabLifetime: String?
        get() = archival.lifetime.takeIf { archival.isOn }
        set(value) {
            if (value != null && value !in LIFETIMES) return
            val previous = archival
            val chosen = Archival(value != null, value ?: archival.lifetime)
            if (chosen == previous && tabLifetimeError == null || !canManageArchive) return
            archival = chosen
            tabLifetimeError = null
            notifyObservers()
            scope.launch {
                try {
                    withContext(storeDispatcher) { store.saveAutomaticTabArchival(chosen.isOn, chosen.lifetime) }
                    knowsArchival = true
                    updateExpiry()
                    sync?.requestExpirySweep()
                    archiveInactivePages()
                } catch (_: CoreStoreException) {
                    if (archival == chosen) archival = previous
                    tabLifetimeError = text(R.string.oa_auto_archive_settings_could_not_be_saved_try_again)
                    notifyObservers()
                }
            }
        }

    internal suspend fun reloadTabLifetime() {
        val loaded = withContext(storeDispatcher) { loadArchival(store) }
        knowsArchival = loaded != null
        if (loaded != null) archival = loaded
        tabLifetimeError = if (loaded != null) null else text(R.string.oa_auto_archive_settings_could_not_be_loaded_try_again)
        updateExpiry()
        notifyObservers()
    }

    internal fun updateLease(owner: Any, lease: Lease) {
        val previous = leases.put(owner, lease)
        leasesDidChange(previous?.isActive != lease.isActive || previous.isReady != lease.isReady)
    }

    internal fun removeLease(owner: Any) {
        if (leases.remove(owner) != null) leasesDidChange(true)
    }

    private fun leasesDidChange(sweeps: Boolean) {
        updateExpiry()
        if (leases.values.none { it.isActive }) {
            archivalTimer?.cancel()
            archivalTimer = null
        } else if (archivalTimer == null) {
            archivalTimer = scope.launch {
                while (isActive) {
                    archiveInactivePages()
                    delay(ARCHIVAL_INTERVAL)
                }
            }
        }
        if (sweeps) sync?.requestExpirySweep()
    }

    private fun updateExpiry() {
        val isReady = knowsArchival && leases.values.any { it.isActive } && leases.values.all { it.isReady }
        expiry = if (!isReady || isArchiveChanging) null else CoreSyncExpirySchedulingState(
            inactiveForSeconds = tabLifetime?.let(LIFETIMES::getValue),
            protectedTabIds = leases.values.mapNotNull { it.selectedTabId },
        )
    }

    /** Signed out, this device archives by itself. A profile with an account leaves it to sync, also while paused. */
    internal suspend fun archiveInactivePages() {
        if (expirySchedulingState() == null) return
        val isSynced = try {
            withContext(storeDispatcher) { store.syncOwner() != null }
        } catch (_: CoreStoreException) {
            tabLifetimeError = text(R.string.oa_auto_archive_could_not_check_this_profile_try_again)
            return notifyObservers()
        }
        val state = expirySchedulingState()
        if (isSynced || state == null) return
        val now = clock()
        if (lastActivityRefresh.let { it == null || now < it || now - it >= ACTIVITY_INTERVAL }) {
            lastActivityRefresh = now
            recordShownActivity()
        }
        val seconds = state.inactiveForSeconds ?: return
        coreProfileDocumentExpiredTabs(snapshot, state.protectedTabIds, now / 1000.0, seconds)
            .forEach { archiveTodayPage(it, null, CoreTabArchiveCloseKind.AUTOMATIC) }
    }

    private fun recordShownActivity() =
        recordActivity(leases.values.filter { it.isActive }.mapNotNullTo(HashSet()) { it.selectedTabId })

    // Writing

    private fun enqueue(write: Write) {
        synchronized(lock) {
            val last = writes.lastOrNull()
            // The list is written whole, so only its latest state matters.
            if (write is TabList && write.isPlain && last is TabList && last.isPlain && last !== writing) {
                writes.removeLast()
            }
            writes.addLast(write)
        }
        scope.launch(storeDispatcher) { writeAll() }
    }

    /** Writes everything that waits, in order; stops at a write the database refuses for now. */
    private fun writeAll(): Boolean {
        while (true) {
            val write = synchronized(lock) { writes.firstOrNull().also { writing = it } } ?: break
            val isWritten = try {
                when (write) {
                    is Edit -> writeEdit(write)
                    is TabList -> writeTabs(write)
                }
                true
            } catch (error: CoreStoreException) {
                if (error is CoreStoreException.Database || error is CoreStoreException.InvalidStoredData) {
                    false
                } else {
                    // Trying again cannot help: forget the edit and show what the database has.
                    synchronized(lock) { writes.remove(write) }
                    scope.launch {
                        archiveError = archiveText(error, R.string.oa_this_archive_action_could_not_be_completed_try_again)
                        showStoredSnapshot()
                    }
                    true
                }
            }
            synchronized(lock) { writing = null }
            if (!isWritten) {
                setFailed(true)
                return false
            }
        }
        setFailed(false)
        return true
    }

    private fun writeEdit(write: Edit) {
        // Only this thread changes the stored copies.
        val base = storedSnapshot
        val entry = write.archive?.invoke(base)
        val next = if (write.archive != null && entry == null) null else write.change(base)
        if (next != null) {
            store.writeSessionBatch(
                listOf(
                    CoreSessionWrite(
                        next, CoreSessionWriteOrigin.Local(write.move), entry?.let { CoreTabArchiveAction.Insert(it) }, null,
                    ),
                ),
            )
            sync?.schedulePush()
        }
        synchronized(lock) {
            storedSnapshot = next ?: base
            writes.remove(write)
        }
    }

    private fun writeTabs(write: TabList) {
        // A close reaches the synced list in the transaction that archives the tab.
        val operations = if (!write.isClosing) emptyList() else {
            store.loadSyncMobileTabState()?.let { publication(write.tabs, it).operations }.orEmpty()
        }
        val isQueued = try {
            store.saveMobileTabs(write.tabs, operations, write.archiving, write.restoring)
        } catch (error: CoreStoreException) {
            if (write.isPlain || error is CoreStoreException.Database || error is CoreStoreException.InvalidStoredData) {
                throw error
            }
            // The tab opened or closed all the same; only the archive did not follow.
            scope.launch {
                showArchiveError(archiveText(error, R.string.oa_this_archive_action_could_not_be_completed_try_again))
            }
            store.saveMobileTabs(write.tabs, operations, null, null)
        }
        synchronized(lock) {
            storedTabs = write.tabs
            writes.remove(write)
        }
        if (isQueued) sync?.schedulePush()
    }

    private fun setFailed(failed: Boolean) {
        if (hasFailed == failed) return
        hasFailed = failed
        sync?.setLocalPersistenceBlocked(failed)
        if (!failed) {
            // The list waited for the disk.
            publishTabs()
            sync?.schedulePull()
            sync?.schedulePush()
        }
        scope.launch { notifyObservers() }
    }

    /** What the database holds with the edits that still wait done again on top. */
    private fun showStoredSnapshot() {
        snapshot = synchronized(lock) {
            writes.filterIsInstance<Edit>().fold(storedSnapshot) { spaces, edit -> edit.change(spaces) ?: spaces }
        }
        notifyObservers()
    }

    private fun publishTabs() {
        if (hasFailed) return
        try {
            val state = store.loadSyncMobileTabState() ?: return
            val operations = publication(storedTabs, state).operations
            if (operations.isEmpty()) return
            if (store.saveMobileTabs(storedTabs, operations, null, null)) sync?.schedulePush()
        } catch (_: CoreStoreException) {
            // The list is compared whole, so the next change publishes this one too.
        }
    }

    private fun publication(tabs: List<CoreSyncMobileTabEntry>, state: CoreSyncMobileTabState?): CoreMobileTabPublication =
        coreMobileTabPublication(device, tabs.filter { TabAddress.isShared(it.record.urlString) }, state)

    /** Waits until everything is on disk; false when the database refused. */
    internal suspend fun flush(): Boolean {
        publishTabsNow()
        val isWritten = withContext(storeDispatcher) { writeAll() }
        pageStates.flush()
        return isWritten
    }

    // SyncProfile

    override suspend fun retryPersistence(): Boolean = withContext(storeDispatcher) { writeAll() }

    override fun attachSync(sync: ProfileSync) {
        this.sync = sync
        sync.setLocalPersistenceBlocked(hasFailed)
        scope.launch(storeDispatcher) { publishTabs() }
    }

    override fun applyRemoteSnapshot(snapshot: CoreSessionSnapshot) {
        if (!coreProfileDocumentIsValid(snapshot, VERSION)) return
        val isNew = synchronized(lock) { (storedSnapshot != snapshot).also { storedSnapshot = snapshot } }
        if (isNew) scope.launch { showStoredSnapshot() }
    }

    override fun spacesDidRename(renames: List<CoreSyncSpaceRename>) {
        scope.launch { renames.forEach { renamedSpaces[it.from] = it.to } }
    }

    override fun archiveDidChange() {
        scope.launch {
            archiveRevision++
            notifyObservers()
        }
    }

    override fun mobileTabsDidChange() = publishTabs()

    override fun localMobileTabs(): List<CoreSyncMobileTabEntry> = publication(storedTabs, null).entries

    override fun expirySchedulingState(): CoreSyncExpirySchedulingState? = expiry.takeIf { !hasFailed }

    override fun refreshExpiryActivity(): Boolean {
        if (expirySchedulingState() == null) return false
        scope.launch { recordShownActivity() }
        return true
    }

    internal fun text(id: Int, vararg arguments: Any): String = context.getString(id, *arguments)

    /** In whole seconds, as the server sends a tab back: a fraction would make every answer look like an older tab. */
    private fun referenceTime(): Double = clock() / 1000 - REFERENCE_DATE

    companion object {
        internal val VERSION = coreSessionSnapshotCurrentVersion()

        /** Auto-Archive's choices in seconds. */
        val LIFETIMES: Map<String, Long> = linkedMapOf(
            "12h" to 12 * 3600L, "24h" to 24 * 3600L, "3d" to 3 * 86400L, "7d" to 7 * 86400L, "30d" to 30 * 86400L,
        )
        internal const val ARCHIVE_PAGE = 50
        private const val DEFAULT_LIFETIME = "30d"
        private const val PUBLISH_DELAY = 1_000L
        private const val ARCHIVAL_INTERVAL = 60_000L
        private const val ACTIVITY_INTERVAL = 300_000L
        private const val MAX_FAILED_WRITES = 32
        private const val LISTED_ENTRIES_LIMIT = 300

        /** 1 January 2001 in Unix time: the core's dates of this device's tabs count from there. */
        private const val REFERENCE_DATE = 978_307_200.0

        private var shared: Deferred<ProfileDocument>? = null

        /** The app's profile, opened once per process. A failed open can be tried again. Main thread only. */
        suspend fun shared(context: Context): ProfileDocument {
            val opening = shared ?: run {
                val application = context.applicationContext
                val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
                scope.async {
                    open(application, scope, deleteChat = ChatFiles(application)::delete).also {
                        scope.launch { it.forgetUnusedFiles(OpenedFiles(application)) }
                    }
                }.also { shared = it }
            }
            try {
                return opening.await()
            } catch (error: Exception) {
                if (opening.isCancelled && shared === opening) shared = null
                throw error
            }
        }

        internal suspend fun open(
            context: Context,
            scope: CoroutineScope,
            storeDispatcher: CoroutineDispatcher = Executors.newSingleThreadExecutor { Thread(it, "openarc-profile") }
                .asCoroutineDispatcher(),
            fileDispatcher: CoroutineDispatcher = Dispatchers.IO.limitedParallelism(1),
            deleteChat: (String) -> Unit = {},
            clock: () -> Long = System::currentTimeMillis,
        ): ProfileDocument {
            val directory = File(context.filesDir, "MobileProfile")
            val pageStates = PageStates(File(directory, "Pages"), scope, fileDispatcher)
            val document = withContext(storeDispatcher) {
                directory.mkdirs()
                val store = CoreSessionStore(File(directory, "OpenArc.sqlite").path, defaultSpaceTitle(context))
                val snapshot = store.loadSnapshot() ?: CoreSessionSnapshot(null, null, emptyList(), null)
                if (!coreProfileDocumentIsValid(snapshot, VERSION)) {
                    throw CoreStoreException.InvalidStoredData("the saved Spaces are not valid")
                }
                ProfileDocument(
                    context, store, storeDispatcher, scope,
                    Loaded(snapshot, coreMobileLocalTabs(store.loadMobileTabs().orEmpty()), loadArchival(store)),
                    device(context), pageStates, PinnedTabs(context), deleteChat, clock,
                )
            }
            val ids = document.tabs.mapTo(HashSet()) { it.id }
            pageStates.prune(ids)
            document.pins.keep(ids)
            return document
        }

        private fun loadArchival(store: CoreSessionStore): Archival? = try {
            store.loadAutomaticTabArchivalSettings().let {
                Archival(it.enabled, it.lifetime?.takeIf(LIFETIMES::containsKey) ?: DEFAULT_LIFETIME)
            }
        } catch (_: CoreStoreException) {
            null
        }

        /** This installation's own id. It stays out of backups, so a restored phone never writes over the old one's list. */
        private fun device(context: Context): CoreMobileTabDevice {
            val file = File(context.noBackupFilesDir, "MobileTabDevice")
            val id = runCatching { UUID.fromString(file.readText()) }.getOrNull()
                ?: UUID.randomUUID().also { AtomicFile(file).replace(it.toString().toByteArray()) }
            // The core takes up to 32 bytes without a colon.
            var model = Build.MODEL.orEmpty().replace(':', ' ').trim()
            while (model.toByteArray().size > 32) model = model.dropLast(1)
            return CoreMobileTabDevice(id.toString(), model.ifEmpty { "Android" })
        }

        private fun defaultSpaceTitle(context: Context) = context.getString(R.string.oa_browser_space_default_title, 1)

        internal fun newId(): String = UUID.randomUUID().toString()
    }
}
