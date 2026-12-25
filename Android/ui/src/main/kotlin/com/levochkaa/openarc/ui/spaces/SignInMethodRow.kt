package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.view.Gravity
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import androidx.core.view.isVisible
import com.levochkaa.openarc.data.AccountProvider
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf

/** One way to sign in: its mark, its name over the address it uses, and Connect or Disconnect. */
@SuppressLint("ViewConstructor")
internal class SignInMethodRow(context: Context, provider: AccountProvider) : LinearLayout(context) {
    val name: String = when (provider) {
        AccountProvider.APPLE -> "Apple"
        AccountProvider.GOOGLE -> "Google"
        AccountProvider.GITHUB -> "GitHub"
        AccountProvider.EMAIL -> context.getString(R.string.oa_email)
    }
    private val detail = context.text(TextStyle.FOOTNOTE, "") { it.secondaryLabel }
    private val button = context.text(TextStyle.BODY, "") { it.blue }.apply {
        gravity = Gravity.CENTER
        minimumHeight = dp(48)
        padding(dp(8), dp(8))
        asButton()
        themed { background = pressable(it.pressed, rounded(-1, dp(8f))) }
    }

    init {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(60)
        setPaddingRelative(dp(16), dp(6), dp(8), dp(6))
        val icon = ImageView(context).apply { importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO }
        themed {
            if (provider == AccountProvider.EMAIL) {
                icon.setImageDrawable(Symbols.drawable(context, "envelope.fill", 17f))
                icon.imageTintList = tintOf(it.label)
            } else {
                icon.setImageDrawable(ProviderLogo(context, provider, it.label))
            }
        }
        addView(icon, linear(dp(22), dp(22)).apply { marginEnd = dp(14) })
        val text = context.column {
            addView(context.text(TextStyle.BODY, name) { it.label }, linear())
            addView(detail, linear().apply { topMargin = dp(2) })
        }
        addView(text, LayoutParams(0, WRAP, 1f).apply { marginEnd = dp(8) })
        addView(button, linear(WRAP))
    }

    fun show(text: String?, action: Int? = null, isEnabled: Boolean = true, onClick: () -> Unit = {}) {
        detail.text = text
        detail.isVisible = text != null
        button.isVisible = action != null
        if (action == null) return
        button.setText(action)
        button.contentDescription = "${context.getString(action)}, $name"
        button.isEnabled = isEnabled
        button.alpha = if (isEnabled) 1f else 0.4f
        button.setOnClickListener { onClick() }
    }
}
