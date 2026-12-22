package com.levochkaa.openarc.data.sync

import kotlinx.coroutines.CoroutineDispatcher
import uniffi.openarc_core.CoreSessionSnapshot
import uniffi.openarc_core.CoreSessionStore
import uniffi.openarc_core.CoreSyncExpirySchedulingState
import uniffi.openarc_core.CoreSyncMobileTabEntry
import uniffi.openarc_core.CoreSyncSpaceRename

/**
 * What sync needs from the profile document: the iOS app's `BrowserSyncSnapshotApplying`, `BrowserSyncMobileTabApplying`
 * and `BrowserSyncExpiryScheduling`. The core calls most of it while it runs a pull or a push, on the store's thread. The
 * main thread and the store's never wait for each other.
 */
interface SyncProfile {
    /** The open profile database. Sync and the document share this one, always on [storeDispatcher]. */
    val store: CoreSessionStore

    /** One thread. The core's sync service runs here too; HTTP does not. */
    val storeDispatcher: CoroutineDispatcher

    /** Writes that failed and wait for Retry, or a full write buffer. Sync stands still meanwhile. Any thread. */
    val hasUncommittedWrites: Boolean

    /** Writes them again; false when they fail again or can no longer be saved. Main thread. */
    suspend fun retryPersistence(): Boolean

    /**
     * Sync starts, or a new server replaces the old [ProfileSync]. The document keeps [sync] and tells it at once about
     * [hasUncommittedWrites], then publishes its tab list as [mobileTabsDidChange] does. Main thread.
     */
    fun attachSync(sync: ProfileSync)

    // The rest is called on the store's thread.

    /**
     * The store already has this state. The document only shows it, and drops it while [hasUncommittedWrites] or when
     * `coreProfileDocumentIsValid` refuses it.
     */
    fun applyRemoteSnapshot(snapshot: CoreSessionSnapshot)

    /** Spaces took new ids as this device joined the account; the session with them comes next. */
    fun spacesDidRename(renames: List<CoreSyncSpaceRename>)

    /** Sync added or removed Archive entries in the store. */
    fun archiveDidChange()

    /** The server's tab lists changed: queue what this device's own list still has to send (`flushMobileTabSync`). */
    fun mobileTabsDidChange()

    /** This device's tabs as they are published (`coreMobileTabPublication(…, state = null).entries`), without chats. */
    fun localMobileTabs(): List<CoreSyncMobileTabEntry>

    /** Null while a window still loads, none is active, or the Auto-Archive settings are unknown. */
    fun expirySchedulingState(): CoreSyncExpirySchedulingState?

    /** Records activity for the tabs the active windows show; false when that could not be saved. */
    fun refreshExpiryActivity(): Boolean
}

/** What the document tells sync, from the main thread or the store's. Nothing here waits. */
interface ProfileSync {
    /** The store has new queued changes. Sync sends them after a pause without another call. */
    fun schedulePush()

    fun schedulePull()

    /** Follows [SyncProfile.hasUncommittedWrites]. */
    fun setLocalPersistenceBlocked(isBlocked: Boolean)

    /** The Auto-Archive settings, or which windows are active and loaded, changed. */
    fun requestExpirySweep()
}
