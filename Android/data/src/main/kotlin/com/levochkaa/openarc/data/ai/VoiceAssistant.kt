package com.levochkaa.openarc.data.ai

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resume

/** Reads answers aloud. */
interface VoiceOutput {
    /** Returns when the text is said, or at once when nothing can say it in the BCP 47 [language]. Cancelling stops the voice. */
    suspend fun speak(text: String, language: String)

    fun release()
}

/**
 * A spoken conversation: it listens, asks the model, reads the answer aloud and listens again. It uses the on-device
 * model with the page as context. Without one it asks the cloud provider the person chose for the chat, and tells it
 * nothing about the page: speaking is not a request to send the page. With neither, the question becomes a search.
 * Main thread only.
 */
class VoiceAssistant internal constructor(
    private val input: VoiceInput,
    private val output: VoiceOutput,
    private val scope: CoroutineScope,
    private val device: AiProvider,
    private val cloud: () -> AiProvider,
) {
    enum class Phase { LISTENING, THINKING, SPEAKING }

    interface Listener {
        fun onPhase(phase: Phase)

        /** The words to show: what is being heard, then the answer. */
        fun onText(text: String)

        fun onLevel(level: Float)

        /** The model answered with what [onText] shows. */
        fun onAnswer(text: String, answeredBy: String) = Unit

        /** Nothing here can answer: search the web for what was said. The conversation is over. */
        fun onSearch(question: String)

        /** Listening ended with nothing heard. [failure] says why when it was not silence. */
        fun onFinish(failure: AiFailure?)
    }

    private var listener: Listener? = null
    private var phase = Phase.LISTENING
    private var language = ""
    private var apology = ""
    private var page: AiPage? = null
    private var talk = emptyList<AiMessage>()
    private var heard = ""
    private var silence: Job? = null
    private var answer: Job? = null

    /**
     * Starts listening and answering in a BCP 47 [language]. [page] is the page on screen, null for none; [apology]
     * is said when the model fails ("Sorry, I can’t answer that.").
     */
    fun start(page: AiPage?, language: String, apology: String, listener: Listener) {
        if (this.listener != null) return
        this.listener = listener
        this.page = page
        this.language = language
        this.apology = apology
        talk = emptyList()
        listen()
    }

    /** False when nothing on this phone can hear a question. */
    fun isAvailable(): Boolean = input.isAvailable()

    /** Ends listening, thinking and speaking. Call it when the app leaves the screen, too. */
    fun stop() {
        listener = null
        silence?.cancel()
        answer?.cancel()
        input.stop()
        output.release()
    }

    private fun enter(phase: Phase) {
        this.phase = phase
        listener?.onPhase(phase)
    }

    private fun listen() {
        heard = ""
        enter(Phase.LISTENING)
        input.start(
            language,
            object : VoiceInput.Listener {
                override fun onText(text: String) {
                    if (phase != Phase.LISTENING) return
                    heard = text
                    listener?.onText(text)
                    silence?.cancel()
                    silence = scope.launch {
                        delay(SILENCE)
                        ask()
                    }
                }

                override fun onLevel(level: Float) {
                    listener?.onLevel(level)
                }

                override fun onEnd(failure: AiFailure?) = ask(failure)
            },
        )
    }

    private fun ask(failure: AiFailure? = null) {
        if (listener == null || phase != Phase.LISTENING) return
        val question = heard.trim()
        enter(Phase.THINKING)
        silence?.cancel()
        input.stop()
        if (question.isEmpty()) return finish { it.onFinish(failure) }
        answer = scope.launch {
            val provider = provider() ?: return@launch finish { it.onSearch(question) }
            val messages = talk + AiMessage(true, question)
            val isLocal = provider.kind == AiProviderKind.ON_DEVICE
            var text = ""
            var isAnswer = true
            try {
                val request = AiRequest(instructions(language), messages, page.takeIf { isLocal }?.trimmed(PAGE_LIMIT))
                provider.answer(request).collect { text = it }
                talk = messages + AiMessage(false, text)
            } catch (_: AiException) {
                ensureActive()
                text = apology
                isAnswer = false
            }
            listener?.onText(text)
            if (isAnswer) listener?.onAnswer(text, provider.signature)
            enter(Phase.SPEAKING)
            output.speak(text, language)
            listen()
        }
    }

    private suspend fun provider(): AiProvider? = when {
        device.isReady() -> device
        page?.isPrivate == true -> null
        else -> cloud().takeIf { it.kind != AiProviderKind.ON_DEVICE && it.isReady() }
    }

    private fun finish(tell: (Listener) -> Unit) {
        val listener = listener ?: return
        this.listener = null
        output.release()
        tell(listener)
    }

    private companion object {
        /** How long the words have to stop before the question counts as asked. */
        const val SILENCE = 1200L
        const val PAGE_LIMIT = 6000

        /** They name the language: next to an English page a small model does not keep to the question's. */
        fun instructions(language: String) = "You are the voice assistant of the OpenArc web browser. Your answers are read aloud, " +
            "so answer in one to three short spoken sentences, without lists, markdown, links or emoji. Always answer in " +
            "${languageName(language)}, whatever language the page is in. If there is a web page, it is the one the user is looking at: answer questions about it " +
            "from its text."
    }
}

/** The system's text to speech, with other sound quieter while it talks. */
internal class SystemVoice(private val context: Context) : VoiceOutput {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val attributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ASSISTANT)
        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
        .build()
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
        .setAudioAttributes(attributes)
        .build()
    private var engine: TextToSpeech? = null

    override suspend fun speak(text: String, language: String) {
        val engine = engine ?: connect() ?: return
        engine.setAudioAttributes(attributes)
        // Without a voice for the language the last one would read it. The answer stays on screen instead.
        if (engine.setLanguage(Locale.forLanguageTag(language)) < TextToSpeech.LANG_AVAILABLE) return
        audio.requestAudioFocus(focus)
        try {
            suspendCancellableCoroutine { continuation ->
                val done = { if (continuation.isActive) continuation.resume(Unit) }
                engine.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                    override fun onStart(utteranceId: String?) = Unit
                    override fun onDone(utteranceId: String?) = done()

                    @Deprecated("Deprecated in Java")
                    override fun onError(utteranceId: String?) = done()
                    override fun onError(utteranceId: String?, errorCode: Int) = done()
                })
                continuation.invokeOnCancellation { engine.stop() }
                if (engine.speak(text, TextToSpeech.QUEUE_FLUSH, Bundle(), "answer") != TextToSpeech.SUCCESS) done()
            }
        } finally {
            audio.abandonAudioFocusRequest(focus)
        }
    }

    override fun release() {
        engine?.shutdown()
        engine = null
    }

    private suspend fun connect(): TextToSpeech? = suspendCancellableCoroutine { continuation ->
        var created: TextToSpeech? = null
        created = TextToSpeech(context) { status ->
            engine = created.takeIf { status == TextToSpeech.SUCCESS }
            if (continuation.isActive) continuation.resume(engine)
        }
    }
}
