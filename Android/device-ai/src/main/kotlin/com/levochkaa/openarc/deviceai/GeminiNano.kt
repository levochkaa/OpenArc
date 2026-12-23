package com.levochkaa.openarc.deviceai

import android.content.Context
import com.google.mlkit.genai.common.DownloadStatus
import com.google.mlkit.genai.common.FeatureStatus
import com.google.mlkit.genai.common.GenAiException
import com.google.mlkit.genai.common.GenAiException.ErrorCode
import com.google.mlkit.genai.prompt.Candidate
import com.google.mlkit.genai.prompt.Content
import com.google.mlkit.genai.prompt.Feature
import com.google.mlkit.genai.prompt.GenerateContentRequest
import com.google.mlkit.genai.prompt.Generation
import com.google.mlkit.genai.prompt.SystemInstruction
import com.google.mlkit.genai.prompt.TextPart
import com.google.mlkit.genai.prompt.content
import com.levochkaa.openarc.data.ai.AiException
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import com.levochkaa.openarc.data.ai.AiRequest
import com.levochkaa.openarc.data.ai.OnDeviceModel
import com.levochkaa.openarc.data.ai.OnDeviceState
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.onCompletion

/** Gemini Nano in the system's AICore, through ML Kit. */
class GeminiNano(context: Context) : OnDeviceModel {
    private val client by lazy {
        startMlKit(context)
        Generation.getClient()
    }
    private val current = MutableStateFlow<OnDeviceState>(OnDeviceState.Unavailable)

    override val state = current.asStateFlow()

    override suspend fun refresh(): OnDeviceState {
        val status = try {
            client.checkStatus()
        } catch (_: GenAiException) {
            // A device without AICore answers with an error.
            FeatureStatus.UNAVAILABLE
        }
        current.value = when (status) {
            FeatureStatus.AVAILABLE -> OnDeviceState.Ready
            FeatureStatus.DOWNLOADABLE -> OnDeviceState.Downloadable
            // Keep the progress a running download already reports.
            FeatureStatus.DOWNLOADING -> current.value as? OnDeviceState.Downloading ?: OnDeviceState.Downloading(0, 0)
            else -> OnDeviceState.Unavailable
        }
        return current.value
    }

    override suspend fun download() {
        var total = 0L
        client.download()
            .catch { throw failure(it) }
            .onCompletion { error -> if (error != null) current.value = OnDeviceState.Downloadable }
            .collect { status ->
                when (status) {
                    is DownloadStatus.DownloadStarted -> {
                        total = status.bytesToDownload
                        current.value = OnDeviceState.Downloading(0, total)
                    }
                    is DownloadStatus.DownloadProgress ->
                        current.value = OnDeviceState.Downloading(status.totalBytesDownloaded, total)
                    is DownloadStatus.DownloadFailed -> throw failure(status.e)
                    is DownloadStatus.DownloadCompleted -> current.value = OnDeviceState.Ready
                }
            }
    }

    override fun stream(request: AiRequest): Flow<String> = flow {
        if (refresh() != OnDeviceState.Ready) throw AiException(Reason.NOT_READY)
        val prompt = prompt(request.rendered(), hasInstructions = Feature.SYSTEM_PROMPT in client.getAvailableFeatures())
        if (client.countTokens(prompt).totalTokens + ANSWER_TOKENS > client.getTokenLimit()) {
            throw AiException(Reason.TOO_LONG)
        }
        val answer = StringBuilder()
        client.generateContentStream(prompt).collect { response ->
            val candidate = response.candidates.firstOrNull() ?: return@collect
            if (candidate.text.isNotEmpty()) emit(answer.append(candidate.text).toString())
            if (candidate.finishReason == Candidate.FinishReason.OTHER && answer.isEmpty()) {
                throw AiException(Reason.BLOCKED)
            }
        }
        if (answer.isEmpty()) throw AiException(Reason.SERVICE)
    }.catch { throw failure(it) }

    /** Older models take no system instructions: those read them before the first message. */
    private fun prompt(request: AiRequest, hasInstructions: Boolean): GenerateContentRequest {
        val contents = request.messages.mapIndexed { index, message ->
            val text = if (index == 0 && !hasInstructions) "${request.instructions}\n\n${message.text}" else message.text
            content(if (message.isUser) Content.Role.USER else Content.Role.MODEL) { addPart(TextPart(text)) }
        }
        return GenerateContentRequest.Builder(contents).apply {
            if (hasInstructions) systemInstruction = SystemInstruction(request.instructions)
            maxOutputTokens = ANSWER_TOKENS
        }.build()
    }

    private companion object {
        /** The model's limit covers the question and the answer together. */
        const val ANSWER_TOKENS = 1024

        fun failure(error: Throwable): Throwable {
            if (error !is GenAiException) return error
            val reason = when (error.errorCode) {
                ErrorCode.NOT_AVAILABLE, ErrorCode.NOT_SUPPORTED, ErrorCode.FEATURE_NOT_FOUND -> Reason.NOT_READY
                ErrorCode.BUSY -> Reason.BUSY
                ErrorCode.PER_APP_BATTERY_USE_QUOTA_EXCEEDED -> Reason.LIMIT_REACHED
                ErrorCode.BACKGROUND_USE_BLOCKED -> Reason.NOT_ON_SCREEN
                ErrorCode.REQUEST_TOO_LARGE -> Reason.TOO_LONG
                ErrorCode.NOT_ENOUGH_DISK_SPACE -> Reason.NO_SPACE
                ErrorCode.NEEDS_SYSTEM_UPDATE, ErrorCode.AICORE_INCOMPATIBLE -> Reason.UPDATE_REQUIRED
                // Google documents both as the safety check's refusal.
                ErrorCode.REQUEST_PROCESSING_ERROR, ErrorCode.RESPONSE_PROCESSING_ERROR -> Reason.BLOCKED
                else -> Reason.SERVICE
            }
            val wait = error.retryDelay.seconds.takeIf { it > 0 } ?: if (reason == Reason.LIMIT_REACHED) 3600 else 0
            return AiException(AiFailure(reason, error.errorCode, retryAfterSeconds = wait), error)
        }
    }
}
