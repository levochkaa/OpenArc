package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import android.text.InputType
import android.view.Gravity
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.core.widget.doAfterTextChanged
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.textStyle
import com.levochkaa.openarc.ui.kit.tintOf
import kotlin.math.max

/** The chat's field with its microphone and Send, which is Stop while an answer comes. */
@SuppressLint("ViewConstructor")
internal class ChatComposer(context: Context, shell: Shell, onError: (String) -> Unit) : FrameLayout(context) {
    var onSend: (String) -> Unit = {}
    var onStop: () -> Unit = {}

    var isAnswering = false
        set(value) {
            if (field == value) return
            field = value
            update()
        }

    /** The most it may take, in pixels; it grows to five lines. */
    fun setMaxHeight(height: Int) {
        val lines = ((height - dp(30)) / input.lineHeight).coerceIn(1, 5)
        if (input.maxLines != lines) input.maxLines = lines
    }

    private val input = EditText(context).apply {
        background = null
        textStyle(TextStyle.BODY)
        setTextColor(Color.WHITE)
        setHintTextColor(0x99EBEBF5.toInt())
        hint = context.getString(R.string.oa_ask_a_follow_up)
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
        minHeight = dp(54)
        maxLines = 5
        gravity = Gravity.CENTER_VERTICAL or Gravity.START
        setPaddingRelative(dp(20), dp(15), dp(4), dp(15))
    }
    private val send = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER
        asButton()
        PressFeedback(this, 0.88f)
    }
    val microphone = DictationButton(context, shell, input, onError)

    private val draft get() = input.text.trim().toString()

    init {
        background = GradientDrawable().apply {
            setColor(0x24FFFFFF)
            cornerRadius = dp(27f)
            setStroke(max(1, dp(0.5f).toInt()), 0x3DFFFFFF)
        }
        minimumHeight = dp(54)
        addView(input, frame(height = WRAP).apply { marginEnd = dp(96) })
        addView(microphone, frame(dp(48), dp(48), Gravity.BOTTOM or Gravity.END).apply {
            marginEnd = dp(48)
            bottomMargin = dp(3)
        })
        addView(send, frame(dp(48), dp(48), Gravity.BOTTOM or Gravity.END).apply {
            marginEnd = dp(3)
            bottomMargin = dp(3)
        })
        input.doAfterTextChanged { update() }
        input.setOnKeyListener { _, code, event ->
            val isSend = code == KeyEvent.KEYCODE_ENTER && (event.isCtrlPressed || event.isMetaPressed)
            if (isSend && event.action == KeyEvent.ACTION_DOWN) submit()
            isSend
        }
        send.setOnClickListener { if (isAnswering) onStop() else submit() }
        update()
    }

    private fun submit() {
        val text = draft
        if (isAnswering || text.isEmpty()) return
        microphone.stop()
        input.text = null
        onSend(text)
    }

    private fun update() {
        send.setImageDrawable(if (isAnswering) stopIcon() else Symbols.drawable(context, "arrow.up.circle.fill", 32f, SymbolWeight.MEDIUM))
        send.imageTintList = if (isAnswering) null else tintOf(Color.WHITE)
        send.contentDescription = context.getString(if (isAnswering) R.string.oa_browser_chat_stop else R.string.oa_send)
        send.isEnabled = isAnswering || draft.isNotEmpty()
        send.alpha = if (send.isEnabled) 1f else 0.4f
    }

    /** The symbol table's stop has no circle to match Send's. */
    private fun stopIcon() = LayerDrawable(arrayOf(rounded(Color.WHITE, dp(14f)), rounded(0xFF2C2C2E.toInt(), dp(2f)))).apply {
        setLayerSize(0, dp(27), dp(27))
        setLayerSize(1, dp(10), dp(10))
        setLayerGravity(1, Gravity.CENTER)
    }
}
