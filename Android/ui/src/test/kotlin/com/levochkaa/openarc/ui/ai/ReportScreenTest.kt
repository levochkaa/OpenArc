package com.levochkaa.openarc.ui.ai

import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.view.children
import com.levochkaa.openarc.data.ai.AnswerReports
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.WindowView
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.emptyFlow
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.RequestBody
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import okio.Buffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Tall enough for every row to have its view. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w411dp-h1400dp")
class ReportScreenTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val window = WindowView(activity, emptyFlow()).also(activity::setContentView)
    private val sent = mutableListOf<String>()
    private val toasts = mutableListOf<String>()
    private var status = 500

    private val reports = AnswerReports(
        OkHttpClient.Builder().addInterceptor { chain ->
            synchronized(sent) { sent += chain.request().body!!.text() }
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(status).message("")
                .body("""{"accepted":true}""".toResponseBody()).build()
        }.build(),
        "0.6.3",
    ) { "http://localhost" }

    private fun RequestBody.text() = Buffer().also(::writeTo).readUtf8()

    private fun views(root: View = window): Sequence<View> =
        sequenceOf(root) + if (root is ViewGroup) root.children.flatMap(::views) else emptySequence()

    private fun label(text: String) = views().filterIsInstance<TextView>().lastOrNull { it.text.toString() == text }

    private fun field(hint: Int) = views().filterIsInstance<EditText>().single { it.hint == activity.getString(hint) }

    private fun press(id: Int) {
        val label = checkNotNull(label(activity.getString(id))) { activity.getString(id) }
        generateSequence<View>(label) { it.parent as? View }.first { it.isClickable }.performClick()
        settle()
    }

    private fun settle() = shadowOf(Looper.getMainLooper()).idleFor(2, TimeUnit.SECONDS)

    /** The request runs on a real thread. */
    private fun waitFor(isDone: () -> Boolean) {
        repeat(200) {
            settle()
            if (isDone()) return
            Thread.sleep(10)
        }
        assertTrue(isDone())
    }

    @Test
    fun `a report needs a reason, survives a refusal and says when it is sent`() {
        val screen = ReportScreen(activity, reports, "Drink it.", "Gemini (gemini-3-flash)") { text, _ -> toasts += text }
        Sheet.show(activity, screen)
        settle()
        assertTrue(label("Drink it.") != null)
        assertTrue(label("Gemini (gemini-3-flash)") != null)
        assertFalse(screen.actions.single().isEnabled)

        press(R.string.oa_dangerous_or_harmful)
        assertTrue(screen.actions.single().isEnabled)
        field(R.string.oa_comment_optional).setText("Poison")
        field(R.string.oa_browser_report_email).setText("reader@example")
        press(R.string.oa_browser_chat_send)
        assertTrue(label(activity.getString(R.string.oa_browser_sync_account_invalid_email)) != null)
        press(R.string.oa_ok)
        assertEquals(0, sent.size)
        field(R.string.oa_browser_report_email).setText("reader@example.com")
        press(R.string.oa_browser_chat_send)
        waitFor { label(activity.getString(R.string.oa_browser_report_failed)) != null }
        press(R.string.oa_ok)
        assertEquals("Poison", field(R.string.oa_comment_optional).text.toString())
        assertEquals("reader@example.com", field(R.string.oa_browser_report_email).text.toString())

        status = 202
        press(R.string.oa_browser_chat_send)
        waitFor { toasts.isNotEmpty() }
        assertEquals(listOf(activity.getString(R.string.oa_browser_report_sent)), toasts)
        assertFalse(window.hasOverlays)
        assertEquals(2, sent.size)
        assertEquals(1, sent.toSet().size)
        assertTrue("Reason: dangerous or harmful" in sent[0] && "Comment: Poison" in sent[0] && "Drink it." in sent[0])
        assertTrue("\"email\":\"reader@example.com\"" in sent[0])
    }
}
