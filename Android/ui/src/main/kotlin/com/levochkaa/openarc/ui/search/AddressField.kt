package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.text.Editable
import android.text.InputFilter
import android.text.InputType
import android.text.TextWatcher
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.themed

/**
 * A text field that shows the rest of what is being typed, on a plate and with no caret. The next keystroke replaces
 * it, Delete removes it, and Go, a tap or an arrow keeps it.
 *
 * The rest is drawn after the text and not put into it, so the keyboard never sees it: a suffix in the text breaks the
 * composing of every keyboard that composes.
 */
@SuppressLint("AppCompatCustomView", "ViewConstructor")
internal class AddressField(context: Context) : EditText(context) {
    /** The person or dictation changed the text. */
    var onEdit: () -> Unit = {}

    /** Delete in an empty field. */
    var onDeleteEmpty: () -> Unit = {}
    var onGo: () -> Unit = {}

    /** The Tab key; false leaves it to the system. */
    var onTab: () -> Boolean = { false }

    /** The up (-1) and down (1) keys. */
    var onArrow: (Int) -> Boolean = { false }

    var completion: String? = null
        private set(value) {
            if (field == value) return
            field = value
            isCursorVisible = value == null
            invalidate()
        }

    /** The last edit took text away, so nothing is filled in after it. */
    var lastEditDeleted = false
        private set

    /** The list's wheel draws its own texts here meanwhile. */
    var isTextHidden = false
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    /** The keyboard learns nothing from a private search. */
    var isPrivate = false
        set(value) {
            if (field == value) return
            field = value
            imeOptions = OPTIONS or if (value) EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING else 0
            if (isFocused) keyboard?.restartInput(this)
        }

    private val plate = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x4D6982FF }
    private var lastTyped = ""
    private var isWriting = false
    private var isInBatch = false
    private var hasEditInBatch = false
    private val keyboard: InputMethodManager? get() = context.getSystemService(InputMethodManager::class.java)

    val typedText: String get() = text.toString()

    /** The caret is at the end with nothing selected, or the field is not being edited. */
    val isTypingAtEnd: Boolean get() = !isFocused || selectionStart == length() && selectionEnd == length()

    /**
     * A keyboard is turning letters into characters: what stands in the text is not what will be typed, and Enter picks
     * a candidate. A Latin or Cyrillic keyboard composes what it means to type.
     */
    val isConverting: Boolean
        get() {
            val start = BaseInputConnection.getComposingSpanStart(text)
            val end = BaseInputConnection.getComposingSpanEnd(text)
            return start in 0..<end && (convertsText || text.substring(start, end).any { it.code in EAST_ASIAN })
        }

    /** Not every keyboard names its language, and pinyin composes in Latin letters. */
    private val convertsText: Boolean
        get() = keyboard?.currentInputMethodSubtype?.languageTag?.substringBefore('-') in CONVERTING

    init {
        background = null
        setPadding(0, 0, 0, 0)
        includeFontPadding = false
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        isSingleLine = true
        imeOptions = OPTIONS
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        // An address reads left to right in every interface language, and its completion follows it.
        textAlignment = TEXT_ALIGNMENT_TEXT_START
        textDirection = TEXT_DIRECTION_FIRST_STRONG
        themed { font(19f) }
        setTextColor(-1)
        setHintTextColor(0x73FFFFFF)
        highlightColor = 0x597287F2
        textCursorDrawable = rounded(CARET, dp(1f)).apply { setSize(dp(2), 0) }
        for (handle in listOf(textSelectHandle, textSelectHandleLeft, textSelectHandleRight)) handle?.setTint(CARET)
        // A pasted text of many lines is one query.
        filters = arrayOf(InputFilter { source, start, end, _, _, _ ->
            val part = source.subSequence(start, end)
            if (part.none { it == '\n' || it == '\r' }) null else part.toString().replace(LINES, " ")
        })
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(text: CharSequence, start: Int, count: Int, after: Int) {}

            override fun onTextChanged(text: CharSequence, start: Int, before: Int, count: Int) {}

            override fun afterTextChanged(text: Editable) {
                if (isWriting) return
                if (isInBatch) hasEditInBatch = true else noteEdit(text)
            }
        })
        setOnEditorActionListener { _, _, event ->
            // A real Enter comes twice, down and up, and is the keyboard's while it converts. Left alone it moves the focus on.
            if (event != null && (event.action != KeyEvent.ACTION_DOWN || isConverting)) return@setOnEditorActionListener true
            keepCompletion()
            onGo()
            true
        }
    }

    /**
     * A keyboard may replace a letter by taking it away and typing it again with the next one. Only what is left after
     * both counts: the first half alone reads as Delete.
     */
    override fun onBeginBatchEdit() {
        super.onBeginBatchEdit()
        isInBatch = true
    }

    override fun onEndBatchEdit() {
        super.onEndBatchEdit()
        isInBatch = false
        if (!hasEditInBatch) return
        hasEditInBatch = false
        noteEdit(text)
    }

    private fun noteEdit(text: Editable) {
        val new = text.toString()
        // A keyboard catching up with keys the field took by itself sends the same text again.
        if (new == lastTyped) return
        if (completion != null && new.length < lastTyped.length && lastTyped.startsWith(new)) {
            // Delete takes away the filled-in part and not the typed text.
            completion = null
            isWriting = true
            text.replace(0, text.length, lastTyped)
            isWriting = false
            keyboard?.restartInput(this)
            lastEditDeleted = true
        } else {
            completion = null
            lastEditDeleted = new.length < lastTyped.length
            lastTyped = new
        }
        onEdit()
    }

    /** Shows [suffix] after the typed text; null takes it away. */
    fun showCompletion(suffix: String?) {
        completion = suffix?.ifEmpty { null }
    }

    /** Makes the filled-in part ordinary text. */
    fun keepCompletion() {
        val suffix = completion ?: return
        completion = null
        isWriting = true
        text.append(suffix)
        isWriting = false
        lastTyped = typedText
    }

    /** Replaces the whole text without counting as an edit. */
    fun replaceText(value: String) {
        completion = null
        lastTyped = value
        if (value == typedText) return
        isWriting = true
        setText(value)
        setSelection(length())
        isWriting = false
    }

    override fun onSelectionChanged(start: Int, end: Int) {
        super.onSelectionChanged(start, end)
        // The space bar's trackpad moved the caret off the end.
        if (completion != null && !isWriting && (start != end || start != length())) keepCompletion()
    }

    @SuppressLint("ClickableViewAccessibility") // The touch goes on to the field.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) keepCompletion()
        return super.onTouchEvent(event)
    }

    override fun onKeyDown(code: Int, event: KeyEvent): Boolean {
        when (code) {
            KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_MOVE_END, KeyEvent.KEYCODE_DPAD_LEFT -> if (completion != null) {
                keepCompletion()
                setSelection(length())
                return true
            }
            KeyEvent.KEYCODE_TAB -> {
                if (onTab()) return true
                if (completion != null) {
                    keepCompletion()
                    setSelection(length())
                    return true
                }
            }
            KeyEvent.KEYCODE_DPAD_UP -> if (onArrow(-1)) return true
            KeyEvent.KEYCODE_DPAD_DOWN -> if (onArrow(1)) return true
            KeyEvent.KEYCODE_DEL -> if (length() == 0) onDeleteEmpty()
        }
        return super.onKeyDown(code, event)
    }

    override fun onTextContextMenuItem(id: Int): Boolean =
        super.onTextContextMenuItem(if (id == android.R.id.paste) android.R.id.pasteAsPlainText else id)

    override fun onCreateInputConnection(info: EditorInfo): InputConnection? {
        val connection = super.onCreateInputConnection(info) ?: return null
        // An address field would open these keyboards on their Latin letters.
        if (convertsText) info.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        return object : InputConnectionWrapper(connection, false) {
            override fun deleteSurroundingText(before: Int, after: Int): Boolean {
                if (length() == 0 && before > 0) onDeleteEmpty()
                return super.deleteSurroundingText(before, after)
            }
        }
    }

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        completion?.let { info.text = typedText + it }
    }

    override fun onDraw(canvas: Canvas) {
        if (isTextHidden) return
        completion?.let { drawCompletion(canvas, it) }
        super.onDraw(canvas)
    }

    private fun drawCompletion(canvas: Canvas, suffix: String) {
        val layout = layout ?: return
        val x = totalPaddingLeft + layout.getPrimaryHorizontal(length())
        val y = baseline.toFloat()
        val width = paint.measureText(suffix)
        val metrics = paint.fontMetrics
        canvas.drawRoundRect(x, y + metrics.ascent, x + width, y + metrics.descent, dp(3f), dp(3f), plate)
        paint.color = currentTextColor
        canvas.drawText(suffix, x, y, paint)
    }

    companion object {
        const val CARET = 0xFF7287F2.toInt()
        private const val OPTIONS =
            EditorInfo.IME_ACTION_GO or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
        private val CONVERTING = setOf("zh", "ja", "ko", "yue")
        /** Kana, bopomofo, hangul and the characters between them. */
        private val EAST_ASIAN = 0x2E80..0xD7FF
        private val LINES = Regex("[\\r\\n]+")
    }
}
