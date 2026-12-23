package com.levochkaa.openarc.data.ai

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import mockwebserver3.MockResponse
import org.junit.Assert.fail

internal class MemorySecrets(vararg values: Pair<String, String>) : SecretStore {
    val values = ConcurrentHashMap(values.toMap())

    override fun read(name: String): String? = values[name]

    /** The disk is full. */
    var refuses = false

    override fun write(name: String, value: String?) {
        if (refuses && value != null) throw IOException("No space left on device")
        if (value == null) values.remove(name) else values[name] = value
    }
}

internal fun testSettings() = Settings(ApplicationProvider.getApplicationContext<Context>())

internal fun reply(status: Int, body: String) =
    MockResponse.Builder().code(status).addHeader("Content-Type", "application/json").body(body).build()

internal fun events(vararg data: String) = MockResponse.Builder()
    .addHeader("Content-Type", "text/event-stream")
    .body(data.joinToString("") { "data: $it\r\n\r\n" })
    .build()

internal fun question(text: String = "Why?", page: AiPage? = null) = AiRequest("Be brief.", listOf(AiMessage(true, text)), page)

internal suspend fun failure(block: suspend () -> Unit): AiFailure {
    try {
        block()
    } catch (error: AiException) {
        return error.failure
    }
    fail("No failure")
    return AiFailure(Reason.SERVICE)
}

/** Answers with [answers] in turn; "hang" never ends, and a failure's reason fails. */
internal class FakeProvider(
    override val kind: AiProviderKind = AiProviderKind.CHATGPT,
    override val pageLimit: Int = 1000,
    vararg answers: Any,
) : AiProvider {
    private val answers = ArrayDeque(answers.toList())
    val requests = mutableListOf<AiRequest>()
    val cancelled = CompletableDeferred<Unit>()
    var ready = true
    override var model: String? = null

    override val disclosure get() = NoOnDeviceModel.disclosure

    override suspend fun isReady() = ready

    override fun stream(request: AiRequest): Flow<String> = flow {
        requests += request
        when (val answer = answers.removeFirst()) {
            is Reason -> throw AiException(answer)
            "hang" -> {
                emit("So far")
                try {
                    awaitCancellation()
                } finally {
                    cancelled.complete(Unit)
                }
            }
            else -> {
                emit(answer.toString().take(1))
                emit(answer.toString())
            }
        }
    }
}
