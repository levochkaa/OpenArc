package com.levochkaa.openarc.ui.settings

import android.content.Context
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.tips.Tip
import com.levochkaa.openarc.data.tips.TipOutcome
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.activity
import kotlinx.coroutines.launch

/** Settings ▸ Support OpenArc: the one-time tips the store sells. */
class TipJarScreen(context: Context, shell: Shell) : SettingsList(context) {
    private val jar = shell.services.tips
    private var isBuying = false

    override val title get() = context.getString(R.string.oa_support_openarc)
    override val checkName get() = "browser.tips"
    override val changes get() = listOf(jar.tips)

    override fun ListBuilder.build() {
        section(
            "tips", header = context.getString(R.string.oa_one_time_tip),
            footer = context.getString(R.string.oa_openarc_is_free_and_open_source_tips_pay_for_its_development_and_dont_un),
        ) {
            for (tip in jar.tips.value) {
                add(ListRow.Item(tip.size.name.lowercase(), context.getString(tip.size.title), value = tip.price, isEnabled = !isBuying) { buy(tip) })
            }
        }
    }

    /** The store has a name too, but in the system's language and not the one chosen for the app. */
    private val Tip.Size.title
        get() = when (this) {
            Tip.Size.SMALL -> R.string.oa_small_tip
            Tip.Size.MEDIUM -> R.string.oa_medium_tip
            Tip.Size.LARGE -> R.string.oa_large_tip
            Tip.Size.HUGE -> R.string.oa_huge_tip
        }

    private fun buy(tip: Tip) {
        if (isBuying) return
        isBuying = true
        reload()
        context.activity.lifecycleScope.launch {
            val outcome = jar.buy(context.activity, tip)
            isBuying = false
            reload()
            val text = when (outcome) {
                TipOutcome.PAID -> R.string.oa_thank_you_for_supporting_openarc
                TipOutcome.PENDING -> R.string.oa_your_tip_is_waiting_for_approval
                TipOutcome.FAILED -> R.string.oa_the_tip_didnt_go_through
                TipOutcome.CANCELLED -> return@launch
            }
            Alert(
                context, context.getString(text),
                actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
            ).show()
        }
    }
}
