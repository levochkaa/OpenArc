package com.levochkaa.openarc.data.ai

import android.content.Context
import com.levochkaa.openarc.data.Settings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient

/**
 * Every AI service of the app, one per process. Nothing here goes to the network until the person asks, and then only
 * to the provider they chose, or to OpenArc when they report an answer. [scope] runs on the main thread. Pass
 * `device-ai`'s `GeminiNano` and `MlKitTranslation`; without them the on-device model and translation report themselves
 * unavailable.
 */
class AiServices(
    private val context: Context,
    settings: Settings,
    private val scope: CoroutineScope,
    val device: OnDeviceModel = NoOnDeviceModel,
    translation: TranslationEngine = NoTranslationEngine,
    secrets: SecretStore = KeystoreSecrets(context),
    client: OkHttpClient = aiHttpClient(),
    /** Made-up ears and voice for the gallery. */
    private val voiceInput: (() -> VoiceInput)? = null,
    private val voiceOutput: (() -> VoiceOutput)? = null,
) {
    val chatGpt = ChatGpt(ChatGptAccount(secrets, client), client)
    val gemini = Gemini(secrets, settings, client)
    val whisper = Whisper(secrets, client)
    val reports = AnswerReports(context, client)
    val translator = PageTranslator(translation, settings)

    /** Page Summaries: an [AiProviderKind.key]. Private tabs always use the on-device model. */
    val summaryProvider = settings.text("BrowserMobileSettings.summaryProvider", AiProviderKind.ON_DEVICE.key)

    /** Who answers in chats: an [AiProviderKind.key]. */
    val chatProvider = settings.text("BrowserMobileSettings.chatProvider", AiProviderKind.CHATGPT.key)

    val summaries = PageSummaries(device) { provider(summaryProvider.value) }
    val chats = ChatStore(ChatFiles(context), scope, device) { provider(chatProvider.value) }

    init {
        chatGpt.account.onSignOut = {
            chatGpt.forgetModel()
            summaries.clear()
            if (summaryProvider.value == AiProviderKind.CHATGPT.key) summaryProvider.value = AiProviderKind.ON_DEVICE.key
        }
        // The Keystore is slow the first time; read it before a screen needs it.
        scope.launch(Dispatchers.IO) {
            chatGpt.account.state
            gemini.keyHint
            whisper.key.hint
        }
    }

    fun provider(kind: AiProviderKind): AiProvider = when (kind) {
        AiProviderKind.ON_DEVICE -> device
        AiProviderKind.CHATGPT -> chatGpt
        AiProviderKind.GEMINI -> gemini
    }

    /** Dictation for one field. */
    fun dictation(): VoiceInput = voiceInput?.invoke() ?: Dictation(context, whisper, scope)

    /** The voice assistant for one window. */
    fun voiceAssistant(): VoiceAssistant =
        VoiceAssistant(dictation(), voiceOutput?.invoke() ?: SystemVoice(context), scope, device) { provider(chatProvider.value) }

    private fun provider(key: String) = provider(AiProviderKind.of(key) ?: AiProviderKind.ON_DEVICE)
}
