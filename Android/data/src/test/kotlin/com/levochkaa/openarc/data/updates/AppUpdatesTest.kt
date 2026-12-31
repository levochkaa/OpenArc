package com.levochkaa.openarc.data.updates

import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import android.os.Bundle
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.account.AccountStore
import com.levochkaa.openarc.data.system.GOOGLE_PLAY
import com.levochkaa.openarc.data.system.debugAddress
import com.levochkaa.openarc.data.system.isFromGooglePlay
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.FILES
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.PERIOD
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.RETRY
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.SETTLING
import com.levochkaa.openarc.data.updates.AppUpdates.Companion.TELLING
import java.io.File
import java.util.concurrent.CountDownLatch
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler
import kotlinx.serialization.json.Json
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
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
import org.robolectric.shadows.ShadowSystemProperties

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

    private fun updates(installed: Long = 42, isEnabled: Boolean = true, settings: Settings = Settings(context)) = AppUpdates(
        settings, scope, installed, isEnabled, OkHttpClient(), { time }, { server.url("").toString().trimEnd('/') },
        { UpdateInstall(context, scope, it, installer, onActive = {}) },
    )

    private val installer = object : ApkInstaller {
        override var listener: ((ApkInstaller.Outcome) -> Unit)? = null

        override val isAllowed get() = true

        override fun askToBeAllowed() = Unit

        override fun install(apk: File) = Unit
    }

    private fun release(
        tag: String,
        channel: String = "stable",
        asset: String = "OpenArc-Android-${tag.drop(1)}-arm64.apk",
        apk: String = "${server.url("${FILES}7/")}$asset",
        size: Long? = 213,
    ) = """{"id":1,"tagName":"$tag","name":"OpenArc","channel":"$channel","notes":"New","assets":[
        {"id":6,"name":"notes.txt","downloadURL":"${server.url("${FILES}6/notes.txt")}","size":1},
        {"id":7,"name":"$asset","downloadURL":"$apk","size":$size,"platform":"android","edition":null}]}"""

    private fun reply(vararg releases: String, tag: String = "\"one\"") =
        MockResponse.Builder().addHeader("ETag", tag).body(releases.joinToString(",", """{"releases":[""", "]}")).build()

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
        assertEquals("/v1/releases?limit=20&channel=stable", request.target)
        assertEquals("OpenArc", request.headers["User-Agent"])
        assertNull(request.headers["Authorization"])
        assertNull(request.headers["If-None-Match"])
        assertEquals(
            AppUpdate("0.6.3", 50, server.url("${FILES}7/OpenArc-Android-0.6.3-50-arm64.apk").toString(), 213), updates.available.value,
        )
    }

    @Test(timeout = 20_000)
    fun `a pre-release counts only for who chose the beta channel`() {
        val beta = release("v0.7.0-60", channel = "beta")
        assertEquals("0.6.3 50", choice(beta, release("v0.6.2-48"), release("v0.6.3-50")))
        assertNull(choice(beta, release("v0.6.2-42")))

        Settings(context).updateChannel.value = "beta"
        assertEquals("0.7.0 60", choice(release("v0.7.0-55", channel = "beta"), beta, release("v0.6.3-50")))
        assertEquals("0.7.0 61", choice(release("v0.7.0-61"), beta))
        assertNull(choice(beta, installed = 60))
        assertNull(choice())
        assertEquals(
            listOf("&channel=stable", "&channel=stable", "", "", "", ""),
            List(6) { checkNotNull(server.takeRequest().target).substringAfter("limit=20") },
        )
    }

    @Test(timeout = 20_000)
    fun `another channel is asked at once for all of its list, and what the last one had goes`() {
        val beta = release("v0.7.0-60", channel = "beta")
        server.enqueue(reply(release("v0.6.2-42")))
        server.enqueue(reply(beta, tag = "\"two\""))
        server.enqueue(status(503))
        val updates = updates().launch()
        assertNull(updates.available.value)
        var answer: Boolean? = null
        updates.choose("beta") { answer = it }
        settle()
        assertEquals(true, answer)
        assertEquals(60L, updates.available.value?.build)
        updates.choose("stable") { answer = it }
        assertNull(updates.available.value)
        settle()
        assertEquals(false, answer)
        assertNull(updates().available.value)
        assertEquals(listOf(null, null, null), List(3) { server.takeRequest().headers["If-None-Match"] })
    }

    @Test(timeout = 20_000)
    fun `an answer for the channel left meanwhile does not count`() {
        server.enqueue(reply(release("v0.7.0-60", channel = "beta")))
        server.enqueue(reply(release("v0.6.3-50"), tag = "\"two\""))
        val settings = Settings(context).apply { updateChannel.value = "beta" }
        val updates = updates(settings = settings)
        updates.start()
        clock.advanceTimeBy(SETTLING.milliseconds)
        clock.runCurrent()
        updates.choose("stable") {}
        settle()
        assertEquals(50L, updates.available.value?.build)
        assertEquals(2, server.requestCount)
    }

    @Test(timeout = 20_000)
    fun `a release without this app's APK and a foreign file do not count`() {
        for (release in listOf(
            release("v0.6.3-50", asset = "OpenArc-0.6.3-50-arm64.dmg"),
            release("v0.6.3-50", asset = "OpenArc-Android-0.6.2-42-arm64.apk"),
            release("nightly-50", asset = "OpenArc-Android-0.6.3-50-arm64.apk"),
            release("v0.6.3-99999999999999999999"),
            release("v0.6.3-50", size = 0),
            release("v0.6.3-50", size = null),
            release("v0.6.3-50", apk = "https://github.com/levochkaa/OpenArc/releases/download/v0.6.3-50/OpenArc-Android-0.6.3-50-arm64.apk"),
            release("v0.6.3-50", apk = "javascript:alert(1)"),
        )) assertNull(release, choice(release))
    }

    @Test
    fun `from the server only its own files count`() {
        val json = Json { ignoreUnknownKeys = true }
        fun choice(apk: String) = AppUpdates.newest(
            json.decodeFromString("[${release("v0.6.3-50", apk = apk)}]"), 42, AccountStore.OFFICIAL_SERVER + FILES, beta = false,
        )?.apk
        val own = "https://api.openarcbrowser.app/v1/releases/assets/7/OpenArc-Android-0.6.3-50-arm64.apk"
        assertEquals(own, choice(own))
        for (foreign in listOf(
            own.replace("https:", "http:"),
            own.replace("browser.app", "browser.app.example.org"),
            own.replace("browser.app", "browser.app@example.org"),
            own.replace("assets/", "assets/../../../other/"),
        )) assertNull(foreign, choice(foreign))
    }

    @Test(timeout = 20_000)
    fun `it asks every six hours, also after a restart, and at once when the clock went back`() {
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
    fun `it tells once a day until the version is installed, also when a newer one comes the same day`() {
        server.enqueue(reply(release("v0.6.3-50")))
        server.enqueue(reply(release("v0.6.4-55")))
        val updates = updates().launch()
        assertTrue(updates.hasNews)
        assertEquals(50L, updates.claimNews()?.build)
        assertNull(updates.claimNews())

        updates.appear(PERIOD)
        assertEquals(55L, updates.available.value?.build)
        assertFalse(updates.hasNews)
        val restarted = updates()
        time += TELLING - PERIOD - 1
        assertFalse(restarted.hasNews)
        time += 1
        assertEquals(55L, restarted.claimNews()?.build)
        time += TELLING
        assertTrue(restarted.hasNews)
        assertNull(updates(installed = 55).available.value)
    }

    @Test(timeout = 20_000)
    fun `asked by the person it looks at once, and no message says today what they saw`() {
        server.enqueue(reply())
        server.enqueue(status(503))
        server.enqueue(reply(release("v0.6.3-50")))
        val updates = updates().launch()
        fun ask(): Boolean? {
            var answer: Boolean? = null
            updates.checkNow { answer = it }
            settle()
            return answer
        }
        assertEquals(false, ask())
        assertNull(updates.available.value)
        assertEquals(true, ask())
        assertEquals(50L, updates.available.value?.build)
        assertEquals(3, server.requestCount)
        assertFalse(updates.hasNews)
        time += TELLING
        assertTrue(updates.hasNews)
    }

    @Test(timeout = 20_000)
    fun `the person's question joins a look that already runs`() {
        val asked = CountDownLatch(1)
        server.dispatcher = object : Dispatcher() {
            // Or the look may end before the questions come, which then start one of their own.
            override fun dispatch(request: RecordedRequest) = reply(release("v0.6.3-50")).also { asked.await() }
        }
        val updates = updates()
        updates.start()
        clock.advanceTimeBy(SETTLING.milliseconds)
        clock.runCurrent()
        var answers = 0
        repeat(2) { updates.checkNow { answers++ } }
        clock.runCurrent()
        asked.countDown()
        settle()
        assertEquals(2, answers)
        assertEquals(1, server.requestCount)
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
        ShadowSystemProperties.override("debug.openarc.releases", "http://127.0.0.1:8080")
        context.applicationInfo.flags = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE.inv()
        assertNull(context.debugAddress("releases"))
    }

    @Test
    fun `a debug build takes the address set for it`() {
        context.applicationInfo.flags = context.applicationInfo.flags or ApplicationInfo.FLAG_DEBUGGABLE
        assertNull(context.debugAddress("releases"))
        ShadowSystemProperties.override("debug.openarc.releases", "http://127.0.0.1:8080")
        assertEquals("http://127.0.0.1:8080", context.debugAddress("releases"))
        assertNull(context.debugAddress("reports"))
    }
}
