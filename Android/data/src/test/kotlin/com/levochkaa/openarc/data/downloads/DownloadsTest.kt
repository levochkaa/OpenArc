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
    private var downloads = launch()

    private fun launch(freeSpace: Long = 1_000) = Downloads(
        context, engine, CoroutineScope(Dispatchers.Unconfined), folder, Dispatchers.Unconfined, { freeSpace }, { starts++ },
    )

    private val entry get() = downloads.entries.value.first()

    private fun finish(name: String = "report.pdf"): String {
        engine.start("https://example.com/$name", null, null, false)
        engine.complete()
        return entry.id
    }

    @Test
    fun `asks before anything is written`() {
        var ask: ((Boolean) -> Unit)? = null
        downloads.confirmation = { download, answer ->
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
        downloads = launch(freeSpace = 10)
        downloads.start("https://example.com/report.pdf")
        assertEquals(context.getString(R.string.oa_there_is_not_enough_free_space_on_this_device), entry.error)
        assertEquals(listOf(false), engine.answers)

        downloads = launch()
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
        private var count = 0

        override fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean) {
            val id = "transfer${++count}"
            val file = File(context.cacheDir, id).apply { writeText("content") }
            last = EngineDownload(id, url, url.substringAfterLast('/'), null, 0, 100, EngineDownload.Status.ASKING, file.path)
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

        override fun resume(id: String) = change { it.copy(status = EngineDownload.Status.RUNNING) }

        override fun cancel(id: String) = change { it.copy(status = EngineDownload.Status.CANCELLED) }
    }

    private class TestFolder : PublicFolder {
        var files = emptySet<Uri>()
        var refuses = false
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

        override fun removeUnfinished() {}
    }
}
