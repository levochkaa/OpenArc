package com.levochkaa.openarc.data.downloads

import android.content.Context
import android.net.Uri
import androidx.core.net.toUri
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.downloads.Download.Status
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownloads
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class DownloadsTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val engine = TestEngine()
    private val folder = TestFolder()
    private var starts = 0
    private var freeSpace = 1_000L
    private val window = DownloadQuestions { _, answer -> answer(true) }
    private var downloads = launch()

    private fun launch() = Downloads(
        context, engine, CoroutineScope(Dispatchers.Unconfined), folder, Dispatchers.Unconfined, { freeSpace }, { starts++ },
    ).apply { addWindow(window) }

    private val entry get() = downloads.entries.value.first()

    private val source get() = File(checkNotNull(engine.last.path))
    private val list get() = File(context.filesDir, "downloads.json")

    private fun finish(name: String = "report.pdf", isPrivate: Boolean = false): String {
        engine.start("https://example.com/$name", null, null, isPrivate)
        engine.complete()
        return entry.id
    }

    @Test
    fun `asks before anything is written`() {
        var ask: ((Boolean) -> Unit)? = null
        downloads.addWindow { download, answer ->
            assertEquals("report.pdf", download.fileName)
            ask = answer
        }
        downloads.start("https://example.com/report.pdf")
        assertTrue(downloads.entries.value.isEmpty())
        ask?.invoke(false)
        ask?.invoke(true)
        assertEquals(listOf(false), engine.answers)
        assertTrue(downloads.entries.value.isEmpty())
        assertEquals(0, starts)

        downloads.start("https://example.com/report.pdf")
        ask?.invoke(true)
        assertEquals(Status.DOWNLOADING, entry.status)
        assertEquals(1, starts)
    }

    @Test
    fun `a closed window's open question is answered with no`() {
        val answers = mutableListOf<(Boolean) -> Unit>()
        val closing = DownloadQuestions { _, answer -> answers += answer }
        downloads.addWindow(closing)
        downloads.start("https://example.com/report.pdf", isPrivate = true)
        downloads.start("https://example.com/second.pdf")
        assertTrue(engine.answers.isEmpty())
        downloads.removeWindow(closing)
        assertEquals(listOf(false, false), engine.answers)
        // Its buttons can still be pressed while it fades out.
        answers.forEach { it(true) }
        assertEquals(listOf(false, false), engine.answers)
        assertTrue(downloads.entries.value.isEmpty())
    }

    @Test
    fun `the question warns of an app and of what the engine warns about`() {
        val warned = mutableListOf<Boolean>()
        downloads.addWindow { download, answer -> warned += download.isDangerous; answer(false) }
        downloads.start("https://example.com/report.pdf")
        downloads.start("https://example.com/App.APK")
        downloads.start("https://example.com/tool.jar")
        assertEquals(listOf(false, true, true), warned)
    }

    @Test
    fun `the window left asks after another closes, and with none the answer is no`() {
        val asked = mutableListOf<String>()
        val first = DownloadQuestions { _, answer -> asked += "first"; answer(true) }
        val second = DownloadQuestions { _, answer -> asked += "second"; answer(true) }
        downloads.removeWindow(window)
        downloads.addWindow(first)
        downloads.addWindow(second)
        downloads.start("https://example.com/a.pdf")
        downloads.addWindow(first)
        downloads.start("https://example.com/b.pdf")
        downloads.removeWindow(first)
        downloads.start("https://example.com/c.pdf")
        assertEquals(listOf("second", "first", "second"), asked)
        downloads.removeWindow(second)
        downloads.start("https://example.com/d.pdf")
        assertEquals(listOf(true, true, true, false), engine.answers)
        assertEquals(3, downloads.entries.value.size)
    }

    @Test
    fun `the service starts once a paused transfer runs, whoever resumed it`() {
        downloads.start("https://example.com/report.pdf")
        engine.change { it.copy(receivedBytes = 40) }
        assertEquals(1, starts)
        downloads.pause(entry.id)
        engine.onResume = { assertEquals(1, starts) }
        downloads.resume(entry.id)
        assertEquals(2, starts)
        // The engine by itself, once the network is back.
        engine.change { it.copy(status = EngineDownload.Status.PAUSED) }
        engine.change { it.copy(status = EngineDownload.Status.RUNNING) }
        assertEquals(3, starts)
    }

    @Test
    fun `a transfer the full disk stopped says so and can go on`() {
        downloads.start("https://example.com/report.pdf")
        engine.change { it.copy(status = EngineDownload.Status.PAUSED, isOutOfSpace = true) }
        assertEquals(Status.PAUSED, entry.status)
        assertEquals(context.getString(R.string.oa_there_is_not_enough_free_space_on_this_device), DownloadService.progress(context, entry))
        downloads.resume(entry.id)
        assertEquals(Status.DOWNLOADING, entry.status)
        assertNull(entry.error)
    }

    @Test
    fun `knows a file that comes unencrypted`() {
        for ((url, isUnencrypted) in mapOf("http://a.com/f" to true, "https://a.com/f" to false, "http://localhost:80/f" to false, "blob:http://a" to false)) {
            assertEquals(url, isUnencrypted, Download("1", "f", url, Status.DOWNLOADING).isUnencrypted)
        }
    }

    @Test
    fun `a window coming back starts the service a background start was refused`() {
        downloads.addWindow(window)
        assertEquals(0, starts)
        downloads.start("https://example.com/report.pdf")
        downloads.addWindow(window)
        assertEquals(2, starts)
        downloads.pause(entry.id)
        downloads.addWindow(window)
        assertEquals(2, starts)
    }

    @Test
    fun `follows a transfer into the public folder`() {
        downloads.start("https://example.com/report.pdf")
        engine.change { it.copy(receivedBytes = 40) }
        assertEquals(0.4f, entry.progress)
        assertEquals("https://example.com/report.pdf", entry.sourceUrl)
        assertFalse(downloads.canRemove(entry.id))
        downloads.pause(entry.id)
        assertEquals(Status.PAUSED, entry.status)
        downloads.resume(entry.id)
        assertEquals(Status.DOWNLOADING, entry.status)
        engine.complete()
        assertEquals(Status.COMPLETED, entry.status)
        assertEquals("application/pdf", entry.mimeType)
        assertEquals(setOf(entry.uri), folder.files)
        assertFalse(File(checkNotNull(engine.last.path)).exists())
    }

    @Test
    fun `finished files come back after a restart and unfinished ones do not`() {
        val id = finish()
        downloads.start("https://example.com/second.zip")
        downloads = launch()
        assertEquals(listOf(id), downloads.entries.value.map { it.id })
        assertEquals("report.pdf", entry.fileName)
    }

    @Test
    fun `a file deleted elsewhere fails and comes back with the file`() = runBlocking {
        finish()
        val file = checkNotNull(entry.uri)
        folder.files -= file
        downloads.refresh()
        assertEquals(Status.FAILED, entry.status)
        assertEquals(setOf(entry.id), downloads.completedIds)
        folder.files += file
        downloads.refresh()
        assertEquals(Status.COMPLETED, entry.status)
        assertNull(entry.error)
    }

    @Test
    fun `no room, a lost connection and a refused file each say so`() {
        // Room for the 100 bytes, but not for their copy too.
        freeSpace = 199
        downloads.start("https://example.com/report.pdf")
        assertEquals(context.getString(R.string.oa_there_is_not_enough_free_space_on_this_device), entry.error)
        assertEquals(listOf(false), engine.answers)

        freeSpace = 200
        downloads.start("https://example.com/report.pdf")
        engine.change { it.copy(status = EngineDownload.Status.FAILED) }
        assertEquals(context.getString(R.string.oa_downloads_error_transfer), entry.error)

        folder.refuses = true
        downloads.start("https://example.com/report.pdf")
        engine.complete()
        assertEquals(context.getString(R.string.oa_downloads_error_destination), entry.error)
        assertTrue(downloads.canRemove(entry.id))
    }

    @Test
    fun `a file the folder refused waits for Retry`() = runBlocking {
        folder.refuses = true
        finish()
        assertEquals(Status.FAILED, entry.status)
        assertTrue(source.exists())
        assertEquals(R.string.oa_downloads_error_destination, downloads.error.value)
        downloads.retry()
        assertEquals(Status.FAILED, entry.status)
        assertTrue(source.exists())
        folder.refuses = false
        downloads.retry()
        assertEquals(Status.COMPLETED, entry.status)
        assertNull(entry.error)
        assertNull(downloads.error.value)
        assertFalse(source.exists())
        assertEquals(1, folder.files.size)

        // One that filled up meanwhile says so, and leaving the list takes the file along.
        folder.refuses = true
        val id = finish("second.pdf")
        assertTrue(downloads.remove(id, deletingFile = false))
        assertFalse(source.exists())
        assertNull(downloads.error.value)
        downloads.start("https://example.com/third.pdf")
        freeSpace = 3
        engine.complete()
        assertEquals(context.getString(R.string.oa_there_is_not_enough_free_space_on_this_device), entry.error)
    }

    @Test
    fun `the list loads while the volume is away`() {
        finish()
        folder.isAway = true
        downloads = launch()
        assertEquals("report.pdf", entry.fileName)
        assertNull(downloads.error.value)
    }

    @Test
    fun `a private page's file stays and its record does not`() = runBlocking {
        val regular = finish("first.pdf")
        finish("secret.pdf", isPrivate = true)
        assertTrue(entry.isPrivate)
        assertEquals(Status.COMPLETED, entry.status)
        finish("third.pdf")
        assertEquals(3, downloads.entries.value.size)
        assertFalse("secret" in list.readText())
        downloads = launch()
        assertEquals(listOf("third.pdf", "first.pdf"), downloads.entries.value.map { it.fileName })
        assertEquals(regular, downloads.entries.value.last().id)
        assertEquals(3, folder.files.size)
    }

    @Test
    fun `an older version's list still loads`() {
        val uri = "content://downloads/1".toUri()
        folder.files += uri
        list.writeText("""[{"id":"a","fileName":"old.pdf","sourceUrl":"https://example.com/old.pdf","bytes":7,"uri":"$uri"}]""")
        downloads = launch()
        assertEquals("old.pdf", entry.fileName)
        assertEquals(Status.COMPLETED, entry.status)
        assertFalse(entry.isPrivate)
        assertEquals("https://example.com/old.pdf", entry.linkUrl)
    }

    @Test
    fun `a file has its link and one the page made has none, also after a restart`() {
        val answers = mutableListOf<Boolean>()
        for (isGenerated in listOf(false, true)) {
            val file = File(context.cacheDir, "made$isGenerated").apply { writeText("content") }
            val asking = EngineDownload(
                "made$isGenerated", "https://example.com/page", "a.txt", null, 0, 7, EngineDownload.Status.ASKING, file.path,
                isGenerated = isGenerated,
            )
            engine.listener?.onAsk(asking) { answers += it }
            engine.listener?.onChanged(asking.copy(status = EngineDownload.Status.COMPLETED, receivedBytes = 7))
        }
        assertEquals(listOf(true, true), answers)
        val links = listOf(null, "https://example.com/page")
        assertEquals(links, downloads.entries.value.map { it.linkUrl })
        assertEquals("example.com", entry.host)
        downloads = launch()
        assertEquals(links, downloads.entries.value.map { it.linkUrl })
        assertNull(Download("1", "f", "about:blank", Status.DOWNLOADING).linkUrl)
    }

    @Test
    fun `removing from the list keeps the file and deleting does not`() = runBlocking {
        val first = finish("first.pdf")
        val second = finish("second.pdf")
        assertTrue(downloads.remove(first, deletingFile = false))
        assertEquals(2, folder.files.size)
        folder.refuses = true
        assertFalse(downloads.remove(second, deletingFile = true))
        assertEquals(R.string.oa_downloads_error_remove, downloads.error.value)
        folder.refuses = false
        assertTrue(downloads.remove(second, deletingFile = true))
        assertEquals(1, folder.files.size)
        assertNull(downloads.error.value)
        downloads = launch()
        assertTrue(downloads.entries.value.isEmpty())
    }

    @Test
    fun `a new name goes to the file and the list and stays after a restart`() = runBlocking {
        val id = finish("report.pdf")
        val uri = checkNotNull(entry.uri)
        assertTrue(downloads.rename(id, "Invoice"))
        assertEquals("Invoice.pdf", entry.fileName)
        assertEquals("Invoice.pdf", folder.names[uri])
        // Nothing typed leaves the name.
        assertTrue(downloads.rename(id, " "))
        // The folder numbers a name another file has.
        folder.given = "Page (1).html"
        assertTrue(downloads.rename(id, "Page.html"))
        assertEquals("Page (1).html", entry.fileName)
        assertEquals("text/html", entry.mimeType)
        folder.refuses = true
        assertFalse(downloads.rename(id, "Other"))
        assertEquals("Page (1).html", entry.fileName)
        assertNull(downloads.error.value)
        downloads = launch()
        assertEquals("Page (1).html", entry.fileName)
        assertEquals(uri, entry.uri)
    }

    @Test
    fun `only a finished file gets a new name, and a private one is not written down`() = runBlocking {
        val id = finish("report.pdf", isPrivate = true)
        assertTrue(downloads.rename(id, "Invoice"))
        assertEquals("Invoice.pdf", entry.fileName)
        assertFalse(list.exists() && "Invoice" in list.readText())
        downloads.start("https://example.com/second.pdf")
        assertFalse(downloads.rename(entry.id, "Other"))
        assertEquals("second.pdf", entry.fileName)
    }

    @Test
    fun `a file swiped away keeps its place, record and file until Undo is gone`() = runBlocking {
        finish("first.pdf")
        val second = finish("second.pdf")
        finish("third.pdf")
        fun names() = downloads.entries.value.map { it.fileName }
        fun records() = Regex("[a-z]+\\.pdf(?=\",\"sourceUrl)").findAll(list.readText()).map { it.value }.toList()
        assertTrue(downloads.setAside(second))
        assertEquals(listOf("third.pdf", "first.pdf"), names())
        // Written meanwhile, and what the app would read had it been killed.
        finish("fourth.pdf")
        assertEquals(4, folder.files.size)
        assertEquals(listOf("fourth.pdf", "third.pdf", "second.pdf", "first.pdf"), records())
        downloads.bringBack(second)
        assertEquals(listOf("fourth.pdf", "third.pdf", "second.pdf", "first.pdf"), names())

        // The system keeps the file: the row comes back and the list says so.
        downloads.setAside(second)
        folder.refuses = true
        downloads.deleteAside(second)
        assertEquals(listOf("fourth.pdf", "third.pdf", "second.pdf", "first.pdf"), names())
        assertEquals(R.string.oa_downloads_error_remove, downloads.error.value)

        folder.refuses = false
        downloads.setAside(second)
        downloads.deleteAside(second)
        downloads.bringBack(second)
        assertEquals(listOf("fourth.pdf", "third.pdf", "first.pdf"), names())
        assertEquals(3, folder.files.size)
        assertNull(downloads.error.value)
        assertEquals(names(), records())
        downloads.start("https://example.com/running.pdf")
        assertFalse(downloads.setAside(entry.id))
    }

    @Test
    fun `clearing keeps what finished after the question and what still runs`() = runBlocking {
        finish("first.pdf")
        val asked = downloads.completedIds
        val second = finish("second.pdf")
        downloads.start("https://example.com/third.zip")
        downloads.clear(asked)
        assertEquals(listOf("third.zip", "second.pdf"), downloads.entries.value.map { it.fileName })
        assertEquals(setOf(second), downloads.completedIds)
        assertEquals(2, folder.files.size)
    }

    @Test
    fun `the name's ending decides the type`() {
        assertEquals("application/pdf", mimeType("a.PDF", "text/html"))
        assertEquals("text/html", mimeType("page", "text/html"))
        assertEquals("application/octet-stream", mimeType("a.unknown1", "text/html"))
    }

    /** Transfers move when the test says so. */
    private inner class TestEngine : EngineDownloads {
        override var listener: EngineDownloads.Listener? = null
        val answers = mutableListOf<Boolean>()
        lateinit var last: EngineDownload
        var onResume = {}
        private var count = 0

        override fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean) {
            val id = "transfer${++count}"
            val file = File(context.cacheDir, id).apply { writeText("content") }
            val name = url.substringAfterLast('/')
            last = EngineDownload(
                id, url, name, null, 0, 100, EngineDownload.Status.ASKING, file.path, isPrivate = isPrivate,
                isDangerous = name.endsWith(".jar"),
            )
            listener?.onAsk(last) { accepted ->
                answers += accepted
                if (accepted) change { it.copy(status = EngineDownload.Status.RUNNING) }
            }
        }

        fun change(new: (EngineDownload) -> EngineDownload) {
            last = new(last)
            listener?.onChanged(last)
        }

        fun complete() = change { it.copy(status = EngineDownload.Status.COMPLETED, receivedBytes = 100) }

        override fun pause(id: String) = change { it.copy(status = EngineDownload.Status.PAUSED) }

        override fun resume(id: String) {
            onResume()
            change { it.copy(status = EngineDownload.Status.RUNNING) }
        }

        override fun cancel(id: String) = change { it.copy(status = EngineDownload.Status.CANCELLED) }
    }

    private class TestFolder : PublicFolder {
        var files = emptySet<Uri>()
        var refuses = false
        var isAway = false
        val names = mutableMapOf<Uri, String>()
        var given: String? = null
        private var count = 0

        override fun save(file: File, fileName: String, mimeType: String): PublicFolder.Saved {
            if (refuses) throw IOException("refused")
            val uri = "content://downloads/${++count}".toUri()
            files += uri
            return PublicFolder.Saved(uri, fileName, 100)
        }

        override fun exists(uri: Uri) = uri in files

        override fun delete(uri: Uri): Boolean {
            if (!refuses) files -= uri
            return !refuses
        }

        override fun rename(uri: Uri, fileName: String, mimeType: String): String? {
            if (refuses) return null
            return (given ?: fileName).also { names[uri] = it }
        }

        override fun removeUnfinished() {
            if (isAway) throw IOException("no volume")
        }
    }
}
