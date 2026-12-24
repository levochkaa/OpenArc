package com.levochkaa.openarc.data.updates

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.data.downloads.Download.Status
import com.levochkaa.openarc.data.updates.ApkInstaller.Outcome
import com.levochkaa.openarc.data.updates.UpdateInstall.Companion.RETRIES
import com.levochkaa.openarc.data.updates.UpdateInstall.Companion.STILL_MEANT
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.job
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.SocketEffect
import okhttp3.OkHttpClient
import okio.Buffer
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class UpdateInstallTest {
    @get:Rule
    val files = TemporaryFolder()

    private val server = MockWebServer()
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val clock = TestCoroutineScheduler()
    private val scope = CoroutineScope(StandardTestDispatcher(clock) + Job())
    private val apk = ByteArray(300_000) { (it * 7).toByte() }
    private var space = Long.MAX_VALUE
    private var time = 1_800_000_000_000
    private val installer = Installer()

    private val folder get() = File(files.root, "update")
    private val part get() = File(folder, "50.part")
    private val file get() = File(folder, "50.apk")

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private class Installer : ApkInstaller {
        override var listener: ((Outcome) -> Unit)? = null
        var error: IOException? = null
        val installed = mutableListOf<ByteArray>()
        override var isAllowed = true
        var asked = 0

        override fun askToBeAllowed() {
            asked++
        }

        override fun install(apk: File) {
            error?.let { throw it }
            installed += apk.readBytes()
        }
    }

    private fun update(build: Long = 50) = AppUpdate("0.6.3", build, server.url("/$build.apk").toString(), apk.size.toLong())

    private fun install(update: AppUpdate? = update()) =
        UpdateInstall(context, scope, OkHttpClient(), installer, folder, { time }, { space }, {}).apply {
            follow(update)
            settle()
        }

    private fun settle() {
        while (scope.coroutineContext.job.children.any()) {
            Thread.sleep(2)
            clock.advanceTimeBy(1000)
            clock.runCurrent()
        }
    }

    private fun UpdateInstall.go(): Download? {
        proceed()
        settle()
        return entries.value.firstOrNull()
    }

    private fun answer(from: Int = 0, code: Int = 200) = MockResponse.Builder().code(code)
        .apply { if (code == 206) addHeader("Content-Range", "bytes $from-${apk.size - 1}/${apk.size}") }
        .body(Buffer().write(apk, from, apk.size - from))

    @Test(timeout = 20_000)
    fun `it downloads at the first word and installs at the second`() {
        server.enqueue(answer().build())
        val install = install()
        assertNull(install.entries.value.firstOrNull())
        assertEquals(0, server.requestCount)

        val ready = install.go()!!
        assertEquals(Status.COMPLETED, ready.status)
        assertEquals("OpenArc 0.6.3 (50)", ready.fileName)
        assertEquals("/50.apk", server.takeRequest().target)
        assertTrue(installer.installed.isEmpty())

        assertEquals(Status.SAVING, install.go()!!.status)
        assertArrayEquals(apk, installer.installed.single())
        // The word was given already.
        install.go()
        assertEquals(1, installer.installed.size)
    }

    @Test(timeout = 20_000)
    fun `a broken download goes on from where it was`() {
        server.enqueue(answer().onResponseBody(SocketEffect.CloseSocket()).build())
        val install = install()
        install.proceed()
        while (part.length() == 0L || server.requestCount < 2) {
            Thread.sleep(2)
            clock.advanceTimeBy(1000)
            clock.runCurrent()
        }
        server.takeRequest()
        val range = server.takeRequest().headers["Range"]!!
        val from = range.removePrefix("bytes=").removeSuffix("-").toInt()
        assertTrue(range, from in 1 until apk.size)
        server.enqueue(answer(from, code = 206).build())
        settle()
        assertEquals(Status.COMPLETED, install.entries.value.single().status)
        assertArrayEquals(apk, file.readBytes())
    }

    @Test(timeout = 20_000)
    fun `another launch goes on with a part and finds what is ready`() {
        folder.mkdirs()
        part.writeBytes(apk.copyOf(1000))
        File(folder, "42.apk").writeText("installed")
        server.enqueue(answer(1000, code = 206).build())
        val install = install()
        assertEquals(Status.PAUSED to 1000L, install.entries.value.single().let { it.status to it.receivedBytes })
        assertEquals(Status.COMPLETED, install.go()?.status)
        assertEquals("bytes=1000-", server.takeRequest().headers["Range"])
        assertArrayEquals(apk, file.readBytes())
        assertEquals(listOf("50.apk"), folder.list()?.toList())

        assertEquals(Status.COMPLETED, install().entries.value.single().status)
        // It runs now, so nothing is newer.
        assertTrue(install(null).entries.value.isEmpty())
        assertEquals(0, folder.list()?.size)
    }

    @Test(timeout = 20_000)
    fun `a server that cannot go on sends all of it`() {
        folder.mkdirs()
        part.writeBytes(ByteArray(1000))
        server.enqueue(answer().build())
        assertEquals(Status.COMPLETED, install().go()?.status)
        assertArrayEquals(apk, file.readBytes())
    }

    @Test(timeout = 20_000)
    fun `it gives up after a while and tries again when asked`() {
        repeat(RETRIES + 1) { server.enqueue(MockResponse.Builder().code(503).build()) }
        server.enqueue(answer().build())
        val install = install()
        val failed = install.go()!!
        assertEquals(Status.FAILED, failed.status)
        assertEquals(context.getString(R.string.oa_downloads_error_transfer), failed.error)
        assertEquals(RETRIES + 1, server.requestCount)
        assertEquals(Status.COMPLETED, install.go()?.status)
    }

    @Test(timeout = 20_000)
    fun `a file of another size is not kept`() {
        repeat(RETRIES + 1) { server.enqueue(MockResponse.Builder().body(Buffer().write(ByteArray(apk.size + 1))).build()) }
        assertEquals(Status.FAILED, install().go()?.status)
        assertEquals(0, folder.list()?.size)
    }

    @Test(timeout = 20_000)
    fun `without room for it nothing is downloaded`() {
        space = apk.size * 3L - 1
        val failed = install().go()!!
        assertEquals(context.getString(R.string.oa_there_is_not_enough_free_space_on_this_device), failed.error)
        assertEquals(0, server.requestCount)
    }

    @Test(timeout = 20_000)
    fun `a cancelled download leaves nothing and can start again`() {
        server.enqueue(answer().throttleBody(1000, 1, java.util.concurrent.TimeUnit.SECONDS).build())
        server.enqueue(answer().build())
        val install = install()
        install.proceed()
        while (part.length() == 0L) {
            Thread.sleep(2)
            clock.advanceTimeBy(300)
            clock.runCurrent()
        }
        install.cancel(UpdateInstall.ID)
        assertTrue(install.entries.value.isEmpty())
        settle()
        assertTrue(install.entries.value.isEmpty())
        assertEquals(0, folder.list()?.size)
        assertEquals(Status.COMPLETED, install.go()?.status)
    }

    @Test(timeout = 20_000)
    fun `a person who said no to the system can say yes later, and a bad file goes`() {
        server.enqueue(answer().build())
        val install = install()
        install.go()
        fun status() = install.entries.value.single().status
        install.go()
        installer.listener!!(Outcome.ASKING)
        assertEquals(Status.SAVING, status())
        installer.listener!!(Outcome.DECLINED)
        assertEquals(Status.COMPLETED, status())
        install.go()
        installer.listener!!(Outcome.ASKING)
        // Away from the question and back: it can be asked again.
        install.appeared()
        assertEquals(Status.COMPLETED, status())
        install.go()
        installer.listener!!(Outcome.NO_SPACE)
        assertEquals(context.getString(R.string.oa_there_is_not_enough_free_space_on_this_device), install.entries.value.single().error)
        assertTrue(file.exists())

        installer.listener!!(Outcome.FAILED)
        settle()
        assertEquals(context.getString(R.string.oa_browser_updates_failed_title), install.entries.value.single().error)
        assertEquals(0, folder.list()?.size)
        assertEquals(3, installer.installed.size)
    }

    @Test(timeout = 20_000)
    fun `the person allows it in the system's settings first`() {
        server.enqueue(answer().build())
        installer.isAllowed = false
        val install = install()
        install.go()
        install.appeared()
        assertEquals(0, installer.asked)
        assertEquals(Status.COMPLETED, install.go()?.status)
        assertEquals(1, installer.asked)
        install.appeared()
        assertEquals(Status.COMPLETED, install.entries.value.single().status)
        installer.isAllowed = true
        install.appeared()
        settle()
        assertTrue(installer.installed.isEmpty())

        installer.isAllowed = false
        install.go()
        installer.isAllowed = true
        install.appeared()
        settle()
        assertEquals(1, installer.installed.size)

        // The process ended meanwhile, and later nobody means it any more.
        for ((wait, count) in listOf(STILL_MEANT to 2, STILL_MEANT + 1 to 2)) {
            installer.isAllowed = false
            install().proceed()
            installer.isAllowed = true
            time += wait
            install()
            assertEquals(count, installer.installed.size)
        }
    }

    @Test(timeout = 20_000)
    fun `a newer version takes the place of the one that waits`() {
        server.enqueue(answer().build())
        val install = install()
        install.go()
        install.follow(update())
        settle()
        assertEquals(1, install.entries.value.size)
        install.follow(update(51))
        settle()
        assertTrue(install.entries.value.isEmpty())
        assertEquals(0, folder.list()?.size)
    }

    @Test(timeout = 20_000)
    fun `a system that takes nothing leaves the file`() {
        server.enqueue(answer().build())
        val install = install()
        install.go()
        installer.error = IOException("no")
        assertEquals(context.getString(R.string.oa_browser_updates_failed_title), install.go()?.error)
        assertTrue(file.exists())
        installer.error = null
        install.go()
        assertEquals(1, installer.installed.size)
    }
}
