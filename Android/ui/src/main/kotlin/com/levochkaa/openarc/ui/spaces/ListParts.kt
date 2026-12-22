package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.graphics.drawable.Drawable
import android.graphics.drawable.InsetDrawable
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import androidx.core.graphics.drawable.toDrawable
import androidx.core.view.isVisible
import androidx.core.widget.doAfterTextChanged
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.kit.textStyle
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.switcher.Favicons

/** What went wrong, above a list's rows; [retry] is null when trying again would not help. */
internal class Problem(val text: String, val retry: (() -> Unit)? = null)

internal fun ListBuilder.problem(context: Context, problem: Problem?, isEnabled: Boolean) {
    if (problem == null) return
    section("problem") {
        add(ListRow.Item("problem", problem.text, symbol = "exclamationmark.circle"))
        val retry = problem.retry ?: return@section
        add(ListRow.Item("retry", context.getString(R.string.retry), role = ListRow.Role.ACTION, isEnabled = isEnabled) { retry() })
    }
}

/** The site's icon, small in a row's place for one; a gray [fallback] when there is none. */
internal fun Context.pageIcon(favicons: Favicons, url: String, fallback: String = "globe"): Drawable {
    val icon = if (isNight) favicons.iconOnDark(url) else favicons.icon(url)
    return icon?.let { InsetDrawable(it.toDrawable(resources), dp(4)) }
        ?: InsetDrawable(Symbols.drawable(this, fallback, 18f).apply { setTint(Palette.of(this@pageIcon).secondaryLabel) }, dp(4))
}

/** A search field on glass. [onChange] gets the text, no longer than the core takes. */
@SuppressLint("ViewConstructor")
internal class SearchField(context: Context, backdrop: GlassBackdrop, hint: String, onChange: (String) -> Unit) : FrameLayout(context) {
    private val field = EditText(context).apply {
        this.hint = hint
        background = null
        textStyle(TextStyle.BODY)
        themed {
            setTextColor(it.label)
            setHintTextColor(it.secondaryLabel)
        }
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        imeOptions = EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        filters = arrayOf(InputFilter.LengthFilter(256))
        setPadding(0, 0, 0, 0)
        setOnEditorActionListener { _, _, _ ->
            hideKeyboard()
            true
        }
    }
    private val clear = context.symbolButton("xmark.circle.fill", 17f, context.getString(R.string.clear_text), color = { it.secondaryLabel }) {
        field.setText("")
    }.apply { isVisible = false }

    init {
        addView(glass(context, backdrop), frame())
        addView(
            context.row {
                addView(context.symbol("magnifyingglass", 17f) { it.secondaryLabel }, linear(dp(24), dp(24)).apply { marginStart = dp(14) })
                addView(field, linear(0, MATCH, 1f).apply { marginStart = dp(8) })
                addView(clear, linear(dp(48), dp(48)))
            },
            frame(gravity = Gravity.CENTER_VERTICAL),
        )
        field.doAfterTextChanged {
            clear.isVisible = !it.isNullOrEmpty()
            onChange(it.toString())
        }
    }

    fun hideKeyboard() {
        context.window.hideKeyboard()
        field.clearFocus()
    }
}

/** A pane as tall as the bars at the end of a sheet, with half its height for corners. */
internal fun glass(context: Context, source: GlassBackdrop) = GlassView(context).apply {
    backdrop = source
    setCorners(dp(BAR_HEIGHT / 2))
    themed { style = GlassStyle.floating(it.isDark) }
}

/** Bars of one row at the end of a sheet, dp. */
internal const val BAR_HEIGHT = 48f
