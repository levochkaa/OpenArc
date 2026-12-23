package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject
import okhttp3.OkHttpClient
import okhttp3.Request

data class GeminiModel(val id: String, val name: String)

/**
 * Google's Gemini with the person's own Google AI Studio key. Requests go from the phone straight to Google.
 * https://ai.google.dev/api/generate-content
 */
class Gemini internal constructor(
    secrets: SecretStore,
    settings: Settings,
    private val client: OkHttpClient,
    private val address: String = "https://generativelanguage.googleapis.com/v1beta",
) : AiProvider {
    private val key = ApiKey(secrets, "gemini")
    private val chosen = settings.text("BrowserMobileSettings.geminiModel", "")
    private val loaded = MutableStateFlow<List<GeminiModel>>(emptyList())

    /** `…a1b2` while a key is saved; the rest of it is never shown again. */
    val keyHint: StateFlow<String?> get() = key.hint

    /** The models the key can chat with, once [loadModels] or [saveKey] read them. */
    val models: StateFlow<List<GeminiModel>> = loaded.asStateFlow()

    /** The person's choice; empty while OpenArc picks. */
    val chosenModel: String get() = chosen.value

    /** The model that answers: the person's choice, else [DEFAULT_MODEL] or the nearest the key has. */
    val model: String get() = chosen.value.ifEmpty { defaultModel(loaded.value) }

    override val kind = AiProviderKind.GEMINI
    override val pageLimit = 32000
    override val disclosure = AiDisclosure(
        AiDisclosure.Payer.GEMINI_KEY,
        AiDisclosure.DataUse.GOOGLE_FREE_OR_PAID,
        accountUrl = "https://aistudio.google.com/usage",
        termsUrl = "https://ai.google.dev/gemini-api/terms",
    )

    override suspend fun isReady() = key.hint.value != null

    /**
     * Checks a key with Google and saves it when it is accepted. Google checks only that the key exists: an account
     * without a free tier or billing still fails at the first question. Returns what kept it from being saved here.
     */
    suspend fun saveKey(value: String): KeyProblem? {
        val trimmed = value.trim()
        if (!ApiKey.isPlausible(trimmed)) return KeyProblem.NOT_A_KEY
        val found = models(trimmed)
        key.save(trimmed)?.let { return it }
        loaded.value = found
        return null
    }

    fun removeKey() {
        key.remove()
        loaded.value = emptyList()
        chosen.value = ""
    }

    /** Reads the key's models again. */
    suspend fun loadModels() {
        loaded.value = models(key.value() ?: throw AiException(Reason.NOT_READY))
    }

    /** Empty goes back to the default. */
    fun chooseModel(id: String) {
        chosen.value = id
    }

    override fun stream(request: AiRequest): Flow<String> = flow {
        val key = key.value() ?: throw AiException(Reason.NOT_READY)
        val call = request("/models/$model:streamGenerateContent?alt=sse", key)
            .post(body(request.rendered(), model).toBody())
            .build()
        val answer = StringBuilder()
        var isFinished = false
        client.serverEvents(call, ::failure).collect { event ->
            event.at("error")?.let { throw failure(Reply(it.text("code")?.toIntOrNull() ?: 500, event.toString(), 0)) }
            if (event.at("promptFeedback").text("blockReason") != null) throw AiException(Reason.BLOCKED)
            val candidate = event.list("candidates").firstOrNull()
            val text = candidate.at("content").list("parts")
                .filter { it.text("thought") != "true" }
                .joinToString("") { it.text("text").orEmpty() }
            if (text.isNotEmpty()) emit(answer.append(text).toString())
            when (candidate.text("finishReason")) {
                null -> {}
                "STOP", "MAX_TOKENS" -> isFinished = true
                "OTHER", "MALFORMED_RESPONSE" -> throw AiException(Reason.SERVICE)
                else -> throw AiException(Reason.BLOCKED)
            }
        }
        if (!isFinished) throw noNetwork()
        if (answer.isEmpty()) throw AiException(Reason.SERVICE)
    }

    private suspend fun models(key: String): List<GeminiModel> {
        val reply = client.send(request("/models?pageSize=1000", key).build())
        if (reply.status != 200) throw failure(reply)
        return parseObject(reply.body).list("models").mapNotNull(::chatModel)
    }

    private fun request(path: String, key: String) = Request.Builder().url(address + path).header("x-goog-api-key", key)

    internal companion object {
        /** Free on every key that has a free tier, and quick. */
        const val DEFAULT_MODEL = "gemini-helium"

        private val notForChat = listOf(
            "image", "banana", "audio", "live", "tts", "transcribe", "translate", "embedding", "robotics", "decision",
            "computer-use", "omni",
        )

        fun defaultModel(models: List<GeminiModel>): String {
            val ids = models.map { it.id }
            return ids.find { it == DEFAULT_MODEL }
                ?: ids.find { "helium" in it }
                ?: ids.find { "flash-lite" in it }
                ?: ids.find { "flash" in it }
                ?: ids.firstOrNull()
                ?: DEFAULT_MODEL
        }

        private fun chatModel(model: JsonElement): GeminiModel? {
            val id = model.text("name")?.removePrefix("models/") ?: return null
            val methods = model.list("supportedGenerationMethods").map { it.jsonPrimitive.contentOrNull }
            if ("generateContent" !in methods || !id.startsWith("gemini-") || notForChat.any { it in id }) return null
            return GeminiModel(id, model.text("displayName") ?: id)
        }

        fun body(request: AiRequest, model: String): JsonObject = buildJsonObject {
            putJsonObject("systemInstruction") { parts(request.instructions) }
            putJsonArray("contents") {
                for (message in request.messages) {
                    add(
                        buildJsonObject {
                            put("role", if (message.isUser) "user" else "model")
                            parts(message.text)
                        },
                    )
                }
            }
            put("store", false)
            // Models before Gemini 3 refuse a level.
            if (!model.startsWith("gemini-2")) {
                putJsonObject("generationConfig") { putJsonObject("thinkingConfig") { put("thinkingLevel", "LOW") } }
            }
        }

        private fun JsonObjectBuilder.parts(text: String) =
            putJsonArray("parts") { add(buildJsonObject { put("text", text) }) }

        fun failure(reply: Reply): AiException {
            val error = parseObject(reply.body).at("error")
            val message = error.text("message").orEmpty()
            val details = error.list("details")
            val isPrecondition = error.text("status") == "FAILED_PRECONDITION"
            val reason = when {
                reply.status == 401 || details.any { it.text("reason") == "API_KEY_INVALID" } -> Reason.WRONG_KEY
                reply.status == 403 && "API key" in message -> Reason.WRONG_KEY
                isPrecondition && "location" in message -> Reason.REGION_NOT_SUPPORTED
                reply.status == 403 || isPrecondition -> Reason.ACCESS_DENIED
                reply.status == 402 -> Reason.PAYMENT_REQUIRED
                reply.status == 404 -> Reason.MODEL_UNAVAILABLE
                reply.status == 429 -> Reason.LIMIT_REACHED
                reply.status == 413 || (reply.status == 400 && "token count" in message) -> Reason.TOO_LONG
                reply.status == 503 || reply.status == 504 -> Reason.BUSY
                else -> Reason.SERVICE
            }
            val delay = details.firstNotNullOfOrNull { it.text("retryDelay") }?.removeSuffix("s")?.toDoubleOrNull()
            val retryAfter = delay?.toLong() ?: reply.retryAfterSeconds
            return AiException(AiFailure(reason, reply.status, message.take(300), retryAfter))
        }
    }
}
