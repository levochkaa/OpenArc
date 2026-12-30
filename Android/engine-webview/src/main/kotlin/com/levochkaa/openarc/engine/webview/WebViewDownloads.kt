package com.levochkaa.openarc.engine.webview

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Base64
import android.webkit.MimeTypeMap
import androidx.webkit.URLUtilCompat
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownload.Status
import com.levochkaa.openarc.engine.EngineDownloads
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.MalformedURLException
import java.net.URL
import java.net.URLDecoder
import java.util.UUID
import java.util.concurrent.CompletableFuture
import java.util.concurrent.Executors
import uniffi.openarc_core.coreMobileDownloadSafeFilename

/** A file name from what the server and the address say. */
internal fun fileName(url: String, disposition: String?, mimeType: String?): String =
    coreMobileDownloadSafeFilename(URLUtilCompat.guessFileName(url, disposition, mimeType))

/** What [target] may know of the [page] it is downloaded from, as Chromium sends it: another site gets the origin alone. */
internal fun referer(page: String, target: URL): String? {
    if (!page.startsWith("http://") && !page.startsWith("https://")) return null
    val source = try {
        URL(page)
    } catch (_: MalformedURLException) {
        return null
    }
    fun URL.origin() = Triple(protocol, host.lowercase(), if (port == -1) defaultPort else port)
    return when {
        source.origin() == target.origin() -> page.substringBefore('#')
        source.protocol == "https" && target.protocol != "https" -> null
        else -> "${source.protocol}://${source.host}${if (source.port == -1) "" else ":${source.port}"}/"
    }
}

/**
 * Transfers over HttpURLConnection, one thread each, into the app's cache. They end with the process.
 * [headers] gives the cookies and user agent the page would send.
 */
internal class WebViewDownloads(
    context: Context,
    private val headers: (url: String, isPrivate: Boolean) -> Map<String, String>,
) : EngineDownloads {
    /** Its fields change on its own thread; [download] is replaced only on the main one. */
    private class Transfer(
        val source: String,
        val referrer: String?,
        val suggestedName: String?,
        val isPrivate: Boolean,
        @Volatile var download: EngineDownload,
    ) {
        val answer = CompletableFuture<Boolean>()

        /** Set to end the transfer's thread. */
        @Volatile var stop: Status? = null
        @Volatile var connection: HttpURLConnection? = null
        var file: File? = null
        var validator: String? = null
    }

    override var listener: EngineDownloads.Listener? = null

    /** Empty at first: what an earlier launch did not finish goes. */
    private val folder by lazy { File(context.cacheDir, "engine-downloads").apply { deleteRecursively() } }
    private val main = Handler(Looper.getMainLooper())
    private val threads = Executors.newCachedThreadPool()
    private val transfers = HashMap<String, Transfer>()

    init {
        threads.execute { folder }
    }

    override fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean) {
        val id = UUID.randomUUID().toString()
        // A data address is the file itself: too long to keep.
        val isGenerated = url.startsWith("data:")
        val shownUrl = if (isGenerated) referrer.orEmpty() else url
        val download = EngineDownload(
            id, shownUrl, suggestedName.orEmpty(), null, 0, null, Status.ASKING, null, isPrivate = isPrivate, isGenerated = isGenerated,
        )
        val transfer = Transfer(url, referrer, suggestedName, isPrivate, download)
        transfers[id] = transfer
        threads.execute { run(transfer) }
    }

    override fun pause(id: String) = stop(id, Status.PAUSED)

    override fun cancel(id: String) = stop(id, Status.CANCELLED)

    override fun resume(id: String) {
        val transfer = transfers[id]?.takeIf { it.download.status in setOf(Status.PAUSED, Status.FAILED) } ?: return
        transfer.stop = null
        publish(transfer) { copy(status = Status.RUNNING, error = null) }
        threads.execute { run(transfer) }
    }

    private fun stop(id: String, status: Status) {
        val transfer = transfers[id] ?: return
        val isRunning = transfer.download.status == Status.RUNNING
        if (transfer.download.status == Status.COMPLETED || status == Status.PAUSED && !isRunning) return
        transfer.stop = status
        transfer.answer.complete(false)
        publish(transfer) { copy(status = status) }
        threads.execute {
            transfer.connection?.disconnect()
            if (status == Status.CANCELLED) transfer.file?.parentFile?.deleteRecursively()
        }
        if (status == Status.CANCELLED) transfers.remove(id)
    }

    private fun run(transfer: Transfer) {
        try {
            if (transfer.source.startsWith("data:")) receiveData(transfer) else receive(transfer)
        } catch (error: IOException) {
            fail(transfer, error.message)
        } catch (error: IllegalArgumentException) {
            fail(transfer, error.message)
        }
    }

    private fun fail(transfer: Transfer, message: String?) = main.post {
        // Stopping closes the connection, which reads as an error here.
        if (transfer.stop == null) publish(transfer) { copy(status = Status.FAILED, error = message) }
    }

    private fun receive(transfer: Transfer) {
        val received = transfer.file?.length() ?: 0
        val connection = open(transfer, received)
        transfer.connection = connection
        connection.inputStream.use { input ->
            val isRest = connection.responseCode == HttpURLConnection.HTTP_PARTIAL
            if (transfer.file == null) {
                transfer.validator = connection.getHeaderField("ETag") ?: connection.getHeaderField("Last-Modified")
                val type = connection.contentType?.substringBefore(';')?.trim()
                val name = transfer.suggestedName
                    ?: fileName(connection.url.toString(), connection.getHeaderField("Content-Disposition"), type)
                if (!ask(transfer, name, type, connection.contentLengthLong.takeIf { it >= 0 })) return
            }
            write(transfer, input, if (isRest) received else 0)
        }
    }

    private fun receiveData(transfer: Transfer) {
        val header = transfer.source.substring(5).substringBefore(',')
        val payload = transfer.source.substringAfter(',')
        val type = header.substringBefore(';').ifEmpty { "text/plain" }
        val bytes =
            if (header.endsWith(";base64")) Base64.decode(URLDecoder.decode(payload.replace("+", "%2B"), "UTF-8"), Base64.DEFAULT)
            else URLDecoder.decode(payload.replace("+", "%2B"), "UTF-8").toByteArray()
        val ending = MimeTypeMap.getSingleton().getExtensionFromMimeType(type)
        val name = transfer.suggestedName ?: listOfNotNull("download", ending).joinToString(".")
        if (transfer.file != null || ask(transfer, name, type, bytes.size.toLong())) write(transfer, bytes.inputStream(), 0)
    }

    /** Follows redirects itself: HttpURLConnection stops where the scheme changes. */
    private fun open(transfer: Transfer, received: Long): HttpURLConnection {
        var url = URL(transfer.source)
        repeat(MAX_REDIRECTS) {
            val connection = url.openConnection() as? HttpURLConnection ?: throw IOException("Not a web address")
            connection.instanceFollowRedirects = false
            connection.connectTimeout = TIMEOUT_MILLIS
            connection.readTimeout = TIMEOUT_MILLIS
            headers(url.toString(), transfer.isPrivate).forEach(connection::setRequestProperty)
            transfer.referrer?.let { referer(it, url) }?.let { connection.setRequestProperty("Referer", it) }
            // Unpacked by the stream, a compressed file would not match its length.
            connection.setRequestProperty("Accept-Encoding", "identity")
            if (received > 0) {
                connection.setRequestProperty("Range", "bytes=$received-")
                transfer.validator?.let { connection.setRequestProperty("If-Range", it) }
            }
            when (val code = connection.responseCode) {
                in 200..299 -> return connection
                in 300..399 -> url = URL(url, connection.getHeaderField("Location") ?: throw IOException("HTTP $code"))
                else -> throw IOException("HTTP $code")
            }
            connection.disconnect()
        }
        throw IOException("Too many redirects")
    }

    /** Holds the transfer's thread, its connection open, until the browser answers. */
    private fun ask(transfer: Transfer, name: String, type: String?, total: Long?): Boolean {
        main.post {
            if (transfer.stop != null) return@post
            transfer.download = transfer.download.copy(fileName = name, mimeType = type, totalBytes = total)
            listener?.onAsk(transfer.download) { transfer.answer.complete(it) } ?: transfer.answer.complete(false)
        }
        val isAllowed = transfer.answer.get()
        if (!isAllowed) {
            main.post { if (transfer.stop == null) cancel(transfer.download.id) }
            return false
        }
        val file = File(File(folder, transfer.download.id).apply { mkdirs() }, name)
        transfer.file = file
        main.post { publish(transfer) { copy(status = Status.RUNNING, path = file.path) } }
        return true
    }

    private fun write(transfer: Transfer, input: InputStream, offset: Long) {
        val file = checkNotNull(transfer.file)
        var received = offset
        var lastReport = 0L
        FileOutputStream(file, offset > 0).use { output ->
            val buffer = ByteArray(1 shl 16)
            while (transfer.stop == null) {
                val count = input.read(buffer)
                if (count < 0) break
                output.write(buffer, 0, count)
                received += count
                val now = SystemClock.elapsedRealtime()
                if (now - lastReport < REPORT_MILLIS) continue
                lastReport = now
                val soFar = received
                main.post { if (transfer.stop == null) publish(transfer) { copy(receivedBytes = soFar) } }
            }
        }
        val total = transfer.download.totalBytes
        if (transfer.stop == null && total != null && received < total) throw IOException("The connection was lost")
        main.post {
            if (transfer.stop == null) publish(transfer) { copy(status = Status.COMPLETED, receivedBytes = received) }
        }
    }

    private fun publish(transfer: Transfer, change: EngineDownload.() -> EngineDownload) {
        transfer.download = transfer.download.change()
        listener?.onChanged(transfer.download)
    }

    private companion object {
        const val MAX_REDIRECTS = 10
        const val TIMEOUT_MILLIS = 30_000
        const val REPORT_MILLIS = 200L
    }
}
