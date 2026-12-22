package com.levochkaa.openarc.data.ai

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.log10
import kotlin.math.sqrt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Speech to text, one session at a time. */
interface VoiceInput {
    interface Listener {
        /** The words heard so far, in place of the ones before. */
        fun onText(text: String)

        /** How loud the microphone is, 0 to 1, many times a second. */
        fun onLevel(level: Float) {}

        /** Listening ended by itself or after [finish]; [failure] is Whisper's, worth telling the person. */
        fun onEnd(failure: AiFailure?)
    }

    /** Whether anything here can turn speech into text. */
    fun isAvailable(): Boolean = true

    /** Starts listening in a BCP 47 [language], or the system's. The app must hold `RECORD_AUDIO` already. */
    fun start(language: String?, listener: Listener)

    /** The person is done speaking: the last words still arrive, then [Listener.onEnd]. */
    fun finish()

    /** Stops at once and calls nothing more; the words heard so far stay with the caller. */
    fun stop()
}

/**
 * The system's speech recognizer, on the device where it can, or OpenAI's Whisper once the person saved a key for it.
 * The manifest needs `RECORD_AUDIO` and a `queries` entry for `android.speech.RecognitionService`. Main thread only.
 */
class Dictation internal constructor(
    private val context: Context,
    private val whisper: Whisper,
    private val scope: CoroutineScope,
) : VoiceInput {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
        .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANT).build())
        .build()
    private var listener: VoiceInput.Listener? = null
    private var recognizer: SpeechRecognizer? = null
    private var recording: Job? = null
    private var isRecording = false

    override fun isAvailable(): Boolean = whisper.key.hint.value != null || isOnDevice() || SpeechRecognizer.isRecognitionAvailable(context)

    override fun start(language: String?, listener: VoiceInput.Listener) {
        if (this.listener != null) return
        this.listener = listener
        val isAllowed = context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
        if (!isAllowed || !isAvailable()) return end(null)
        audio.requestAudioFocus(focus)
        if (whisper.key.hint.value != null) record(language) else recognize(language, isOnDevice())
    }

    override fun finish() {
        isRecording = false
        recognizer?.stopListening()
    }

    override fun stop() {
        listener = null
        release()
    }

    private fun end(failure: AiFailure?) {
        val listener = listener ?: return
        stop()
        listener.onEnd(failure)
    }

    private fun release() {
        isRecording = false
        recording?.cancel()
        recording = null
        recognizer?.destroy()
        recognizer = null
        audio.abandonAudioFocusRequest(focus)
    }

    // MARK: The system's recognizer

    private fun isOnDevice() =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && SpeechRecognizer.isOnDeviceRecognitionAvailable(context)

    private fun recognize(language: String?, onDevice: Boolean) {
        val recognizer = if (onDevice && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
        } else {
            SpeechRecognizer.createSpeechRecognizer(context)
        }
        this.recognizer = recognizer
        recognizer.setRecognitionListener(object : RecognitionListener {
            override fun onPartialResults(results: Bundle) = heard(results)

            override fun onResults(results: Bundle) {
                heard(results)
                end(null)
            }

            override fun onError(error: Int) {
                // The device's own recognizer may lack the language the network one has.
                val isMissing = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
                    (error == SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED || error == SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE)
                if (onDevice && isMissing && SpeechRecognizer.isRecognitionAvailable(context)) {
                    recognizer.destroy()
                    recognize(language, onDevice = false)
                } else {
                    end(null)
                }
            }

            // About -2 dB in silence to 10 dB in speech.
            override fun onRmsChanged(rmsdB: Float) {
                listener?.onLevel(((rmsdB + 2) / 12).coerceIn(0f, 1f))
            }

            override fun onReadyForSpeech(params: Bundle?) = Unit
            override fun onBeginningOfSpeech() = Unit
            override fun onBufferReceived(buffer: ByteArray?) = Unit
            override fun onEndOfSpeech() = Unit
            override fun onEvent(eventType: Int, params: Bundle?) = Unit
        })
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, onDevice)
        if (language != null) intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, language)
        recognizer.startListening(intent)
    }

    private fun heard(results: Bundle) {
        val text = results.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()
        if (!text.isNullOrBlank()) listener?.onText(text)
    }

    // MARK: Whisper

    private fun record(language: String?) {
        isRecording = true
        recording = scope.launch {
            val failure = try {
                val sound = withContext(Dispatchers.IO) { capture() }
                if (sound != null) {
                    val text = whisper.transcribe(sound, language)
                    if (text.isNotEmpty()) listener?.onText(text)
                }
                null
            } catch (error: AiException) {
                ensureActive()
                error.failure
            }
            end(failure)
        }
    }

    /** Records until a pause after speech or [finish]; null when nobody spoke. The sound never touches the disk. */
    @SuppressLint("MissingPermission")
    private suspend fun capture(): ByteArray? = withContext(Dispatchers.IO) {
        val size = maxOf(
            AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT),
            RATE,
        )
        val microphone = AudioRecord(
            MediaRecorder.AudioSource.VOICE_RECOGNITION, RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, size,
        )
        try {
            if (microphone.state != AudioRecord.STATE_INITIALIZED) throw AiException(Reason.SERVICE)
            microphone.startRecording()
            val sound = ByteArrayOutputStream()
            val chunk = ByteArray(RATE / 10)
            val speech = SpeechPause()
            while (isActive && isRecording) {
                val count = microphone.read(chunk, 0, chunk.size)
                if (count <= 0) throw AiException(Reason.SERVICE)
                sound.write(chunk, 0, count)
                val level = soundLevel(chunk, count)
                scope.launch { listener?.onLevel(level) }
                when (speech.hear(level, SystemClock.elapsedRealtime())) {
                    SpeechPause.Verdict.LISTENING -> {}
                    SpeechPause.Verdict.DONE -> break
                    SpeechPause.Verdict.NOTHING_SAID -> return@withContext null
                }
            }
            wav(sound.toByteArray())
        } finally {
            microphone.release()
        }
    }

    internal companion object {
        const val RATE = 16000

        /** The loudness of 16-bit samples, 0 to 1: their RMS on a decibel scale from -50 dB. */
        fun soundLevel(samples: ByteArray, count: Int): Float {
            val values = ByteBuffer.wrap(samples, 0, count).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
            var sum = 0.0
            val length = values.remaining()
            while (values.hasRemaining()) values.get().toDouble().let { sum += it * it }
            val rms = sqrt(sum / maxOf(length, 1)) / 32768
            return ((20 * log10(maxOf(rms, 0.00001)) + 50) / 50).toFloat().coerceIn(0f, 1f)
        }

        fun wav(samples: ByteArray): ByteArray = ByteBuffer.allocate(44 + samples.size).order(ByteOrder.LITTLE_ENDIAN).run {
            put("RIFF".toByteArray()).putInt(36 + samples.size).put("WAVEfmt ".toByteArray())
            putInt(16).putShort(1).putShort(1).putInt(RATE).putInt(RATE * 2).putShort(2).putShort(16)
            put("data".toByteArray()).putInt(samples.size).put(samples)
            array()
        }
    }
}

/** When a recording has what it needs: speech, then a pause; or nothing said for a while; or a long monologue. */
internal class SpeechPause {
    enum class Verdict { LISTENING, DONE, NOTHING_SAID }

    private var hasSpeech = false
    private var started: Long? = null
    private var quietSince: Long? = null

    fun hear(level: Float, now: Long): Verdict {
        val elapsed = now - (started ?: now.also { started = it })
        if (elapsed >= 60_000) return if (hasSpeech) Verdict.DONE else Verdict.NOTHING_SAID
        if (level >= 0.45f) {
            hasSpeech = true
            quietSince = null
            return Verdict.LISTENING
        }
        if (!hasSpeech) return if (elapsed >= 8000) Verdict.NOTHING_SAID else Verdict.LISTENING
        if (level >= 0.3f) return Verdict.LISTENING
        val quiet = now - (quietSince ?: now.also { quietSince = it })
        return if (quiet >= 1300) Verdict.DONE else Verdict.LISTENING
    }
}
