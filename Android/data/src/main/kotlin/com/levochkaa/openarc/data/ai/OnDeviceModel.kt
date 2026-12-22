package com.levochkaa.openarc.data.ai

import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flow

sealed interface OnDeviceState {
    /** This device cannot run the model, or its system has not learned about it yet. */
    data object Unavailable : OnDeviceState

    data object Downloadable : OnDeviceState

    /** [total] is 0 while the size is unknown. */
    data class Downloading(val bytes: Long, val total: Long) : OnDeviceState

    data object Ready : OnDeviceState
}

/** The model on the phone. `Android/device-ai` has Gemini Nano; it answers only while the app is on screen. */
interface OnDeviceModel : AiProvider {
    val state: StateFlow<OnDeviceState>

    /** Asks the system again. Call it when a screen that offers the model opens. */
    suspend fun refresh(): OnDeviceState

    /** Downloads the model and returns when it is ready. Call it only after the person agreed. */
    suspend fun download()

    override val kind get() = AiProviderKind.ON_DEVICE

    override val disclosure
        get() = AiDisclosure(
            AiDisclosure.Payer.NOBODY,
            AiDisclosure.DataUse.ON_DEVICE,
            accountUrl = null,
            termsUrl = "https://developers.google.com/ml-kit/genai-terms",
        )

    override val pageLimit get() = 5000

    override suspend fun isReady() = refresh() == OnDeviceState.Ready
}

/** A build or a device without one. */
object NoOnDeviceModel : OnDeviceModel {
    override val state: StateFlow<OnDeviceState> = MutableStateFlow(OnDeviceState.Unavailable)

    override suspend fun refresh() = state.value

    override suspend fun download() = throw AiException(AiFailure.Reason.NOT_READY)

    override fun stream(request: AiRequest): Flow<String> = flow { throw AiException(AiFailure.Reason.NOT_READY) }
}
