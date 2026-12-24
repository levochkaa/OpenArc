package com.levochkaa.openarc.gallery

import android.content.Context
import android.os.Bundle
import android.widget.EditText
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.ai.AiException
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.AiProviderKind
import com.levochkaa.openarc.data.ai.AiRequest
import com.levochkaa.openarc.data.ai.AiServices
import com.levochkaa.openarc.data.ai.OnDeviceModel
import com.levochkaa.openarc.data.ai.OnDeviceState
import com.levochkaa.openarc.data.ai.VoiceInput
import com.levochkaa.openarc.data.ai.VoiceOutput
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.ai.AiProvidersScreen
import com.levochkaa.openarc.ui.ai.AnswerScreen
import com.levochkaa.openarc.ui.ai.ChatView
import com.levochkaa.openarc.ui.ai.DictationButton
import com.levochkaa.openarc.ui.ai.GeminiKeyScreen
import com.levochkaa.openarc.ui.ai.SummaryScreen
import com.levochkaa.openarc.ui.ai.VoiceAssistantView
import com.levochkaa.openarc.ui.ai.WhisperKeyScreen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.shell.BrowserWindow
import java.util.UUID
import kotlin.math.sin
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.launch
import okhttp3.FormBody
import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody

/**
 * The AI screens over scripted providers; nothing leaves the process.
 *
 *     --es show chat|answer|summary|providers|gemini|whisper|voice|dictation
 *     --es show window|windowVoice|windowSummary   a chat, the assistant or a summary in the browser window
 *     --es answer short|long|html|rtl     what the on-device model says
 *     --es fail LIMIT_REACHED             an `AiFailure.Reason` in place of the answer, or `ALL` in turn
 *     --es device unavailable|downloadable|downloading
 *     --es provider chatGPT|gemini        who answers instead of the on-device model
 *     --es save full|broken               the disk is full, or the phone cannot store a key
 *     --es report 429|500                 what the server says to a report of an answer in place of taking it
 *     --ez private true
 *     --ei keyboard 300                   the room a keyboard would take, in dp
 *
 * The made-up Google takes any key but `wrong-key`; `limit-key`, `region-key` and `offline-key` fail later. The made-up
 * OpenAI takes any code but `wrong` at `http://127.0.0.1:1455/auth/callback?client_id=…&code=…&state=…`.
 */
class AiActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val isPrivate = intent.getBooleanExtra("private", false)
        val show = intent.getStringExtra("show").orEmpty()
        if (show.startsWith("window")) {
            return window(
                when (show) {
                    "window" -> ShellScreen.Chat(null, QUESTION)
                    "windowSummary" -> null
                    else -> ShellScreen.Voice
                },
            )
        }
        FakeShell.start(this, ::services) { shell ->
            intent.getIntExtra("keyboard", 0).takeIf { it > 0 }?.let { height ->
                val insets = WindowInsetsCompat.Builder().setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, dp(height)))
                    .setVisible(WindowInsetsCompat.Type.ime(), true).build()
                shell.window.postDelayed({ ViewCompat.dispatchApplyWindowInsets(shell.window, insets) }, 2500)
            }
            shell.services.ai.chatProvider.value = intent.getStringExtra("provider") ?: AiProviderKind.ON_DEVICE.key
            shell.services.ai.summaryProvider.value = shell.services.ai.chatProvider.value
            if (isPrivate) shell.workspace.submitInNewTab("https://example.com/private", true)
            when (show) {
                "answer" -> AnswerScreen(this, shell, "How many hearts does an octopus have?").show()
                "summary" -> shell.window.postDelayed({ SummaryScreen(this, shell).show() }, 700)
                "providers" -> Sheet.show(this, AiProvidersScreen(this, shell))
                "gemini" -> Sheet.show(this, GeminiKeyScreen(this, shell))
                "whisper" -> Sheet.show(this, WhisperKeyScreen(this, shell))
                "voice" -> {
                    val view = VoiceAssistantView(this, shell)
                    shell.window.top.addView(view, frame())
                    view.start(shell.workspace.state.value.selectedTab)
                }
                "dictation" -> dictation(shell)
                else -> {
                    val chat = ChatView(this, shell, UUID.randomUUID().toString(), isPrivate)
                    shell.window.content.addView(chat, frame())
                    if (intent.getStringExtra("fail") == "ALL") {
                        AiFailure.Reason.entries.forEachIndexed { index, it -> chat.postDelayed({ chat.ask(it.name) }, 1500L * index) }
                    } else if (show != "empty") chat.ask(QUESTION)
                }
            }
        }
    }

    /** Null shows the page's summary. */
    private fun window(screen: ShellScreen?) {
        val services = services(this)
        services.ai.chatProvider.value = AiProviderKind.ON_DEVICE.key
        services.settings.autoOpenKeyboard.value = false
        lifecycleScope.launch {
            val window = BrowserWindow(this@AiActivity, services, FakeWorkspace.create(this@AiActivity, services.engine, services), fakeFolds())
            cutOut(window.view)
            setContentView(window.view)
            window.view.postDelayed({ if (screen == null) SummaryScreen(this@AiActivity, window).show() else window.show(screen) }, 700)
        }
    }

    private fun dictation(shell: FakeShell) {
        val field = EditText(this).apply { hint = "Search or ask" }
        val bar = FrameLayout(this).apply {
            setBackgroundColor(0xFF303034.toInt())
            addView(field, frame())
            addView(DictationButton(this@AiActivity, shell, field) { shell.toast(it) }, frame(dp(48), dp(48), android.view.Gravity.END))
        }
        shell.window.content.addView(bar, frame(height = dp(56)).apply { topMargin = dp(100) })
    }

    private fun services(context: Context) = fakeServices(context) { settings ->
        AiServices(
            context.applicationContext, settings, MainScope(), ScriptedModel(intent.extras ?: Bundle()), secrets = MemorySecrets(intent.getStringExtra("save")),
            client = OkHttpClient.Builder().addInterceptor(::reports).addInterceptor(::google).addInterceptor(::openAi).build(),
            voiceInput = ::ScriptedEars, voiceOutput = ::SilentVoice,
        )
    }

    /** OpenArc's server takes each report and keeps none. */
    private fun reports(chain: Interceptor.Chain): Response {
        if (chain.request().url.encodedPath != "/v1/issues") return chain.proceed(chain.request())
        Thread.sleep(900)
        return answer(chain.request(), intent.getStringExtra("report")?.toInt() ?: 202, """{"accepted":true}""", "application/json")
    }

    /** The end of a sign-in with ChatGPT; nothing else of OpenAI's is here. */
    private fun openAi(chain: Interceptor.Chain): Response {
        val form = chain.request().body as? FormBody
        if (chain.request().url.host != "auth.openai.com" || form == null) throw java.io.IOException("the gallery is offline")
        val isWrong = (0 until form.size).any { form.value(it) == "wrong" }
        val body = if (isWrong) "{}" else {
            """{"access_token":"made-up","refresh_token":"made-up","expires_in":3600,"scope":"chatgpt.tokens.use.direct"}"""
        }
        return answer(chain.request(), if (isWrong) 400 else 200, body, "application/json")
    }

    /** Google's API as far as the app uses it. */
    private fun google(chain: Interceptor.Chain): Response {
        val request = chain.request()
        if (request.url.host == "auth.openai.com") return chain.proceed(request)
        val key = request.header("x-goog-api-key").orEmpty()
        Thread.sleep(600)
        val isQuestion = request.method == "POST"
        if (request.url.host != "generativelanguage.googleapis.com" || (isQuestion && key.startsWith("offline"))) {
            throw java.io.IOException("the gallery is offline")
        }
        val (status, body) = when {
            key.startsWith("wrong") -> 400 to """{"error":{"code":400,"message":"API key not valid","details":[{"reason":"API_KEY_INVALID"}]}}"""
            !isQuestion -> 200 to """{"models":[${MODELS.joinToString(",") { """{"name":"models/${it.first}","displayName":"${it.second}","supportedGenerationMethods":["generateContent"]}""" }}]}"""
            key.startsWith("limit") -> 429 to """{"error":{"code":429,"message":"Quota exceeded"}}"""
            key.startsWith("region") ->
                400 to """{"error":{"code":400,"status":"FAILED_PRECONDITION","message":"User location is not supported"}}"""
            else -> 200 to "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Gemini says: **three hearts**.\"}]},\"finishReason\":\"STOP\"}]}\n\n"
        }
        return answer(request, status, body, if (isQuestion && status == 200) "text/event-stream" else "application/json")
    }

    private fun answer(request: Request, status: Int, body: String, type: String): Response =
        Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(status).message("")
            .body(body.toResponseBody(type.toMediaType())).build()

    private companion object {
        val MODELS = listOf("gemini-helium" to "Gemini Helium", "gemini-3-pro" to "Gemini 3 Pro", "gemini-3-flash" to "Gemini 3 Flash")
    }
}

private const val QUESTION = "Tell me about octopuses, with a table and some code."

private class ScriptedModel(private val script: Bundle) : OnDeviceModel {
    private var count = 0

    override val state = MutableStateFlow(
        when (script.getString("device")) {
            "unavailable" -> OnDeviceState.Unavailable
            "downloadable" -> OnDeviceState.Downloadable
            "downloading" -> OnDeviceState.Downloading(1_200_000_000, 3_400_000_000)
            else -> OnDeviceState.Ready
        },
    )

    override suspend fun refresh() = state.value

    override suspend fun download() {
        for (share in 0..20) {
            state.value = OnDeviceState.Downloading(share * 170_000_000L, 3_400_000_000)
            delay(300)
        }
        state.value = OnDeviceState.Ready
    }

    override fun stream(request: AiRequest) = flow {
        if (state.value != OnDeviceState.Ready) throw AiException(AiFailure.Reason.NOT_READY)
        delay(1200)
        val fail = script.getString("fail")
        val text = when (script.getString("answer")) {
            "long" -> List(6) { LONG }.joinToString("\n\n")
            "html" -> HTML
            "rtl" -> RTL
            "short" -> SHORT
            else -> if (request.page != null) SUMMARY else LONG
        }
        val answer = StringBuilder()
        for ((index, word) in text.split(' ').withIndex()) {
            if (fail != null && (index == 8 || "late" !in script.getString("answer").orEmpty())) {
                val reasons = AiFailure.Reason.entries
                throw AiException(if (fail == "ALL") reasons[count++ % reasons.size] else AiFailure.Reason.valueOf(fail))
            }
            if (index > 0) answer.append(' ')
            answer.append(word)
            emit(answer.toString())
            delay(25)
        }
    }

    private companion object {
        const val SUMMARY = "An octopus is a soft-bodied mollusc with eight arms, three hearts and blue blood.\n\n## How it lives\nIt hides in dens " +
            "on the sea floor and hunts at night. It changes its colour in a fifth of a second.\n\n## Mind\nTwo thirds of its neurons sit in " +
            "the arms, which taste what they touch and decide small things on their own."
        const val SHORT = "An octopus has **three hearts**: two pump blood through the gills and one through the body."
        const val LONG = """An octopus is a soft-bodied mollusc with **eight arms**, three hearts and blue blood.

## How it lives

It hides in dens on the sea floor and hunts at night. It can *change its colour* in a fifth of a second, and `chromatophores` do the work. Read more [on Wikipedia](https://en.wikipedia.org/wiki/Octopus).

- Two hearts serve the gills
- One heart serves the body
  - It stops while the octopus swims
  - So it prefers to crawl
- The blood carries oxygen with copper

1. It sees the prey.
2. It pounces and wraps it.

> An octopus has a brain in each arm, in a way: two thirds of its neurons sit there.

| Species | Arm span | Life | Depth |
|---|---|---|---|
| Common octopus | 1 m | 1–2 years | 0–200 m |
| Giant Pacific octopus | 4.3 m | 3–5 years | 0–2000 m |
| Blue-ringed octopus | 20 cm | 1–2 years | 0–50 m |

```kotlin
fun hearts(animal: String): Int = when (animal) {
    "octopus", "squid", "cuttlefish" -> 3 // two for the gills, one for the body
    else -> 1
}
```

---

Ask me for more about any of these."""
        const val RTL = """للأخطبوط **ثلاثة قلوب** ودم أزرق.

- قلبان للخياشيم
- قلب واحد للجسم

> ثلثا خلاياه العصبية في أذرعه.

1. يرى الفريسة
2. ينقض عليها"""
        const val HTML = """Here is a card for the octopus:

```html-preview
<div style="max-width:420px;padding:16px;border-radius:16px;background:#f2f6ff;border:1px solid #c9d8f5">
  <h2 style="margin:0 0 4px;color:#1a3b7a">Octopus</h2>
  <p style="margin:0 0 12px;color:#555">Eight arms &amp; <b>three hearts</b>. <a href="https://en.wikipedia.org/wiki/Octopus">Read more</a></p>
  <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:8px;text-align:center">
    <div style="background:#fff;border-radius:10px;padding:10px"><div style="font-size:22px;font-weight:700">8</div><div style="font-size:12px;color:#777">arms</div></div>
    <div style="background:#fff;border-radius:10px;padding:10px"><div style="font-size:22px;font-weight:700">3</div><div style="font-size:12px;color:#777">hearts</div></div>
    <div style="background:#fff;border-radius:10px;padding:10px"><div style="font-size:22px;font-weight:700">9</div><div style="font-size:12px;color:#777">brains</div></div>
  </div>
  <div style="display:flex;justify-content:space-between;align-items:center;margin-top:12px"><span>Cleverness</span><span style="background:#1a3b7a;color:#fff;border-radius:999px;padding:4px 10px">92%</span></div>
  <div style="height:8px;background:#dde6f8;border-radius:4px;margin-top:8px"><div style="width:92%;height:8px;background:#3b6fe0;border-radius:4px"></div></div>
  <ul><li>Blue blood</li><li>Lives alone</li></ul>
  <script>alert(1)</script>
</div>
```"""
    }
}

/** Hears one question a word at a time. */
private class ScriptedEars : VoiceInput {
    private var work: Job? = null
    private var listener: VoiceInput.Listener? = null

    override fun start(language: String?, listener: VoiceInput.Listener) {
        stop()
        this.listener = listener
        work = MainScope().launch {
            launch {
                var time = 0f
                while (true) {
                    listener.onLevel((sin(time) + 1) / 2)
                    time += 0.4f
                    delay(50)
                }
            }
            val words = "How many hearts does an octopus have?".split(' ')
            delay(1500)
            for (count in 1..words.size) {
                listener.onText(words.take(count).joinToString(" "))
                delay(250)
            }
        }
    }

    override fun finish() {
        val listener = listener
        stop()
        listener?.onEnd(null)
    }

    override fun stop() {
        work?.cancel()
        listener = null
    }
}

/** Takes the time the words would. */
private class SilentVoice : VoiceOutput {
    override suspend fun speak(text: String, language: String?) = delay(4000)

    override fun release() {}
}
