package com.levochkaa.openarc.engine.chromium

import com.levochkaa.openarc.bridge.PageBridge
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownloads
import org.chromium.base.Callback
import org.chromium.base.ThreadUtils
import org.chromium.chrome.browser.download.DangerousDownloadDialogBridge
import org.chromium.chrome.browser.download.DownloadDelegateImpl
import org.chromium.chrome.browser.download.DownloadDialogBridge
import org.chromium.chrome.browser.download.DownloadInfo
import org.chromium.chrome.browser.download.DownloadItem
import org.chromium.chrome.browser.download.DownloadManagerService
import org.chromium.chrome.browser.download.DownloadMessageUiController
import org.chromium.chrome.browser.download.DownloadNotifier
import org.chromium.chrome.browser.download.DownloadPromptStatus
import org.chromium.chrome.browser.profiles.ProfileKey
import org.chromium.components.download.DownloadCollectionBridge
import org.chromium.components.download.DownloadState
import org.chromium.components.offline_items_collection.ContentId
import org.chromium.components.offline_items_collection.FailState
import org.chromium.components.offline_items_collection.OfflineItem
import org.chromium.components.offline_items_collection.UpdateDelta
import org.chromium.url.GURL
import java.io.File

/**
 * Chromium's downloads, into a folder of the app's own: the browser moves a finished file to the public one itself.
 * Chromium starts to receive at once; a refused transfer is cancelled and its bytes are deleted.
 */
class ChromiumDownloads internal constructor(private val engine: ChromiumEngine) : EngineDownloads {
    override var listener: EngineDownloads.Listener? = null

    private class Transfer(var item: DownloadItem) {
        var isAsked = false
        var isAccepted = false
    }

    private val transfers = HashMap<String, Transfer>()

    /** Chromium holds these until the person's yes to its warning, which the browser's own question carries. */
    private val warnings = HashMap<String, Runnable>()

    /** Whether a private page's file is still coming. */
    internal val hasPrivate get() = transfers.values.any { it.item.isPrivate }

    private val DownloadItem.isPrivate get() = downloadInfo?.isPrivate == true

    private val DownloadInfo.isPrivate get() = otrProfileId != null

    /** The page made the file itself. */
    private val DownloadInfo.isGenerated get() = url.scheme == "blob" || url.scheme == "data"

    /** The page of a generated file; a blob's address holds its site when the page sends no referrer. */
    private val DownloadInfo.pageUrl get() = referrer?.spec?.ifEmpty { null } ?: url.spec.removePrefix("blob:")

    init {
        DangerousDownloadDialogBridge.setQuestion { id, accept ->
            warnings[id] = accept
            // One that comes after the yes. Chromium is still in the middle of telling about it.
            ThreadUtils.postOnUiThread { if (transfers[id]?.isAccepted == true) release(id) }
        }
        engine.whenStarted { profile ->
            // The service sets a delegate of its own when it is made.
            val service = DownloadManagerService.getDownloadManagerService()
            DownloadCollectionBridge.setDownloadDelegate(object : DownloadDelegateImpl() {
                /** Chromium publishes a file itself unless it is on a card. */
                override fun isDownloadOnSDCard(filePath: String) = true
            })
            val folder = engine.context.getExternalFilesDir("Transfers") ?: engine.context.filesDir.resolve("Transfers")
            folder.mkdirs()
            // What is left of an earlier launch: transfers it did not finish, and files nobody said yes to.
            folder.listFiles()?.forEach { it.delete() }
            DownloadDialogBridge.setDownloadAndSaveFileDefaultDirectory(profile, folder.path)
            DownloadDialogBridge.setPromptForDownloadAndroid(profile, DownloadPromptStatus.DONT_SHOW)
            service.addDownloadObserver(Observer())
            service.getAllDownloads(null)
        }
    }

    /** Runs in the selected page of some window, whose cookies the request takes along. */
    override fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean) = engine.whenStarted {
        val pages = engine.pageEngines.flatMap { it.livePages }.filter { it.isPrivate == isPrivate }
        val contents = pages.firstOrNull { it.state.url == referrer }?.tab?.webContents ?: pages.firstOrNull()?.tab?.webContents
        if (contents != null) PageBridge.download(contents, url, referrer.orEmpty(), suggestedName.orEmpty())
    }

    override fun pause(id: String) = with(id) { service, item ->
        service.pauseDownload(item.contentId, item.downloadInfo?.otrProfileId)
    }

    /** Chrome's service has forgotten a paused transfer, and takes it back only as one that runs. */
    override fun resume(id: String) = with(id) { service, item ->
        val info = DownloadInfo.Builder.fromDownloadInfo(item.downloadInfo ?: return@with).setIsPaused(false).build()
        service.resumeDownload(item.contentId, DownloadItem(false, info))
    }

    override fun cancel(id: String) = with(id) { service, item ->
        service.cancelDownload(item.contentId, item.downloadInfo?.otrProfileId)
    }

    private fun with(id: String, run: (DownloadManagerService, DownloadItem) -> Unit) {
        val item = transfers[id]?.item ?: return
        run(DownloadManagerService.getDownloadManagerService(), item)
    }

    private fun onItem(item: DownloadItem) {
        val info = item.downloadInfo ?: return
        val id = item.id ?: return
        val known = transfers[id]
        // One from an earlier launch, whose file the browser has dealt with.
        if (known == null && info.state() != DownloadState.IN_PROGRESS) return
        val transfer = known ?: Transfer(item).also { transfers[id] = it }
        transfer.item = item
        if (info.fileName.isNullOrEmpty()) {
            // It ended before it had a name to ask about.
            if (info.state() == DownloadState.CANCELLED || info.state() == DownloadState.INTERRUPTED) {
                drop(id, transfer)
                listener?.onChanged(info.download(id, EngineDownload.Status.FAILED))
            }
            return
        }
        val listener = listener ?: return
        if (!transfer.isAsked) {
            transfer.isAsked = true
            listener.onAsk(info.download(id, EngineDownload.Status.ASKING)) { isAccepted ->
                transfer.isAccepted = isAccepted
                if (isAccepted) {
                    onItem(transfer.item)
                    release(id)
                } else {
                    drop(id, transfer)
                }
            }
            info.originalUrl?.let { url -> engine.pageEngines.forEach { it.closeEmpty(url) } }
            return
        }
        if (!transfer.isAccepted) return
        val status = when (info.state()) {
            DownloadState.COMPLETE -> EngineDownload.Status.COMPLETED
            DownloadState.CANCELLED -> EngineDownload.Status.CANCELLED
            DownloadState.INTERRUPTED -> if (info.isResumable) EngineDownload.Status.PAUSED else EngineDownload.Status.FAILED
            else -> if (info.isPaused) EngineDownload.Status.PAUSED else EngineDownload.Status.RUNNING
        }
        // The browser forgets these too, and would list one that failed again as another.
        if (status != EngineDownload.Status.RUNNING && status != EngineDownload.Status.PAUSED) {
            transfers.remove(id)
            warnings.remove(id)
        }
        listener.onChanged(info.download(id, status))
        if (item.isPrivate) ThreadUtils.postOnUiThread(engine::dropPrivateData)
    }

    private fun release(id: String) {
        warnings.remove(id)?.run()
    }

    private fun drop(id: String, transfer: Transfer) {
        transfers.remove(id)
        warnings.remove(id)
        val service = DownloadManagerService.getDownloadManagerService()
        val profile = transfer.item.downloadInfo?.otrProfileId
        service.cancelDownload(transfer.item.contentId, profile)
        // A short one is complete by now, and then its file stays.
        val file = transfer.item.downloadInfo?.filePath?.takeIf { it.isNotEmpty() }?.let(::File)
        if (transfer.item.downloadInfo?.state() == DownloadState.COMPLETE) file?.delete()
        service.removeDownload(id, profile, false)
        if (profile != null) ThreadUtils.postOnUiThread(engine::dropPrivateData)
    }

    private fun DownloadInfo.download(id: String, status: EngineDownload.Status) = EngineDownload(
        id = id,
        url = if (isGenerated) pageUrl else url.spec,
        fileName = fileName.orEmpty(),
        mimeType = mimeType?.ifEmpty { null },
        receivedBytes = bytesReceived,
        totalBytes = bytesTotalSize.takeIf { it > 0 },
        status = status,
        path = filePath,
        isPrivate = isPrivate,
        isOutOfSpace = state() == DownloadState.INTERRUPTED && failState == FailState.FILE_NO_SPACE,
        isGenerated = isGenerated,
        isDangerous = isDangerous,
    )

    private inner class Observer : DownloadManagerService.DownloadObserver {
        /** The browser forgets the transfers of an earlier launch, so the engine does not go on with them. */
        override fun onAllDownloadsRetrieved(list: List<DownloadItem>, profileKey: ProfileKey) {
            val service = DownloadManagerService.getDownloadManagerService()
            for (item in list) if (item.id !in transfers) service.removeDownload(item.id, item.downloadInfo?.otrProfileId, false)
        }

        override fun onDownloadItemCreated(item: DownloadItem) = onItem(item)

        override fun onDownloadItemUpdated(item: DownloadItem) = onItem(item)

        override fun onDownloadItemRemoved(guid: String) = Unit

        override fun onAddOrReplaceDownloadSharedPreferenceEntry(id: ContentId) = Unit
    }

    /** Notifications are the browser's own. */
    private object NoNotifier : DownloadNotifier {
        override fun notifyDownloadSuccessful(
            info: DownloadInfo, systemDownloadId: Long, canResolve: Boolean, isSupportedMimeType: Boolean,
        ) = Unit

        override fun notifyDownloadFailed(info: DownloadInfo) = Unit

        override fun notifyDownloadProgress(info: DownloadInfo, startTime: Long, canDownloadWhileMetered: Boolean) = Unit

        override fun notifyDownloadPaused(info: DownloadInfo) = Unit

        override fun notifyDownloadInterrupted(info: DownloadInfo, isAutoResumable: Boolean, pendingState: Int) = Unit

        override fun notifyDownloadCanceled(id: ContentId) = Unit

        override fun removeDownloadNotification(notificationId: Int, info: DownloadInfo) = Unit
    }

    /** So is what the window says about a download, and the question before it, in a private page too. */
    private object NoMessages : DownloadMessageUiController {
        override fun onDownloadStarted() = Unit

        override fun onNotificationShown(id: ContentId, notificationId: Int) = Unit

        override fun addDownloadInterstitialSource(originalUrl: GURL) = Unit

        override fun isDownloadInterstitialItem(originalUrl: GURL, guid: String?) = false

        override fun showIncognitoDownloadMessage(callback: Callback<Boolean>) = callback.onResult(true)

        override fun onItemsAdded(items: List<OfflineItem>) = Unit

        override fun onItemRemoved(id: ContentId) = Unit

        override fun onItemUpdated(item: OfflineItem, updateDelta: UpdateDelta?) = Unit

        override fun isShowing() = false
    }

    companion object {
        /** Before Chrome makes its service, which is with its first window. */
        fun takeInterface() = DownloadManagerService.setInterface(NoNotifier, NoMessages)
    }
}
