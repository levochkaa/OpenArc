package com.levochkaa.openarc.ui.shell

import android.content.Context
import androidx.activity.ComponentActivity
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.data.downloads.DownloadQuestions
import com.levochkaa.openarc.data.downloads.Downloads
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownloads
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class WindowDownloadsTest {
    private val engine = Engine()
    private val downloads = Downloads(
        ApplicationProvider.getApplicationContext<Context>(), engine, CoroutineScope(Dispatchers.Unconfined),
        disk = Dispatchers.Unconfined, onActive = {},
    )
    private val asked = mutableListOf<String>()

    private fun window(name: String) = Robolectric.buildActivity(ComponentActivity::class.java).also { controller ->
        downloads.askIn(controller.get().lifecycle, DownloadQuestions { _, _ -> asked += name })
        controller.setup()
    }

    @Test
    fun aClosedWindowRefusesWhatItAskedAndLeavesTheOtherToAsk() {
        val first = window("first")
        val second = window("second")
        // Both are resumed, side by side.
        engine.ask()
        assertEquals(listOf("second"), asked)
        second.pause().stop()
        assertTrue(engine.answers.isEmpty())
        second.destroy()
        assertEquals(listOf(false), engine.answers)

        engine.ask()
        assertEquals(listOf("second", "first"), asked)
        assertEquals(1, engine.answers.size)
        first.pause().stop().destroy()
        engine.ask()
        assertEquals(listOf(false, false, false), engine.answers)
        assertTrue(downloads.entries.value.isEmpty())
    }

    @Test
    fun theOneQuestionCarriesEveryWarning() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        fun message(url: String, isDangerous: Boolean) = DownloadQuestion.message(
            context, Download("1", "app.apk", url, Download.Status.DOWNLOADING, isDangerous = isDangerous),
        )
        assertEquals("from example.com", message("https://example.com/app.apk", false))
        assertEquals("from example.com\nThis file could harm your device.", message("https://example.com/app.apk", true))
        assertEquals(
            "from example.com\nThis file could harm your device.\nThis file comes over an unencrypted connection.",
            message("http://example.com/app.apk", true),
        )
    }

    private class Engine : EngineDownloads {
        override var listener: EngineDownloads.Listener? = null
        val answers = mutableListOf<Boolean>()

        fun ask() = start("https://example.com/report.pdf", null, null, true)

        override fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean) {
            val download = EngineDownload("1", url, "report.pdf", null, 0, 100, EngineDownload.Status.ASKING, null, isPrivate = isPrivate)
            listener?.onAsk(download) { answers += it }
        }

        override fun pause(id: String) = Unit

        override fun resume(id: String) = Unit

        override fun cancel(id: String) = Unit
    }
}
