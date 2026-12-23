package com.levochkaa.openarc.data.sync

import android.os.Looper
import com.levochkaa.openarc.data.ai.SecretStore
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.withContext
import uniffi.openarc_core.CoreFolderOperation
import uniffi.openarc_core.CoreMobileTabDevice
import uniffi.openarc_core.CorePatch
import uniffi.openarc_core.CoreSessionSnapshot
import uniffi.openarc_core.CoreSessionStore
import uniffi.openarc_core.CoreSessionWrite
import uniffi.openarc_core.CoreSessionWriteOrigin
import uniffi.openarc_core.CoreSyncExpirySchedulingState
import uniffi.openarc_core.CoreSyncMobileTabEntry
import uniffi.openarc_core.CoreSyncMobileTabRecord
import uniffi.openarc_core.CoreSyncSpaceCreate
import uniffi.openarc_core.CoreSyncSpacePatch
import uniffi.openarc_core.CoreSyncSpaceRename
import uniffi.openarc_core.coreMobileTabPublication
import uniffi.openarc_core.coreProfileDocumentApply
import uniffi.openarc_core.coreSessionSnapshotCurrentVersion

/** The least a profile document does: Spaces and this device's tabs over a real store. */
class TestProfile(folder: File, private val device: String) : SyncProfile {
    override val store = CoreSessionStore(File(folder, "$device.sqlite").path, "Space")
    private val thread = Executors.newSingleThreadExecutor().asCoroutineDispatcher()

    /** How often anything asked for the store's thread. */
    val dispatches = AtomicInteger()
    override val storeDispatcher = object : CoroutineDispatcher() {
        override fun dispatch(context: CoroutineContext, block: Runnable) {
            dispatches.incrementAndGet()
            thread.dispatch(context, block)
        }
    }
    override val hasUncommittedWrites = false

    @Volatile
    var snapshot = store.loadSnapshot() ?: CoreSessionSnapshot(null, null, emptyList(), null)
        private set
    private var tabs = emptyList<CoreSyncMobileTabEntry>()
    private lateinit var sync: ProfileSync

    val spaceTitles: List<String> get() = snapshot.spaces.orEmpty().map { it.title }

    suspend fun createSpace(id: String, title: String) =
        edit(CoreFolderOperation.CreateSpace(id, CoreSyncSpaceCreate(title, "globe", false, null), null, null))

    suspend fun renameSpace(id: String, title: String) =
        edit(CoreFolderOperation.PatchSpace(id, CoreSyncSpacePatch(title, null, null, CorePatch.Unchanged)))

    suspend fun openTab(id: String, url: String) = withContext(storeDispatcher) {
        tabs = tabs + CoreSyncMobileTabEntry(id, CoreSyncMobileTabRecord(url, null, 800_000_000.0, 800_000_000.0))
        publish()
    }

    /** Every device's tabs, as this device knows them. */
    suspend fun accountTabs(): List<CoreSyncMobileTabEntry> = withContext(storeDispatcher) {
        store.loadSyncMobileTabState()?.live.orEmpty().map { (id, record) -> CoreSyncMobileTabEntry(id, record) }
    }

    private suspend fun edit(operation: CoreFolderOperation) = withContext(storeDispatcher) {
        val next = checkNotNull(coreProfileDocumentApply(snapshot, coreSessionSnapshotCurrentVersion(), listOf(operation), null, "Space"))
        store.writeSessionBatch(listOf(CoreSessionWrite(next, CoreSessionWriteOrigin.Local(null), null, null)))
        snapshot = next
        sync.schedulePush()
    }

    private fun publish() {
        val state = store.loadSyncMobileTabState()
        val operations = state?.let { coreMobileTabPublication(identity(), tabs, it).operations }.orEmpty()
        if (store.saveMobileTabs(tabs, operations, null, null)) sync.schedulePush()
    }

    private fun identity() = CoreMobileTabDevice(device, "Pixel 10")

    fun close() = thread.close()

    override suspend fun retryPersistence() = true

    override fun attachSync(sync: ProfileSync) {
        this.sync = sync
    }

    override fun applyRemoteSnapshot(snapshot: CoreSessionSnapshot) {
        this.snapshot = snapshot
    }

    override fun spacesDidRename(renames: List<CoreSyncSpaceRename>) = Unit

    override fun archiveDidChange() = Unit

    override fun mobileTabsDidChange() = publish()

    override fun localMobileTabs(): List<CoreSyncMobileTabEntry> =
        coreMobileTabPublication(identity(), tabs, null).entries

    override fun expirySchedulingState(): CoreSyncExpirySchedulingState? = null

    override fun refreshExpiryActivity() = false
}

class TestSecrets : SecretStore {
    val values = ConcurrentHashMap<String, String>()

    override fun read(name: String): String? = values[name]

    /** What was encrypted on the main thread, which the Keystore can hold up. */
    val writtenOnMain = ConcurrentHashMap.newKeySet<String>()

    override fun write(name: String, value: String?) {
        if (value != null && Looper.getMainLooper().isCurrentThread) writtenOnMain += name
        if (value == null) values.remove(name) else values[name] = value
    }
}
