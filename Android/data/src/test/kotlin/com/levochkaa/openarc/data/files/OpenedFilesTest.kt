package com.levochkaa.openarc.data.files

import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class OpenedFilesTest {
    /** Another app with files of any name. */
    class OtherApp : ContentProvider() {
        override fun onCreate() = true
        override fun getType(uri: Uri) = uri.getQueryParameter("type")
        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
            if (uri.lastPathSegment == "refused") throw SecurityException("no longer allowed")
            return ParcelFileDescriptor.open(files.getValue(uri.lastPathSegment.orEmpty()), ParcelFileDescriptor.MODE_READ_ONLY)
        }

        override fun query(uri: Uri, columns: Array<String>?, selection: String?, arguments: Array<String>?, order: String?): Cursor =
            MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME)).apply { addRow(arrayOf(uri.lastPathSegment)) }

        override fun insert(uri: Uri, values: ContentValues?) = null
        override fun update(uri: Uri, values: ContentValues?, selection: String?, arguments: Array<String>?) = 0
        override fun delete(uri: Uri, selection: String?, arguments: Array<String>?) = 0

        companion object {
            val files = HashMap<String, File>()
        }
    }

    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val files = OpenedFiles(context)
    private val provider = context.contentResolver

    @Before
    fun install() {
        Robolectric.buildContentProvider(OtherApp::class.java).create(ProviderInfo().apply {
            authority = OTHER
            packageName = "com.other"
        })
    }

    private fun take(name: String, bytes: ByteArray, type: String? = null): String {
        val file = File(context.cacheDir, UUID.randomUUID().toString()).apply { writeBytes(bytes) }
        OtherApp.files[name] = file
        return runBlocking { files.take(Uri.Builder().scheme("content").authority(OTHER).appendPath(name).build(), type) }
    }

    private fun read(address: String) = provider.openInputStream(Uri.parse(address))!!.use { it.readBytes() }

    @Test
    fun `a file becomes a copy under an address with its name and type`() {
        val address = take("My page #1.html", "<p>a".toByteArray(), "text/html")
        assertTrue(OpenedFiles.isFile(address))
        assertEquals("My page #1.html", OpenedFiles.name(address))
        assertEquals("text/html", provider.getType(Uri.parse(address)))
        OtherApp.files.getValue("My page #1.html").delete()
        assertArrayEquals("<p>a".toByteArray(), read(address))
        provider.query(Uri.parse(address), null, null, null, null)!!.use {
            assertTrue(it.moveToFirst())
            assertEquals("My page #1.html", it.getString(0))
            assertEquals(4L, it.getLong(1))
        }
    }

    @Test
    fun `the declared type counts where the name tells none`() {
        assertEquals("report.pdf", OpenedFiles.name(take("report", byteArrayOf(1), "application/pdf")))
        assertEquals("image/png", provider.getType(Uri.parse(take("photo", byteArrayOf(1), "image/png"))))
        val log = take("server.log", "ok".toByteArray(), "text/plain; charset=utf-8")
        assertEquals("server.log", OpenedFiles.name(log))
        assertEquals("text/plain", provider.getType(Uri.parse(log)))
        assertThrows(IOException::class.java) { take("a.zip", byteArrayOf(1), "application/zip") }
        assertThrows(IOException::class.java) { take("photo.heic", byteArrayOf(1), "image/heic") }
    }

    @Test
    fun `only a text in UTF-8 that nothing marks gets a mark`() {
        val mark = byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte())
        val russian = "Привет".toByteArray()
        assertArrayEquals(mark + russian, read(take("a.txt", russian)))
        assertArrayEquals(mark + russian, read(take("b.txt", mark + russian)))
        assertArrayEquals("plain".toByteArray(), read(take("c.txt", "plain".toByteArray())))
        val old = "Привет".toByteArray(charset("windows-1251"))
        assertArrayEquals(old, read(take("d.txt", old)))
        // A letter of two bytes on the edge of the buffer.
        val long = ("a" + "я".repeat(100_000)).toByteArray()
        assertArrayEquals(mark + long, read(take("e.html", long)))
        assertArrayEquals(long.copyOf(long.size - 1), read(take("f.html", long.copyOf(long.size - 1))))
        assertArrayEquals(russian, read(take("g.pdf", russian)))
    }

    @Test
    fun `the browser's own files, a refusal and a missing file are no files to open`() {
        val own = Uri.parse(take("a.txt", "a".toByteArray()))
        for (uri in listOf(own, Uri.parse("file:///etc/hosts"), Uri.parse("content://$OTHER/refused"), Uri.parse("content://nobody/a.txt"))) {
            assertThrows(IOException::class.java) { runBlocking { files.take(uri, "text/plain") } }
        }
        assertEquals("nothing half made stays", 1, OpenedFiles.folder(context).list()!!.size)
    }

    @Test
    fun `an address leads to nothing but a copy`() {
        val address = Uri.parse(take("a.txt", "a".toByteArray()))
        val id = address.pathSegments[0]
        File(context.noBackupFilesDir, "secret").writeText("secret")
        for (path in listOf("$id/..%2F..%2Fsecret", "$id/..", "../secret", id, "$id/a.txt/b", "${UUID.randomUUID()}/a.txt")) {
            val uri = Uri.parse("content://${address.authority}/$path")
            assertThrows(path, FileNotFoundException::class.java) { provider.openInputStream(uri) }
            assertNull(path, provider.getType(uri))
        }
        assertThrows(FileNotFoundException::class.java) { provider.openOutputStream(address) }
        for (url in listOf("content://media/external/downloads/1", "content://com.levochkaa.openarc.files/a/b.txt", "https://a.com/$id/a.txt")) {
            assertFalse(url, OpenedFiles.isFile(url))
        }
    }

    @Test
    fun `copies of earlier launches go once no tab has them`() {
        val kept = take("kept.txt", "a".toByteArray())
        val gone = take("gone.txt", "a".toByteArray())
        val new = take("new.txt", "a".toByteArray())
        val folder = OpenedFiles.folder(context)
        for (address in listOf(kept, gone)) File(folder, OpenedFiles.id(address)!!).setLastModified(1_000_000)
        runBlocking { files.keepOnly(setOf(OpenedFiles.id(kept)!!)) }
        assertEquals(setOf(kept, new).map(OpenedFiles::id).toSet(), folder.list()!!.toSet())
    }

    private companion object {
        const val OTHER = "com.other.files"
    }
}
