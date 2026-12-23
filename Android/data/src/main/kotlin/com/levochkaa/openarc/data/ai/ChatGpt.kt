package com.levochkaa.openarc.data.ai

import android.os.SystemClock
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.FlowCollector
import kotlinx.coroutines.flow.flow
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import okhttp3.OkHttpClient
import okhttp3.Request

/** ChatGPT on the person's own plan, through OpenAI's Responses API. */
class ChatGpt internal constructor(
    val account: ChatGptAccount,
    private val client: OkHttpClient,
    private val address: String = ChatGptAccount.RESOURCE,
) : AiProvider {
    private class Choice(val model: String, val time: Long)

    @Volatile
    private var choice: Choice? = null

    @Volatile
    override var model: String? = null
        private set

    override val kind = AiProviderKind.CHATGPT
    override val pageLimit = 32000
    override val disclosure = AiDisclosure(
        accountUrl = "https://chatgpt.com/#settings",
        termsUrl = "https://openai.com/policies/privacy-policy/",
    )

    override suspend fun isReady() = account.state.value.isSignedIn

    override fun stream(request: AiRequest): Flow<String> = flow {
        val rendered = request.rendered()
        val key = account.token()
        try {
            answer(rendered, key)
        } catch (error: AiException) {
            if (error.failure.status != 401) throw error
            answer(rendered, account.token(rejected = key))
        }
    }

    internal fun forgetModel() {
        choice = null
    }

    /** Tries the lightest models the plan has, in order, until one takes the request. */
    private suspend fun FlowCollector<String>.answer(request: AiRequest, key: String) {
        val models = models(key)
        for ((index, model) in models.withIndex()) {
            try {
                answer(request, key, model)
                choice = Choice(model, SystemClock.elapsedRealtime())
                return
            } catch (error: AiException) {
                val failure = error.failure
                if (failure.status != 0) choice = null
                val isRefused = failure.status in setOf(400, 404) && failure.reason != Reason.TOO_LONG
                if (!isRefused || index == models.lastIndex) throw error
            }
        }
    }

    private suspend fun FlowCollector<String>.answer(request: AiRequest, key: String, model: String) {
        val call = Request.Builder().url("$address/responses")
            .header("Authorization", "Bearer $key")
            .post(body(request, model).toBody())
            .build()
        this@ChatGpt.model = model
        val answer = StringBuilder()
        var isFinished = false
        client.serverEvents(call, ::failure).collect { event ->
            when (event.text("type")) {
                "response.output_text.delta", "response.refusal.delta" -> {
                    answer.append(event.text("delta").orEmpty())
                    emit(answer.toString())
                }
                "response.completed", "response.incomplete" -> isFinished = true
                "response.failed" -> throw streamFailure(event.at("response").at("error").text("code"))
                "error" -> throw streamFailure(event.text("code") ?: event.at("error").text("code"))
            }
        }
        if (!isFinished) throw noNetwork()
        if (answer.isEmpty()) throw AiException(Reason.SERVICE)
    }

    private suspend fun models(key: String): List<String> {
        choice?.let { if (SystemClock.elapsedRealtime() - it.time < CHOICE_LIFETIME) return listOf(it.model) }
        val list = Request.Builder().url("$address/models").header("Authorization", "Bearer $key").build()
        val reply = try {
            client.send(list)
        } catch (_: AiException) {
            return FALLBACK_MODELS
        }
        if (reply.status == 401) throw failure(reply)
        return rank(reply.body).take(3).ifEmpty { FALLBACK_MODELS }
    }

    internal companion object {
        private const val CHOICE_LIFETIME = 30 * 60 * 1000L
        private val FALLBACK_MODELS = listOf("gpt-6-luna", "gpt-6.1-terra")
        private val lightest = listOf("luna", "nano", "mini", "terra")
        private val notForChat = listOf("audio", "image", "realtime", "transcribe", "tts")

        fun body(request: AiRequest, model: String): JsonObject = buildJsonObject {
            put("model", model)
            putJsonArray("input") {
                for (message in request.messages) {
                    add(
                        buildJsonObject {
                            put("role", if (message.isUser) "user" else "assistant")
                            put("content", message.text)
                        },
                    )
                }
            }
            put("instructions", request.instructions)
            put("stream", true)
            put("store", false)
        }

        /** The plan's chat models, the lightest first and the newest first among equals. */
        fun rank(list: String): List<String> {
            val body = parseObject(list)
            return body.list("data").ifEmpty { body.list("models") }
                .filter { it.text("visibility") != "hide" }
                .mapNotNull { it.text("id") ?: it.text("slug") }
                .filter { name -> name.startsWith("gpt-") && notForChat.none { it in name } }
                .sortedWith(compareBy(::weight).thenByDescending(::sortKey))
        }

        private fun weight(name: String) = lightest.indexOfFirst { it in name }.let { if (it < 0) lightest.size else it }

        /** Numbers compare by value: gpt-6.10 is newer than gpt-6.9. */
        private fun sortKey(name: String) = Regex("\\d+").replace(name) { it.value.padStart(12, '0') }

        fun failure(reply: Reply): AiException {
            val error = parseObject(reply.body).at("error")
            val code = error.text("code").orEmpty()
            val reason = when {
                reply.status == 401 -> Reason.SIGN_IN_REQUIRED
                code == "unsupported_country_region_territory" -> Reason.REGION_NOT_SUPPORTED
                code == "context_length_exceeded" || reply.status == 413 -> Reason.TOO_LONG
                reply.status == 403 -> Reason.ACCESS_DENIED
                reply.status == 404 -> Reason.MODEL_UNAVAILABLE
                reply.status == 429 -> Reason.LIMIT_REACHED
                reply.status == 503 || reply.status == 504 -> Reason.BUSY
                else -> Reason.SERVICE
            }
            val message = error.text("message").orEmpty().take(300)
            return AiException(AiFailure(reason, reply.status, message, reply.retryAfterSeconds))
        }

        private fun streamFailure(code: String?) = AiException(
            when (code) {
                "rate_limit_exceeded", "insufficient_quota" -> Reason.LIMIT_REACHED
                "context_length_exceeded" -> Reason.TOO_LONG
                "server_is_overloaded" -> Reason.BUSY
                else -> Reason.SERVICE
            },
        )
    }
}
