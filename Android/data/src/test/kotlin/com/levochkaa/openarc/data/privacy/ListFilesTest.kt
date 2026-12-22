package com.levochkaa.openarc.data.privacy

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.io.IOException
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class ListFilesTest {
    private val server = MockWebServer()
    private lateinit var files: ListFiles

    @Before
    fun start() {
        server.start()
        files = files(server)
    }

    @After
    fun stop() = server.close()

    @Test
    fun `a download replaces the app's copy and the next check asks only for changes`() {
        val shipped = checkNotNull(files.current(MainList.EASY_LIST))
        assertTrue(File(shipped.path).length() > 1_000_000)
        server.enqueue(MockResponse.Builder().addHeader("ETag", "\"one\"").addHeader("Last-Modified", "Mon").body(LIST).build())
        assertTrue(files.update(MainList.EASY_LIST, NOW, force = false))

        val downloaded = checkNotNull(files.current(MainList.EASY_LIST))
        assertEquals(LIST, File(downloaded.path).readText())
        assertNotEquals(shipped.version, downloaded.version)
        assertFalse(File(shipped.path).exists())
        assertNull(server.takeRequest().headers["If-None-Match"])

        server.enqueue(MockResponse.Builder().code(304).build())
        assertFalse(files.update(MainList.EASY_LIST, NOW + ListMetadata.PERIOD, force = false))
        assertEquals("\"one\"", server.takeRequest().headers["If-None-Match"])
        assertEquals(ListMetadata("\"one\"", "Mon", NOW + ListMetadata.PERIOD, NOW), files.metadata(MainList.EASY_LIST))
    }

    @Test
    fun `a list is due after four days, or when the clock went back`() {
        assertTrue(ListMetadata().isDue(NOW))
        val checked = ListMetadata(checkedAt = NOW)
        assertFalse(checked.isDue(NOW + ListMetadata.PERIOD - 1))
        assertTrue(checked.isDue(NOW + ListMetadata.PERIOD))
        assertTrue(checked.isDue(NOW - 1))
    }

    @Test
    fun `a check before its time stays off the network unless forced`() {
        server.enqueue(MockResponse.Builder().body(LIST).build())
        files.update(MainList.EASY_PRIVACY, NOW, force = false)
        assertFalse(files.update(MainList.EASY_PRIVACY, NOW + 1, force = false))
        assertEquals(1, server.requestCount)
        server.enqueue(MockResponse.Builder().body(LIST + "||new.example^\n").build())
        assertTrue(files.update(MainList.EASY_PRIVACY, NOW + 1, force = true))
    }

    @Test
    fun `an error or a page of something else keeps the last list and stays due`() {
        server.enqueue(MockResponse.Builder().body(LIST).build())
        files.update(MainList.COOKIE_LIST, NOW, force = false)
        server.enqueue(MockResponse.Builder().code(503).build())
        server.enqueue(MockResponse.Builder().body("<html>" + " ".repeat(20_000)).build())
        repeat(2) { assertFalse(files.update(MainList.COOKIE_LIST, NOW + ListMetadata.PERIOD, force = false)) }
        assertEquals(LIST, File(checkNotNull(files.current(MainList.COOKIE_LIST)).path).readText())
        assertTrue(files.metadata(MainList.COOKIE_LIST).isDue(NOW + ListMetadata.PERIOD))
    }

    @Test
    fun `an extra list has no copy until it downloads`() {
        assertNull(files.current(ExtraList.GAMBLING))
        server.enqueue(MockResponse.Builder().body("<html>" + " ".repeat(2000)).build())
        assertThrows(IOException::class.java) { files.download(ExtraList.GAMBLING) }
        assertFalse(files.has(ExtraList.GAMBLING))
        server.enqueue(MockResponse.Builder().body(HOSTS).build())
        files.download(ExtraList.GAMBLING)
        assertEquals("||bet.example^", File(checkNotNull(files.current(ExtraList.GAMBLING)).path).readText())
    }

    companion object {
        const val NOW = 1_800_000_000_000L
        val LIST = "[Adblock Plus 2.0]\n" + "||ads.example^\n".repeat(1000)
        val HOSTS = "# hosts\n0.0.0.0 bet.example\n" + "#".repeat(1100)

        internal fun files(server: MockWebServer) = ListFiles(
            ApplicationProvider.getApplicationContext<Context>(), OkHttpClient(),
            mainUrl = { server.url("/${it.fileName}").toString() }, extraUrl = { server.url("/${it.key}").toString() },
        )
    }
}
