package com.levochkaa.openarc.ui.switcher

import android.content.Context
import androidx.core.graphics.createBitmap
import androidx.test.core.app.ApplicationProvider
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class ThumbnailsTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val folder = File(context.cacheDir, "TabThumbnails")

    private fun TestScope.thumbnails(limit: Long = 1L shl 20) =
        StandardTestDispatcher(testScheduler).let { Thumbnails(context, CoroutineScope(it), it, limit) }

    private fun files() = folder.list()?.toList().orEmpty()

    @Test
    fun `a private tab's picture never reaches the disk`() = runTest {
        val thumbnails = thumbnails()
        thumbnails.store("private", createBitmap(20, 40), persists = false)
        testScheduler.advanceUntilIdle()
        assertNotNull(thumbnails.image("private"))
        assertTrue(files().isEmpty())
    }

    @Test
    fun `a picture survives a relaunch and goes with its tab`() = runTest {
        thumbnails().store("tab", createBitmap(20, 40), persists = true)
        testScheduler.advanceUntilIdle()
        val relaunched = thumbnails()
        assertNull(relaunched.image("tab"))
        testScheduler.advanceUntilIdle()
        assertEquals(20, relaunched.image("tab")?.width)
        relaunched.remove("tab")
        testScheduler.advanceUntilIdle()
        assertNull(relaunched.image("tab"))
        assertTrue(files().isEmpty())
    }

    @Test
    fun `a whole picture is kept small, unless its tab has closed or has a newer one`() = runTest {
        val thumbnails = thumbnails()
        for (id in listOf("tab", "closed", "newer")) thumbnails.keep(id, createBitmap(100, 200), width = 50, persists = true)
        thumbnails.remove("closed")
        thumbnails.store("newer", createBitmap(20, 40), persists = true)
        testScheduler.advanceUntilIdle()
        assertEquals(50 to 100, thumbnails.image("tab")?.run { width to height })
        assertNull(thumbnails.image("closed"))
        assertEquals(20, thumbnails.image("newer")?.width)
    }

    @Test
    fun `whether the bar was dark over a tab survives a relaunch, but not a private tab's`() = runTest {
        val thumbnails = thumbnails()
        thumbnails.keepBarTone("tab", isDark = true, persists = true)
        thumbnails.keepBarTone("gone", isDark = true, persists = true)
        thumbnails.keepBarTone("private", isDark = true, persists = false)
        assertEquals(true, thumbnails.wasBarDark("private"))
        val relaunched = thumbnails()
        assertEquals(true, relaunched.wasBarDark("tab"))
        assertNull(relaunched.wasBarDark("private"))
        relaunched.keepOnly(setOf("tab"))
        assertNull(relaunched.wasBarDark("gone"))
        relaunched.remove("tab")
        assertNull(relaunched.wasBarDark("tab"))
    }

    @Test
    fun `a tab closed while its picture is written leaves no file`() = runTest {
        val thumbnails = thumbnails()
        thumbnails.store("tab", createBitmap(20, 40), persists = true)
        thumbnails.remove("tab")
        testScheduler.advanceUntilIdle()
        assertTrue(files().isEmpty())
    }

    @Test
    fun `the oldest pictures go when the folder is full`() = runTest {
        folder.mkdirs()
        for (index in 1..3) File(folder, "$index.jpg").run {
            writeBytes(ByteArray(1000))
            setLastModified(index * 10_000L)
        }
        thumbnails(limit = 2900).store("new", createBitmap(2, 2), persists = true)
        testScheduler.advanceUntilIdle()
        assertTrue("1.jpg" !in files())
        assertTrue("new.jpg" in files())
    }

    @Test
    fun `pictures are read at the cards' size and all the cards on screen fit`() = runTest {
        val thumbnails = thumbnails(limit = 1L shl 30)
        val ids = (1..30).map { "tab$it" }
        for (id in ids) thumbnails.store(id, createBitmap(1000, 2000), persists = true)
        // Not one is lost before it is written.
        assertTrue(ids.all { thumbnails.image(it) != null })
        testScheduler.advanceUntilIdle()
        val relaunched = thumbnails(limit = 1L shl 30)
        relaunched.fit(30, 500, 1000)
        repeat(2) {
            ids.forEach(relaunched::image)
            testScheduler.advanceUntilIdle()
        }
        assertEquals(List(30) { 500 }, ids.map { relaunched.image(it)?.width })
    }

    @Test
    fun `pictures go with their tabs, those of the archive stay`() = runTest {
        thumbnails().run { for (id in listOf("open", "closed", "archived", "gone")) store(id, createBitmap(2, 2), persists = true) }
        testScheduler.advanceUntilIdle()
        val relaunched = thumbnails()
        relaunched.keepOnly(setOf("open", "closed", "archived"))
        testScheduler.advanceUntilIdle()
        assertEquals(setOf("open.jpg", "closed.jpg", "archived.jpg"), files().toSet())
        relaunched.move("archived", "entry", persists = true)
        relaunched.forget(listOf("closed", "archived"))
        testScheduler.advanceUntilIdle()
        assertEquals(setOf("open.jpg", "entry.jpg"), files().toSet())
    }

    @Test
    fun `clearing leaves nothing, not even what is being written`() = runTest {
        val thumbnails = thumbnails()
        thumbnails.store("old", createBitmap(2, 2), persists = true)
        testScheduler.advanceUntilIdle()
        thumbnails.store("new", createBitmap(2, 2), persists = true)
        thumbnails.clear()
        testScheduler.advanceUntilIdle()
        assertTrue(files().isEmpty())
        assertNull(thumbnails.image("old"))
        assertNull(thumbnails.image("new"))
    }

    @Test
    fun `every picture comes back after memory is taken`() = runTest {
        val thumbnails = thumbnails()
        thumbnails.store("tab", createBitmap(2, 2), persists = true)
        thumbnails.store("private", createBitmap(2, 2), persists = false)
        testScheduler.advanceUntilIdle()
        thumbnails.trimMemory(isAlmostOut = true)
        assertNull(thumbnails.image("tab"))
        assertNull(thumbnails.image("private"))
        testScheduler.advanceUntilIdle()
        assertNotNull(thumbnails.image("tab"))
        assertNotNull(thumbnails.image("private"))
        assertEquals(listOf("tab.jpg"), files())
        thumbnails.trimMemory(isAlmostOut = true)
        thumbnails.move("private", "again", persists = false)
        thumbnails.image("again")
        testScheduler.advanceUntilIdle()
        assertNotNull(thumbnails.image("again"))
        thumbnails.remove("again")
        thumbnails.image("again")
        testScheduler.advanceUntilIdle()
        assertNull(thumbnails.image("again"))
    }
}
