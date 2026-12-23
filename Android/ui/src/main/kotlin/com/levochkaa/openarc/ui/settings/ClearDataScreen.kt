package com.levochkaa.openarc.ui.settings

import android.content.Context
import android.graphics.Color
import android.view.Gravity
import android.widget.FrameLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.core.view.isInvisible
import androidx.core.view.isVisible
import com.levochkaa.openarc.engine.WebsiteDataKind
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf

/** What to clear, for all sites. The sheet stays until it is done. */
class ClearDataScreen(context: Context, private val shell: Shell) : SettingsList(context) {
    private val engine = shell.services.engine
    private val chosen = WebsiteDataKind.entries.toMutableSet()
    private var isClearing = false
    private var button: ClearButton? = null

    override val title get() = context.getString(R.string.oa_clear_data)

    override val showsClose get() = !isClearing

    override fun canClose() = !isClearing

    override fun ListBuilder.build() {
        section("kinds", footer = context.getString(R.string.oa_openarc_doesnt_store_passwords_the_password_manager_on_this_device_keeps)) {
            for (kind in WebsiteDataKind.entries) {
                val name = when (kind) {
                    WebsiteDataKind.HISTORY -> R.string.oa_clear_history
                    WebsiteDataKind.CACHE -> R.string.oa_clear_cache
                    WebsiteDataKind.SITE_DATA -> R.string.oa_clear_cookies_and_site_data
                }
                val subtitle = if (kind == WebsiteDataKind.SITE_DATA) context.getString(R.string.oa_signs_you_out_of_websites) else null
                add(ListRow.Switch(kind.name, context.getString(name), kind in chosen, subtitle, isEnabled = !isClearing) {
                    if (it) chosen += kind else chosen -= kind
                    button?.isEnabled = chosen.isNotEmpty()
                })
            }
        }
        section("clear") {
            add(ListRow.Custom("clear", isPlain = true) { context -> ClearButton(context, ::start).also { button = it } })
        }
    }

    private fun start() {
        if (isClearing || chosen.isEmpty()) return
        isClearing = true
        button?.isBusy = true
        updateBar()
        reload()
        // Tabs without a page keep theirs in files.
        if (WebsiteDataKind.HISTORY in chosen) {
            shell.workspace.forgetHistory()
            shell.services.thumbnails.clear()
            shell.services.favicons.clear()
        }
        engine.clearWebsiteData(chosen.toSet()) {
            isClearing = false
            dismiss()
        }
    }

    companion object {
        fun show(context: Context, shell: Shell) = Sheet.show(context, ClearDataScreen(context, shell), { context.detent(205f, scaled = 230f) })
    }
}

private class ClearButton(context: Context, onClick: () -> Unit) : FrameLayout(context) {
    private val pill: TextView = context.text(TextStyle.HEADLINE, context.getString(R.string.oa_clear)) { Color.WHITE }.apply {
        gravity = Gravity.CENTER
        minimumHeight = dp(50)
        themed { background = rounded(it.indigo, dp(14f)) }
        asButton()
        setOnClickListener { onClick() }
        PressFeedback(this, 0.97f)
    }
    private val spinner = ProgressBar(context).apply {
        indeterminateTintList = tintOf(Color.WHITE)
        isVisible = false
    }

    var isBusy = false
        set(value) {
            field = value
            pill.isClickable = !value
            pill.setTextColor(if (value) Color.TRANSPARENT else Color.WHITE)
            spinner.isInvisible = !value
        }

    init {
        layoutParams = linear()
        addView(pill, frame(height = com.levochkaa.openarc.ui.kit.WRAP).apply {
            marginStart = dp(16)
            marginEnd = dp(16)
        })
        addView(spinner, frame(dp(24), dp(24), Gravity.CENTER))
    }

    override fun setEnabled(enabled: Boolean) {
        super.setEnabled(enabled)
        pill.isEnabled = enabled
        pill.alpha = if (enabled) 1f else 0.4f
    }
}
