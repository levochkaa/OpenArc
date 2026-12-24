package com.levochkaa.openarc.data.updates

import android.content.Context
import androidx.core.content.edit
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.data.downloads.Download.Status
import com.levochkaa.openarc.data.downloads.DownloadService
import com.levochkaa.openarc.data.downloads.Transfers
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.OkHttpClient
import okhttp3.Request

/** Hands an APK to the system. */
interface ApkInstaller {
    enum class Outcome {
        /** The system asks the person now. Their answer comes as another outcome, or never. */
        ASKING,
        DECLINED,
        NO_SPACE,
        FAILED,
    }

    /** Takes the outcome of the last [install], on the main thread. A success ends the process instead. */
    var listener: ((Outcome) -> Unit)?

    /** The person let this app install others. */
    val isAllowed: Boolean

    /** Leads the person to where they can. */
    fun askToBeAllowed()

    /** Copies [apk], which takes a while, and has it installed. Not on the main thread. */
    @Throws(IOException::class)
    fun install(apk: File)
}

/**
 * Downloads the APK of a newer version and has the system install it, each at the person's word. [entries] has it as a
 * download: PAUSED was cut off by the end of the process and goes on from where it was, COMPLETED waits for the word to
 * install, SAVING installs. One per process, on the main thread.
 */
class UpdateInstall internal constructor(
    private val context: Context,
    private val scope: CoroutineScope,
    client: OkHttpClient,
    private val installer: ApkInstaller,
    private val folder: File = File(context.noBackupFilesDir, "update"),
    private val now: () -> Long = System::currentTimeMillis,
    private val freeSpace: () -> Long = { context.filesDir.usableSpace },
    private val onActive: (Transfers) -> Unit = { DownloadService.start(context, it) },
) : Transfers {
    // The whole file takes as long as it takes; only a silent server ends it.
    private val client = client.newBuilder().callTimeout(0, TimeUnit.SECONDS).readTimeout(30, TimeUnit.SECONDS).build()
    private val shown = MutableStateFlow<List<Download>>(emptyList())

    /** The one the person can have, or none. */
    override val entries: StateFlow<List<Download>> = shown.asStateFlow()

    private var update: AppUpdate? = null
    private var job: Job? = null

    /** The whole APK is on disk. */
    private var isReady = false

    private val preferences = context.getSharedPreferences("AppUpdate", Context.MODE_PRIVATE)

    /**
     * When the word to install was given while the person still had to allow it in the system's settings, or 0. Kept on
     * disk: Android 11 ends the process as they do.
     */
    private var askedToBeAllowed: Long
        get() = preferences.getLong(ASKED, 0)
        set(value) = preferences.edit(commit = true) { putLong(ASKED, value) }

    /** The system asks the person whether to install. */
    private var isAsking = false

    @Volatile
    private var call: Call? = null

    @Volatile
    private var received = 0L

    private val entry: Download? get() = shown.value.firstOrNull()

    init {
        installer.listener = ::installed
    }

    /** [new] is the newest version now, or there is none. What is on disk for others goes. */
    internal fun follow(new: AppUpdate?) {
        if (new?.build == update?.build && update != null || entry?.isActive == true) return
        update = new
        shown.value = emptyList()
        isReady = false
        after(job) {
            withContext(Dispatchers.IO) {
                folder.listFiles()?.filter { new == null || it != part(new) && it != apk(new) }?.forEach(File::delete)
                if (new == null) return@withContext
                isReady = apk(new).length() == new.bytes
                received = part(new).length()
            }
            if (new == null) return@after
            if (isReady) {
                show(new, Status.COMPLETED, new.bytes)
                goOnIfAllowed()
            } else if (received > 0) show(new, Status.PAUSED, received)
        }
    }

    /** A window came to the screen: the person is back from where the system took them. */
    internal fun appeared() {
        val update = update ?: return
        if (isAsking) {
            // They left its question without an answer.
            isAsking = false
            show(update, Status.COMPLETED, update.bytes)
        }
        goOnIfAllowed()
    }

    /** A word from long ago does not count: it would end the app out of nowhere. */
    private fun goOnIfAllowed() {
        val asked = askedToBeAllowed
        if (asked == 0L || !isReady) return
        askedToBeAllowed = 0
        if (now() - asked in 0..STILL_MEANT && installer.isAllowed) proceed()
    }

    /** The next step: downloads what [follow] was told of, installs what is there, and tries again what failed. */
    fun proceed() {
        val update = update ?: return
        if (entry?.isActive == true && !isAsking) return
        isAsking = false
        val isReady = isReady
        if (isReady && !installer.isAllowed) {
            askedToBeAllowed = now()
            return installer.askToBeAllowed()
        }
        show(update, if (isReady) Status.SAVING else Status.DOWNLOADING, if (isReady) update.bytes else received)
        onActive(this)
        after(job) { if (isReady) install(update) else download(update) }
    }

    override fun cancel(id: String) {
        val update = update ?: return
        if (entry?.status != Status.DOWNLOADING && entry?.status != Status.PAUSED) return
        shown.value = emptyList()
        val running = job
        job = scope.launch {
            call?.cancel()
            running?.cancelAndJoin()
            withContext(Dispatchers.IO) { part(update).delete() }
            received = 0
        }
    }

    /** One at a time: they share the files. */
    private fun after(previous: Job?, work: suspend () -> Unit) {
        job = scope.launch {
            previous?.join()
            work()
        }
    }

    private suspend fun download(update: AppUpdate) {
        val part = part(update)
        val needed = withContext(Dispatchers.IO) {
            folder.mkdirs()
            received = part.length()
            // The system's own copy of the APK, and what it unpacks from it, is there beside this one for a while.
            update.bytes - received + update.bytes * 2
        }
        if (needed > freeSpace()) return fail(update, R.string.oa_there_is_not_enough_free_space_on_this_device)
        try {
            coroutineScope {
                val progress = launch {
                    while (true) {
                        show(update, Status.DOWNLOADING, received)
                        delay(PROGRESS)
                    }
                }
                fetchAll(update, part)
                progress.cancel()
            }
            withContext(Dispatchers.IO) { if (!part.renameTo(apk(update))) throw IOException("rename") }
            isReady = true
            show(update, Status.COMPLETED, update.bytes)
        } catch (_: IOException) {
            currentCoroutineContext().ensureActive()
            fail(update, R.string.oa_downloads_error_transfer)
        }
    }

    /** Goes on after a broken connection until [RETRIES] in a row brought nothing. */
    private suspend fun fetchAll(update: AppUpdate, part: File) {
        var failures = 0
        while (true) {
            val before = received
            try {
                return withContext(Dispatchers.IO) { fetch(update, part) }
            } catch (error: IOException) {
                currentCoroutineContext().ensureActive()
                if (received > before) failures = 0
                if (++failures > RETRIES) throw error
                delay(1000L shl failures)
            }
        }
    }

    private suspend fun fetch(update: AppUpdate, part: File) {
        val context = currentCoroutineContext()
        val start = part.length()
        received = start
        if (start == update.bytes) return
        val request = Request.Builder().url(update.apk).header("User-Agent", "OpenArc").header("Accept-Encoding", "identity")
        if (start > 0) request.header("Range", "bytes=$start-")
        val call = client.newCall(request.build()).also { call = it }
        context.ensureActive()
        call.execute().use { response ->
            val goesOn = response.code == 206 && response.header("Content-Range")?.startsWith("bytes $start-") == true
            if (!goesOn && response.code != 200) {
                // Whatever is there, the server cannot add to it.
                if (start > 0 && response.code in setOf(206, 416)) part.delete()
                throw IOException("HTTP ${response.code}")
            }
            if (!goesOn) received = 0
            FileOutputStream(part, goesOn).use { output ->
                val input = response.body.byteStream()
                val buffer = ByteArray(1 shl 16)
                while (true) {
                    context.ensureActive()
                    val count = input.read(buffer)
                    if (count < 0) break
                    output.write(buffer, 0, count)
                    received += count
                    if (received > update.bytes) break
                }
                output.fd.sync()
            }
        }
        if (received == update.bytes) return
        if (received > update.bytes) part.delete()
        throw IOException("$received of ${update.bytes} bytes")
    }

    private suspend fun install(update: AppUpdate) {
        try {
            withContext(Dispatchers.IO) { installer.install(apk(update)) }
        } catch (_: IOException) {
            val isFull = freeSpace() < update.bytes
            fail(update, if (isFull) R.string.oa_there_is_not_enough_free_space_on_this_device else R.string.oa_browser_updates_failed_title)
        }
    }

    private fun installed(outcome: ApkInstaller.Outcome) {
        val update = update ?: return
        isAsking = outcome == ApkInstaller.Outcome.ASKING
        when (outcome) {
            // With a yes nothing comes any more: it installs.
            ApkInstaller.Outcome.ASKING -> {}
            ApkInstaller.Outcome.DECLINED -> show(update, Status.COMPLETED, update.bytes)
            ApkInstaller.Outcome.NO_SPACE -> fail(update, R.string.oa_there_is_not_enough_free_space_on_this_device)
            ApkInstaller.Outcome.FAILED -> {
                fail(update, R.string.oa_browser_updates_failed_title)
                // Only another copy of the file can do better.
                isReady = false
                after(job) { withContext(Dispatchers.IO) { apk(update).delete() } }
            }
        }
    }

    private fun fail(update: AppUpdate, message: Int) =
        show(update, Status.FAILED, received, context.getString(message))

    private fun show(update: AppUpdate, status: Status, received: Long, error: String? = null) {
        shown.value = listOf(Download(ID, "OpenArc ${update.version} (${update.build})", update.apk, status, received, update.bytes, error))
    }

    private fun part(update: AppUpdate) = File(folder, "${update.build}.part")

    private fun apk(update: AppUpdate) = File(folder, "${update.build}.apk")

    companion object {
        /** The [Download.id] of an update. */
        const val ID = "openarc.update"
        internal const val RETRIES = 5
        internal const val STILL_MEANT = 3 * 60 * 1000L
        private const val PROGRESS = 250L
        private const val ASKED = "askedToBeAllowed"
    }
}
