package com.levochkaa.openarc.data.updates

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.Settings
import kotlin.time.Duration.Companion.hours
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestCoroutineScheduler
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class UsageMarksTest {
    private val server = MockWebServer()
    private val settings = Settings(ApplicationProvider.getApplicationContext<Context>())
    private val clock = TestCoroutineScheduler()
    private val scope = CoroutineScope(StandardTestDispatcher(clock) + Job())
    // 2027-01-06 12:00 UTC
    private var time = 1_799_236_800_000

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private fun marks(address: String? = server.url("").toString().trimEnd('/')) =
        UsageMarks(settings, scope, "0.6.20", installedAt = time, OkHttpClient(), { time }, { address })

    private fun answer(code: Int) = server.enqueue(MockResponse.Builder().code(code).build())

    /** Runs what is due; the request itself runs on a real thread. */
    private fun settle() = repeat(40) {
        clock.runCurrent()
        Thread.sleep(5)
    }

    @Test(timeout = 20_000)
    fun `a day gets one mark, which says nothing of the device`() {
        answer(204)
        val marks = marks()
        marks.appeared()
        settle()
        val request = server.takeRequest()
        assertEquals("/v1/usage", request.target)
        assertEquals("OpenArc", request.headers["User-Agent"])
        val body = JSONObject(checkNotNull(request.body).utf8())
        assertEquals(
            setOf("platform", "version", "day", "installWeek", "isNew", "isFirstOfWeek", "isFirstOfMonth"),
            body.keys().asSequence().toSet(),
        )
        assertEquals("android", body.getString("platform"))
        assertEquals("2027-01-06", body.getString("day"))
        assertTrue(body.getBoolean("isNew"))

        marks.left()
        marks.appeared()
        settle()
        assertEquals(1, server.requestCount)

        // The window stays on the screen past midnight.
        answer(204)
        time += 24.hours.inWholeMilliseconds
        clock.advanceTimeBy(1.hours)
        settle()
        assertEquals(2, server.requestCount)
        server.takeRequest()
    }

    @Test(timeout = 20_000)
    fun `a mark the server did not take goes again later`() {
        answer(503)
        val marks = marks()
        marks.appeared()
        settle()
        marks.left()
        marks.appeared()
        settle()
        assertEquals(1, server.requestCount)
        answer(204)
        marks.left()
        time += 600_000
        marks.appeared()
        settle()
        assertEquals(2, server.requestCount)
    }

    @Test(timeout = 20_000)
    fun `nothing goes while the setting is off or without a server`() {
        settings.sendsUsageMark.value = false
        marks().appeared()
        settle()
        settings.sendsUsageMark.value = true
        marks(address = null).appeared()
        settle()
        assertEquals(0, server.requestCount)
        assertFalse(settings.preferences.contains(UsageMarks.STATE))
    }
}
