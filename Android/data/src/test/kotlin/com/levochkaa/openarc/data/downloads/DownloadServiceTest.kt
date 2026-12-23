package com.levochkaa.openarc.data.downloads

import android.app.Application
import android.app.ForegroundServiceStartNotAllowedException
import android.app.Notification
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownloads
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ServiceController
import org.robolectric.shadows.ShadowLooper

@RunWith(RobolectricTestRunner::class)
class DownloadServiceTest {
    private val context: Application = ApplicationProvider.getApplicationContext()
    private val engine = Engine()
    private val downloads = Downloads(context, engine, CoroutineScope(Dispatchers.Unconfined), disk = Dispatchers.Unconfined, freeSpace = { 1_000 })
        .apply { addWindow { _, answer -> answer(true) } }
    private var service: ServiceController<DownloadService>? = null

    /** What the app asked the system to start, delivered as the system does. */
    private fun deliver(id: Int): DownloadService {
        assertNotNull(shadowOf(context).nextStartedService)
        val controller = service ?: Robolectric.buildService(DownloadService::class.java).create().also { service = it }
        controller.get().onStartCommand(Intent(), 0, id)
        ShadowLooper.idleMainLooper()
        return controller.get()
    }

    private fun later() = ShadowLooper.idleMainLooper(1, java.util.concurrent.TimeUnit.SECONDS)

    private val DownloadService.notification: Notification get() = shadowOf(this).lastForegroundNotification
    private val Notification.title get() = extras.getCharSequence(Notification.EXTRA_TITLE).toString()
    private val Notification.text get() = extras.getCharSequence(Notification.EXTRA_TEXT).toString()

    @After
    fun end() {
        service?.destroy()
    }

    @Test
    fun `a resumed transfer runs with the service again`() {
        val id = engine.run("report.pdf")
        val shown = deliver(1)
        assertEquals("report.pdf", shown.notification.title)
        assertFalse(shadowOf(shown).isStoppedBySelf)
        downloads.pause(downloads.entries.value.first().id)
        later()
        assertTrue(shadowOf(shown).isStoppedBySelf)
        assertTrue(shadowOf(shown).isForegroundStopped)
        assertEquals(1, shadowOf(shown).stopSelfId)

        assertNull(shadowOf(context).nextStartedService)
        engine.change(id) { it.copy(status = EngineDownload.Status.RUNNING) }
        // It has not ended yet when the new start comes.
        deliver(2)
        assertFalse(shadowOf(shown).isForegroundStopped)
        engine.change(id) { it.copy(status = EngineDownload.Status.CANCELLED) }
        later()
        assertTrue(shadowOf(shown).isForegroundStopped)
        assertEquals(2, shadowOf(shown).stopSelfId)
    }

    @Test
    fun `a private page's file has no name in the notification`() {
        engine.run("secret.pdf", isPrivate = true)
        val shown = deliver(1)
        assertEquals(context.getString(R.string.oa_downloading), shown.notification.title)
        assertFalse("secret" in shown.notification.text)
        engine.run("report.pdf")
        later()
        assertEquals(context.getString(R.string.oa_downloading), shown.notification.title)
        assertEquals("report.pdf", shown.notification.text)
    }

    @Test
    fun `a start refused in the background leaves the transfer running`() {
        val refusing = object : ContextWrapper(context) {
            override fun startForegroundService(service: Intent) = throw ForegroundServiceStartNotAllowedException("background")
        }
        DownloadService.start(refusing, downloads)
        engine.run("report.pdf")
        assertEquals(Download.Status.DOWNLOADING, downloads.entries.value.first().status)
    }

    private class Engine : EngineDownloads {
        override var listener: EngineDownloads.Listener? = null
        private val transfers = mutableMapOf<String, EngineDownload>()

        fun run(name: String, isPrivate: Boolean = false): String {
            start("https://example.com/$name", null, null, isPrivate)
            return name
        }

        fun change(id: String, new: (EngineDownload) -> EngineDownload) {
            val download = new(transfers.getValue(id))
            transfers[id] = download
            listener?.onChanged(download)
        }

        override fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean) {
            val name = url.substringAfterLast('/')
            transfers[name] = EngineDownload(name, url, name, null, 0, 100, EngineDownload.Status.ASKING, null, isPrivate = isPrivate)
            listener?.onAsk(transfers.getValue(name)) { change(name) { it.copy(status = EngineDownload.Status.RUNNING) } }
        }

        override fun pause(id: String) = change(id) { it.copy(status = EngineDownload.Status.PAUSED) }

        override fun resume(id: String) = change(id) { it.copy(status = EngineDownload.Status.RUNNING) }

        override fun cancel(id: String) = change(id) { it.copy(status = EngineDownload.Status.CANCELLED) }
    }
}
