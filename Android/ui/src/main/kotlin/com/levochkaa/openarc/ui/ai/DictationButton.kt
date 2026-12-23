package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.core.graphics.ColorUtils
import androidx.core.widget.doAfterTextChanged
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.VoiceInput
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf

/**
 * The microphone of a text field, 48 dp: red while it listens. What is heard goes after what was typed, and typing
 * stops it.
 */
@SuppressLint("ViewConstructor")
class DictationButton(
    context: Context,
    private val shell: Shell,
    private val field: EditText,
    /** A short reason to show, such as a key OpenAI refused. */
    private val onError: (String) -> Unit,
) : FrameLayout(context) {
    private val dictation = shell.services.ai.dictation()
    private val icon = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
    private val ring = Paint(Paint.ANTI_ALIAS_FLAG)
    private var level = 0f
    private var typed = ""
    private var isWriting = false
    private var isAsking = false

    var isListening = false
        private set(value) {
            if (field == value) return
            field = value
            update()
            onListening?.invoke(value)
        }

    /** Runs when listening starts and ends. */
    var onListening: ((Boolean) -> Unit)? = null

    var idleColor = Color.WHITE
        set(value) {
            field = value
            update()
        }

    private val whenLeft = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) stop() }

    init {
        setWillNotDraw(false)
        minimumWidth = dp(48)
        minimumHeight = dp(48)
        addView(icon, frame())
        asButton()
        setOnClickListener { if (isListening) dictation.finish() else start() }
        PressFeedback(this, 0.88f)
        field.doAfterTextChanged { if (!isWriting) stop() }
        themed { update() }
    }

    fun start() {
        if (isListening || isAsking) return
        if (!dictation.isAvailable()) {
            onError(context.getString(R.string.oa_speech_recognition_isnt_available_on_this_phone))
            return
        }
        isAsking = true
        Microphone.request(context) { isAllowed ->
            isAsking = false
            if (isAllowed && isAttachedToWindow) listen()
        }
    }

    /** Ends at once; the words heard so far stay in the field. */
    fun stop() {
        if (!isListening) return
        dictation.stop()
        isListening = false
    }

    private fun listen() {
        typed = field.text.trim().let { if (it.isEmpty()) "" else "$it " }
        isListening = true
        dictation.start(
            Microphone.language(context, shell.services.settings),
            object : VoiceInput.Listener {
                override fun onText(text: String) = write(typed + text)

                override fun onLevel(level: Float) {
                    this@DictationButton.level = maxOf(level, this@DictationButton.level * 0.85f)
                    invalidate()
                }

                override fun onEnd(failure: AiFailure?) {
                    isListening = false
                    if (failure != null) onError(dictationFailure(context, failure))
                }
            },
        )
    }

    private fun write(text: String) {
        isWriting = true
        field.setText(text)
        field.setSelection(field.length())
        isWriting = false
    }

    private fun update() {
        level = 0f
        val color = if (isListening) Palette.of(true).red else idleColor
        icon.setImageDrawable(Symbols.drawable(context, if (isListening) "waveform" else "mic", 20f, SymbolWeight.REGULAR))
        icon.imageTintList = tintOf(color)
        contentDescription = context.getString(if (isListening) R.string.oa_stop_dictation else R.string.oa_dictate)
        ring.color = ColorUtils.setAlphaComponent(color, 0x33)
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        if (isListening) canvas.drawCircle(width / 2f, height / 2f, dp(14f) + dp(9f) * level, ring)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        context.activity.lifecycle.addObserver(whenLeft)
    }

    override fun onDetachedFromWindow() {
        context.activity.lifecycle.removeObserver(whenLeft)
        stop()
        super.onDetachedFromWindow()
    }
}

/** Why nothing was heard, for a toast. */
internal fun dictationFailure(context: Context, failure: AiFailure) = when (failure.reason) {
    AiFailure.Reason.WRONG_KEY -> context.getString(R.string.oa_openai_didnt_accept_the_key)
    AiFailure.Reason.NO_NETWORK -> context.getString(R.string.oa_browser_max_chatgpt_unreachable)
    AiFailure.Reason.LIMIT_REACHED -> context.getString(R.string.oa_arg_has_reached_its_limit_try_again_later, "Whisper")
    else -> context.getString(R.string.oa_whisper_couldnt_hear_that)
}
