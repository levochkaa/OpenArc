package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.util.Locale
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.MultipartBody
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/** OpenAI's Whisper with the person's own OpenAI key. With no key saved, dictation uses the system's recognizer. */
class Whisper internal constructor(
    secrets: SecretStore,
    private val client: OkHttpClient,
    private val address: String = "https://api.openai.com/v1",
) {
    val key = ApiKey(secrets, "openai")

    val disclosure = AiDisclosure(
        AiDisclosure.Payer.OPENAI_KEY,
        AiDisclosure.DataUse.OPENAI_API,
        accountUrl = "https://platform.openai.com/api-keys",
        termsUrl = "https://openai.com/policies/",
    )

    /** The words in a WAV recording. [language] is a BCP 47 tag; null lets Whisper tell. */
    suspend fun transcribe(recording: ByteArray, language: String?): String {
        val key = key.value() ?: throw AiException(Reason.NOT_READY)
        val form = MultipartBody.Builder().setType(MultipartBody.FORM)
            .addFormDataPart("model", "whisper-1")
            .addFormDataPart("response_format", "json")
        val code = language?.let { Locale.forLanguageTag(it).language }
        if (!code.isNullOrEmpty()) form.addFormDataPart("language", code)
        form.addFormDataPart("file", "dictation.wav", recording.toRequestBody("audio/wav".toMediaType()))
        val reply = client.send(
            Request.Builder().url("$address/audio/transcriptions")
                .header("Authorization", "Bearer $key")
                .post(form.build())
                .build(),
        )
        val text = parseObject(reply.body).text("text")
        if (reply.status == 200 && text != null) return text.trim()
        val failure = ChatGpt.failure(reply).failure
        throw AiException(if (reply.status == 401) failure.copy(reason = Reason.WRONG_KEY) else failure)
    }
}
