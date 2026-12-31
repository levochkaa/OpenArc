package com.levochkaa.openarc.data.downloads

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.sqlite.SQLiteDiskIOException
import android.net.Uri
import android.provider.MediaStore
import androidx.core.net.toUri
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.io.IOException
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.shadows.ShadowContentResolver

/** The media store while its volume is away, which it says with either exception. */
@RunWith(RobolectricTestRunner::class)
class PublicFolderTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val file = "content://${MediaStore.AUTHORITY}/external_primary/downloads/1".toUri()

    @Test
    fun `an absent volume is a failure of the disk, not of the app`() {
        for (error in listOf(IllegalArgumentException("Volume not found"), IllegalStateException("Volume not found"))) {
            ShadowContentResolver.registerProviderInternal(MediaStore.AUTHORITY, Absent(error).apply {
                attachInfo(this@PublicFolderTest.context, ProviderInfo().apply { authority = MediaStore.AUTHORITY })
            })
            val folder = SystemDownloadsFolder(context)
            assertThrows(IOException::class.java) { folder.removeUnfinished() }
            assertThrows(IOException::class.java) { folder.save(File(context.cacheDir, "a"), "a.pdf", "application/pdf") }
            assertFalse(folder.delete(file))
            assertFalse(folder.exists(file))
            assertNull(folder.rename(file, "b.pdf", "application/pdf"))
        }
    }

    @Test
    fun `on a full disk Android 10 cannot say whether a file is there`() {
        ShadowContentResolver.registerProviderInternal(MediaStore.AUTHORITY, Absent(SQLiteDiskIOException("disk I/O error")).apply {
            attachInfo(this@PublicFolderTest.context, ProviderInfo().apply { authority = MediaStore.AUTHORITY })
        })
        val folder = SystemDownloadsFolder(context)
        assertThrows(IOException::class.java) { folder.removeUnfinished() }
        assertThrows(IOException::class.java) { folder.save(File(context.cacheDir, "a"), "a.pdf", "application/pdf") }
        assertFalse(folder.delete(file))
        assertTrue(folder.exists(file))
    }

    private class Absent(private val error: RuntimeException) : ContentProvider() {
        override fun onCreate() = true

        override fun query(uri: Uri, columns: Array<String>?, where: String?, values: Array<String>?, order: String?): Cursor? = throw error

        override fun getType(uri: Uri): String? = null

        override fun insert(uri: Uri, values: ContentValues?): Uri? = throw error

        override fun delete(uri: Uri, where: String?, values: Array<String>?): Int = throw error

        override fun update(uri: Uri, values: ContentValues?, where: String?, arguments: Array<String>?): Int = throw error

        override fun openFile(uri: Uri, mode: String) = throw error
    }
}
