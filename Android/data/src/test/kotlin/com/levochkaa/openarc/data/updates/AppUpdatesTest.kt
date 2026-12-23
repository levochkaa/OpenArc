package com.levochkaa.openarc.data.updates

import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import android.os.Bundle
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.system.GOOGLE_PLAY
import com.levochkaa.openarc.data.system.debugAddress
import com.levochkaa.openarc.data.system.isFromGooglePlay
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.PERIOD
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.RETRY
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.SETTLING
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class AppUpdatesTest {
    private val server = MockWebServer()
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val clock = TestCoroutineScheduler()
    private val scope = CoroutineScope(StandardTestDispatcher(clock) + Job())
    private var time = 1_800_000_000_000

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private fun updates(installed: Long = 42, isEnabled: Boolean = true) = AppUpdates(
        Settings(context), scope, installed, isEnabled, OkHttpClient(), { time }, { server.url("").toString().trimEnd('/') },
    )

    private fun release(
        tag: String,
        isPrerelease: Boolean = true,
        isDraft: Boolean = false,
        asset: String = "OpenArc-Android-${tag.drop(1)}-arm64.apk",
        page: String = "https://github.com/levochkaa/OpenArc/releases/tag/$tag",
    ) = """{"tag_name":"$tag","html_url":"$page","draft":$isDraft,"prerelease":$isPrerelease,"assets":[{"name":"notes.txt"},{"name":"$asset"}]}"""

    private fun reply(vararg releases: String, tag: String = "\"one\"") =
        MockResponse.Builder().addHeader("ETag", tag).body(releases.joinToString(",", "[", "]")).build()

    private fun status(code: Int) = MockResponse.Builder().code(code).build()

    /** Lets the launch settle and everything asked for since end. */
    private fun settle(period: Long = 0) {
        clock.advanceTimeBy(period.milliseconds)
        clock.runCurrent()
        // The request itself runs on a real thread.
        runBlocking {
            while (scope.coroutineContext.job.children.any()) {
                Thread.sleep(5)
                clock.runCurrent()
            }
        }
    }

    private fun AppUpdates.launch() = apply {
        start()
        settle(SETTLING)
    }

    private fun AppUpdates.appear(later: Long) {
        time += later
        appeared()
        settle()
    }

    private fun choice(vararg releases: String, installed: Long = 42): String? {
        server.enqueue(reply(*releases))
        time += PERIOD
        return updates(installed).launch().available.value?.let { "${it.version} ${it.build}" }
    }

    @Test(timeout = 20_000)
    fun `it asks once the launch has settled, and says nothing of the person`() {
        server.enqueue(reply(release("v0.6.3-50")))
        val updates = updates()
        updates.start()
        updates.appeared()
        clock.advanceTimeBy((SETTLING - 1).milliseconds)
        assertEquals(0, server.requestCount)
        settle(1)

        val request = server.takeRequest()
        assertEquals("/repos/levochkaa/OpenArc/releases?per_page=20", request.target)
        assertEquals("OpenArc", request.headers["User-Agent"])
        assertNull(request.headers["Authorization"])
        assertNull(request.headers["If-None-Match"])
        assertEquals(
            AppUpdate("0.6.3", 50, "https://github.com/levochkaa/OpenArc/releases/tag/v0.6.3-50"), updates.available.value,
        )
    }

    @Test(timeout = 20_000)
    fun `a newer stable version comes before a newer pre-release`() {
        assertEquals("0.6.3 50", choice(release("v0.7.0-60"), release("v0.6.3-50", isPrerelease = false), release("v0.6.2-48", isPrerelease = false)))
        assertEquals("0.7.0 60", choice(release("v0.7.0-55"), release("v0.7.0-60"), release("v0.6.2-42", isPrerelease = false)))
        assertNull(choice(release("v0.7.0-60"), installed = 60))
        assertNull(choice())
    }

    @Test(timeout = 20_000)
    fun `a release without this app's APK, a draft and a foreign page do not count`() {
        for (release in listOf(
            release("v0.6.3-50", isDraft = true),
            release("v0.6.3-50", asset = "OpenArc-0.6.3-50-arm64.dmg"),
            release("v0.6.3-50", asset = "OpenArc-Android-0.6.2-42-arm64.apk"),
            release("nightly-50", asset = "OpenArc-Android-0.6.3-50-arm64.apk"),
            release("v0.6.3-99999999999999999999"),
            release("v0.6.3-50", page = "http://github.com/levochkaa/OpenArc/releases"),
            release("v0.6.3-50", page = "https://github.com.example.org/levochkaa/OpenArc/releases"),
            release("v0.6.3-50", page = "https://github.com@example.org/levochkaa/OpenArc/"),
            release("v0.6.3-50", page = "https://github.com/levochkaa/OpenArcade/releases"),
            release("v0.6.3-50", page = "https://github.com/levochkaa/OpenArc/../../other/app"),
            release("v0.6.3-50", page = "javascript:alert(1)"),
        )) assertNull(release, choice(release))
    }

    @Test(timeout = 20_000)
    fun `it asks once a day, also after a restart, and at once when the clock went back`() {
        repeat(4) { server.enqueue(reply()) }
        val updates = updates().launch()
        assertEquals(1, server.requestCount)
        updates.appear(PERIOD - 1)
        updates().launch()
        assertEquals(1, server.requestCount)
        updates.appear(1)
        assertEquals(2, server.requestCount)
        updates.appear(-10 * PERIOD)
        assertEquals(3, server.requestCount)
    }

    @Test(timeout = 20_000)
    fun `after a failure it waits an hour and says nothing`() {
        server.enqueue(status(403))
        server.enqueue(MockResponse.Builder().body("<html>").build())
        server.enqueue(reply(release("v0.6.3-50")))
        val updates = updates().launch()
        updates.appear(RETRY - 1)
        assertEquals(1, server.requestCount)
        updates.appear(1)
        assertEquals(2, server.requestCount)
        assertNull(updates.available.value)
        updates.appear(RETRY)
        assertEquals(50L, updates.available.value?.build)
        updates.appear(RETRY)
        assertEquals(3, server.requestCount)
    }

    @Test(timeout = 20_000)
    fun `an unchanged list keeps what was found, and a new version of the app asks for all of it`() {
        server.enqueue(reply(release("v0.6.3-50"), release("v0.6.4-55")))
        server.enqueue(status(304))
        server.enqueue(reply(release("v0.6.4-55"), tag = "\"two\""))
        updates().launch()
        time += PERIOD
        assertEquals(55L, updates().launch().available.value?.build)
        time += PERIOD
        assertEquals(55L, updates(installed = 50).launch().available.value?.build)
        assertEquals(listOf(null, "\"one\"", null), List(3) { server.takeRequest().headers["If-None-Match"] })
    }

    @Test(timeout = 20_000)
    fun `each version is told of once and stays until it is installed`() {
        server.enqueue(reply(release("v0.6.3-50")))
        server.enqueue(reply(release("v0.6.4-55")))
        val updates = updates().launch()
        assertTrue(updates.hasNews)
        assertEquals(50L, updates.claimNews()?.build)
        assertNull(updates.claimNews())

        val restarted = updates()
        assertFalse(restarted.hasNews)
        assertEquals(50L, restarted.available.value?.build)
        time += PERIOD
        assertEquals(55L, restarted.launch().claimNews()?.build)
        assertNull(updates(installed = 55).available.value)
    }

    @Test(timeout = 20_000)
    fun `a copy from Google Play never asks`() {
        server.enqueue(reply(release("v0.6.3-50")))
        updates().launch()
        time += PERIOD
        val updates = updates(isEnabled = false).launch()
        updates.appear(PERIOD)
        assertEquals(1, server.requestCount)
        assertNull(updates.available.value)
        assertNull(updates.claimNews())
    }

    @Test
    @Config(sdk = [29, 36])
    fun `Google Play is known by who installed the app or by what the build says`() {
        installedBy("com.android.packageinstaller")
        assertFalse(context.isFromGooglePlay)
        installedBy(GOOGLE_PLAY)
        assertTrue(context.isFromGooglePlay)

        installedBy("com.android.packageinstaller")
        val info = shadowOf(context.packageManager).getInternalMutablePackageInfo(context.packageName).applicationInfo!!
        info.metaData = Bundle().apply { putString("com.levochkaa.openarc.store", "play") }
        assertTrue(context.isFromGooglePlay)
    }

    private fun installedBy(installer: String) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            shadowOf(context.packageManager).setInstallSourceInfo(context.packageName, installer, installer)
        } else {
            context.packageManager.setInstallerPackageName(context.packageName, installer)
        }
    }

    @Test
    fun `a build people get has no other address`() {
        context.applicationInfo.flags = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE.inv()
        assertNull(context.debugAddress("releases"))
    }
}
