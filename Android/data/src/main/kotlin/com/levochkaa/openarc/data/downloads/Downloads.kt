package com.levochkaa.openarc.data.downloads

import android.content.Context
import android.net.Uri
import android.util.AtomicFile
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.downloads.Download.Status
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownloads
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import uniffi.openarc_core.coreMobileDownloadRenamed
import uniffi.openarc_core.coreMobileDownloadSafeFilename
import uniffi.openarc_core.coreMobileDownloadSourceUrl

/** A window that can ask the person about a download. */
fun interface DownloadQuestions {
    fun ask(download: Download, answer: (Boolean) -> Unit)
}

/**
 * The app's downloads, one list for every window. The engine transfers into its own folder; a finished file moves to the
 * public Downloads folder. Only finished files are kept across launches, and one from a private page leaves the list with
 * the process. A transfer ends with the process too: [onActive] starts the service that keeps it while one runs. Main
 * thread only.
 */
class Downloads(
    private val context: Context,
    private val engine: EngineDownloads,
    private val scope: CoroutineScope,
    private val folder: PublicFolder = SystemDownloadsFolder(context),
    /** One at a time, so the list on disk is written in order. */
    private val disk: CoroutineDispatcher = Dispatchers.IO.limitedParallelism(1),
    private val freeSpace: () -> Long = { context.filesDir.usableSpace },
    private val onActive: (Transfers) -> Unit = { DownloadService.start(context, it) },
) : Transfers {
    private val list = AtomicFile(File(context.filesDir, "downloads.json"))
    private val shown = MutableStateFlow<List<Download>>(emptyList())
    private val failure = MutableStateFlow<Int?>(null)

    /** The entry of each of the engine's transfers. */
    private val entryIds = mutableMapOf<String, String>()

    /** Finished transfers, by their entry, whose file is still the engine's: the public folder did not take it. */
    private val unsaved = mutableMapOf<String, EngineDownload>()
    private var isLoaded = false

    /** A row taken off the list while Undo is offered, and how many rows stood below it. */
    private class Aside(val entry: Download, val below: Int)

    private val aside = mutableMapOf<String, Aside>()

    /** What went wrong with the list itself. */
    private var listProblem: Int? = null
        set(value) {
            field = value
            showProblem()
        }

    /** Newest first. */
    override val entries: StateFlow<List<Download>> = shown.asStateFlow()

    /** What went wrong with the list or with saving a file, as a string's id; [retry] tries again. */
    val error: StateFlow<Int?> = failure.asStateFlow()

    private class Question(val window: DownloadQuestions, val answer: (Boolean) -> Unit)

    /** The one in front is last. */
    private val windows = mutableListOf<DownloadQuestions>()
    private val questions = mutableListOf<Question>()

    init {
        engine.listener = EngineEvents()
        scope.launch { load() }
    }

    private inner class EngineEvents : EngineDownloads.Listener {
        override fun onAsk(download: EngineDownload, answer: (Boolean) -> Unit) {
            val entry = entry(download)
            // Nobody is there to say yes.
            val window = windows.lastOrNull() ?: return answer(false)
            val question = Question(window) { accepted -> if (accepted) accept(download, entry, answer) else answer(false) }
            questions += question
            window.ask(entry) { accepted -> if (questions.remove(question)) question.answer(accepted) }
        }

        override fun onChanged(download: EngineDownload) {
            // One that fails before it has a name was never asked about, but the person waits for it.
            val id = entryIds[download.id]
                ?: if (download.status == EngineDownload.Status.FAILED) add(download, entry(download)) else return
            when (download.status) {
                EngineDownload.Status.ASKING -> {}
                EngineDownload.Status.RUNNING -> {
                    val wasActive = isActive(id)
                    change(id) { it.receiving(download, Status.DOWNLOADING) }
                    // The person or the engine itself took up one that stood still, and the service has ended meanwhile.
                    if (!wasActive) onActive(this@Downloads)
                }
                EngineDownload.Status.PAUSED -> change(id) {
                    val message = R.string.oa_there_is_not_enough_free_space_on_this_device.takeIf { download.isOutOfSpace }
                    it.receiving(download, Status.PAUSED).copy(error = message?.let(context::getString))
                }
                EngineDownload.Status.CANCELLED -> finish(download, id) { it.copy(status = Status.CANCELLED, error = null) }
                EngineDownload.Status.FAILED -> finish(download, id) { it.failed(R.string.oa_downloads_error_transfer) }
                EngineDownload.Status.COMPLETED -> {
                    finish(download, id) { it.receiving(download, Status.SAVING) }
                    scope.launch { save(download, id) }
                }
            }
        }
    }

    private fun entry(download: EngineDownload) = Download(
        id = UUID.randomUUID().toString(),
        fileName = coreMobileDownloadSafeFilename(download.fileName),
        sourceUrl = coreMobileDownloadSourceUrl(download.url, null),
        status = Status.DOWNLOADING,
        totalBytes = download.totalBytes,
        isPrivate = download.isPrivate,
        isGenerated = download.isGenerated,
        // An app can do anything once installed, and nobody has checked this one.
        isDangerous = download.isDangerous || download.fileName.endsWith(".apk", ignoreCase = true),
    )

    /**
     * [window] is there, and in front of the others: it is asked before anything is written, and no leaves no trace.
     * Without a window every transfer is refused.
     */
    fun addWindow(window: DownloadQuestions) {
        windows.remove(window)
        windows += window
        // Android refuses to start the service from the background; now the app is seen.
        if (shown.value.any { it.isActive }) onActive(this)
    }

    /** [window] is gone, and what it still asks is answered with no. */
    fun removeWindow(window: DownloadQuestions) {
        windows.remove(window)
        val open = questions.filter { it.window === window }
        questions.removeAll(open)
        open.forEach { it.answer(false) }
    }

    private fun accept(download: EngineDownload, entry: Download, answer: (Boolean) -> Unit) {
        val id = add(download, entry)
        // The copy in the public folder is written while the engine's is still there.
        val needed = download.totalBytes?.let { it * 2 - download.receivedBytes } ?: 0
        if (needed > freeSpace()) {
            finish(download, id) { it.failed(R.string.oa_there_is_not_enough_free_space_on_this_device) }
            return answer(false)
        }
        onActive(this)
        answer(true)
    }

    private fun add(download: EngineDownload, entry: Download): String {
        entryIds[download.id] = entry.id
        shown.value = listOf(entry) + shown.value
        return entry.id
    }

    private fun finish(download: EngineDownload, id: String, change: (Download) -> Download) {
        entryIds.remove(download.id)
        change(id, change)
    }

    private fun change(id: String, change: (Download) -> Download) {
        shown.value = shown.value.map { if (it.id == id) change(it) else it }
    }

    private fun isActive(id: String) = shown.value.any { it.id == id && it.isActive }

    private fun Download.receiving(download: EngineDownload, status: Status) =
        copy(status = status, receivedBytes = download.receivedBytes, totalBytes = download.totalBytes, error = null)

    private fun Download.failed(message: Int) = copy(status = Status.FAILED, error = context.getString(message))

    /** Copies the file to the public folder. The engine's own goes only after that, so [retry] can copy it again. */
    private suspend fun save(download: EngineDownload, id: String) {
        val name = shown.value.first { it.id == id }.fileName
        val file = File(download.path.orEmpty())
        var problem = R.string.oa_downloads_error_destination
        var isLeft = false
        val saved = withContext(disk) {
            try {
                folder.save(file, name, mimeType(name, download.mimeType)).also { file.delete() }
            } catch (_: IOException) {
                isLeft = file.exists()
                if (file.length() > freeSpace()) problem = R.string.oa_there_is_not_enough_free_space_on_this_device
                null
            }
        }
        if (saved == null) {
            if (isLeft) unsaved[id] = download
            change(id) { it.failed(problem) }
            return showProblem()
        }
        change(id) {
            it.copy(
                fileName = saved.fileName, status = Status.COMPLETED, receivedBytes = saved.bytes, totalBytes = saved.bytes,
                error = null, uri = saved.uri,
            )
        }
        showProblem()
        if (shown.value.any { it.id == id && !it.isPrivate }) write(R.string.oa_downloads_error_save)
    }

    private fun showProblem() {
        failure.value = listProblem ?: R.string.oa_downloads_error_destination.takeIf { unsaved.isNotEmpty() }
    }

    // Transfers

    fun start(url: String, referrer: String? = null, suggestedName: String? = null, isPrivate: Boolean = false) =
        engine.start(url, referrer, suggestedName, isPrivate)

    fun pause(id: String) = transfer(id, engine::pause)

    fun resume(id: String) = transfer(id, engine::resume)

    override fun cancel(id: String) = transfer(id, engine::cancel)

    private fun transfer(id: String, action: (String) -> Unit) {
        entryIds.entries.firstOrNull { it.value == id }?.let { action(it.key) }
    }

    // The list

    fun canRemove(id: String): Boolean =
        shown.value.firstOrNull { it.id == id }?.let { !it.isActive && it.status != Status.PAUSED } == true

    /** Takes a finished, cancelled or failed one off the list; [deletingFile] also deletes its file. */
    suspend fun remove(id: String, deletingFile: Boolean): Boolean {
        val entry = shown.value.firstOrNull { it.id == id }
        if (entry == null || !canRemove(id)) return false
        if (deletingFile && entry.uri != null && !withContext(disk) { folder.delete(entry.uri) }) {
            listProblem = R.string.oa_downloads_error_remove
            return false
        }
        shown.value = shown.value.filter { it.id != id }
        unsaved.remove(id)?.let { left ->
            withContext(disk) { File(left.path.orEmpty()).delete() }
            showProblem()
        }
        if (entry.uri != null) write(R.string.oa_downloads_error_remove)
        return true
    }

    /** Takes one off the list while Undo is offered. Its file stays until [deleteAside], and so does its record. */
    fun setAside(id: String): Boolean {
        if (!canRemove(id)) return false
        val index = shown.value.indexOfFirst { it.id == id }
        aside[id] = Aside(shown.value[index], shown.value.lastIndex - index)
        shown.value = shown.value.filter { it.id != id }
        return true
    }

    /** Undo: back to its place. */
    fun bringBack(id: String) {
        val row = aside.remove(id) ?: return
        shown.value = shown.value.with(row)
    }

    /** Undo is no longer offered: the file goes, or comes back to the list when the system keeps it. */
    fun deleteAside(id: String) {
        val uri = aside[id]?.entry?.uri ?: return bringBack(id)
        scope.launch {
            if (withContext(disk) { folder.delete(uri) }) {
                aside.remove(id)
                write(R.string.oa_downloads_error_remove)
            } else {
                bringBack(id)
                listProblem = R.string.oa_downloads_error_remove
            }
        }
    }

    /** New ones come on top, so a place is counted from the end. */
    private fun List<Download>.with(row: Aside): List<Download> {
        val index = (size - row.below).coerceIn(0, size)
        return take(index) + row.entry + drop(index)
    }

    /** Gives a finished file the name the person [typed]. False when the folder refuses. */
    suspend fun rename(id: String, typed: String): Boolean {
        val entry = shown.value.firstOrNull { it.id == id && it.status == Status.COMPLETED }
        val uri = entry?.uri ?: return false
        val name = coreMobileDownloadRenamed(entry.fileName, typed) ?: return true
        val given = withContext(disk) { folder.rename(uri, name, mimeType(name, null)) } ?: return false
        change(id) { it.copy(fileName = given) }
        if (!entry.isPrivate) write(R.string.oa_downloads_error_save)
        return true
    }

    /** What finished, also when its file has gone since. */
    val completedIds: Set<String> get() = shown.value.filter { it.uri != null }.mapTo(HashSet()) { it.id }

    /** Takes [ids] off the list. The files stay in the Downloads folder. */
    suspend fun clear(ids: Set<String>) {
        shown.value = shown.value.filter { it.id !in ids || !canRemove(it.id) }
        write(R.string.oa_downloads_error_clear)
    }

    /** Looks again which files are still there: the person can delete one in another app. */
    suspend fun refresh() {
        val uris = shown.value.mapNotNull { it.uri }
        val existing = withContext(disk) { uris.filterTo(HashSet(), folder::exists) }
        shown.value = shown.value.map {
            when (it.uri) {
                null -> it
                in existing -> it.copy(status = Status.COMPLETED, error = null)
                else -> it.failed(R.string.oa_downloads_error_missingfile)
            }
        }
    }

    suspend fun retry() {
        if (!isLoaded) load() else write(R.string.oa_downloads_error_save)
        for (id in unsaved.keys.toList()) {
            val download = unsaved.remove(id) ?: continue
            change(id) { it.copy(status = Status.SAVING, error = null) }
            onActive(this)
            save(download, id)
        }
    }

    private suspend fun load() {
        val records = try {
            withContext(disk) {
                try {
                    folder.removeUnfinished()
                } catch (_: IOException) {
                    // The volume is away. What is left there goes at another launch, and the list is not on it.
                }
                read()
            }
        } catch (_: IOException) {
            listProblem = R.string.oa_downloads_error_load
            return
        }
        isLoaded = true
        listProblem = null
        shown.value += records.map {
            Download(
                it.id, it.fileName, it.sourceUrl, Status.COMPLETED, it.bytes, it.bytes, uri = Uri.parse(it.uri), isGenerated = it.isGenerated,
            )
        }
        refresh()
        // A file finished while the list was still read.
        if (shown.value.count { it.uri != null } > records.size) write(R.string.oa_downloads_error_save)
    }

    private fun read(): List<DownloadRecord> = try {
        Json.decodeFromString(list.readFully().decodeToString())
    } catch (_: FileNotFoundException) {
        emptyList()
    } catch (_: SerializationException) {
        // The files are in the public folder whatever happened to the list.
        emptyList()
    }

    private suspend fun write(message: Int) {
        if (!isLoaded) return
        val records = aside.values.reversed().fold(shown.value) { list, row -> list.with(row) }.filter { !it.isPrivate }.mapNotNull { entry ->
            entry.uri?.let {
                DownloadRecord(entry.id, entry.fileName, entry.sourceUrl, entry.receivedBytes, it.toString(), entry.isGenerated)
            }
        }
        val isWritten = withContext(disk) {
            try {
                val output = list.startWrite()
                try {
                    output.write(Json.encodeToString(records).encodeToByteArray())
                    list.finishWrite(output)
                } catch (error: IOException) {
                    list.failWrite(output)
                    throw error
                }
                true
            } catch (_: IOException) {
                false
            }
        }
        listProblem = if (isWritten) null else message
    }
}
