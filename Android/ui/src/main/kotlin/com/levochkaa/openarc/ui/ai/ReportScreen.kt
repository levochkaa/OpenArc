package com.levochkaa.openarc.ui.ai

import android.content.Context
import android.text.InputFilter
import android.text.InputType
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import androidx.core.widget.doAfterTextChanged
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.ai.AnswerReport
import com.levochkaa.openarc.data.ai.AnswerReport.Reason
import com.levochkaa.openarc.data.ai.AnswerReports
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.alongRow
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.textStyle
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import kotlinx.coroutines.launch

/** Tells the team about a bad answer. It shows all that goes out: the reason, the comment, the email address, the
 * answer and its model. */
internal class ReportScreen(
    context: Context,
    private val reports: AnswerReports,
    private val answer: String,
    private val answeredBy: String?,
    private val toast: (text: String, symbol: String) -> Unit,
) : ListScreen(context) {
    private var reason: Reason? = null
    private var comment = ""
    private var isSending = false
    private var isShown = false

    override val title: CharSequence = context.getString(R.string.oa_report_answer)

    override val actions: List<BarAction>
        get() = listOf(
            BarAction(context.getString(R.string.oa_browser_chat_send), isProminent = true, isEnabled = reason != null && !isSending) { send() },
        )

    /** A long comment leaves less room for the answer, and the text shows what is left of it. */
    private val sent = context.text(TextStyle.SUBHEADLINE) { it.secondaryLabel }.alongRow().apply { padding(dp(16), dp(12)) }

    private val field = field(R.string.oa_comment_optional).apply {
        // One paragraph on as many lines as it takes: Return ends it.
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        setHorizontallyScrolling(false)
        maxLines = 6
        filters = arrayOf(InputFilter.LengthFilter(AnswerReport.COMMENT_LIMIT))
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        doAfterTextChanged {
            comment = it.toString()
            showSent()
        }
    }

    private val email = field(R.string.oa_browser_report_email).apply {
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
        setAutofillHints(View.AUTOFILL_HINT_EMAIL_ADDRESS)
    }

    private fun field(hint: Int) = EditText(context).apply {
        background = null
        textStyle(TextStyle.BODY)
        themed {
            setTextColor(it.label)
            setHintTextColor(it.placeholder)
        }
        setHint(hint)
        imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        minimumHeight = dp(48)
        padding(dp(16), dp(12))
        setOnEditorActionListener { _, _, _ ->
            context.window.hideKeyboard()
            true
        }
    }

    private fun report() = AnswerReport(reason ?: Reason.OTHER, comment, answer, answeredBy, reports.version)

    private fun showSent() {
        val text = report().answer
        if (sent.text.toString() != text) sent.text = text
    }

    override fun createView(): View {
        showSent()
        return super.createView()
    }

    override fun onShow() {
        isShown = true
    }

    override fun onHide() {
        isShown = false
    }

    override fun ListBuilder.build() {
        section("reason", header = context.getString(R.string.oa_whats_wrong_with_this_answer)) {
            for (choice in Reason.entries) {
                add(
                    ListRow.Item(
                        choice.name, context.getString(choice.title),
                        accessory = if (choice == reason) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
                    ) {
                        reason = choice
                        showSent()
                        reload(animated = false)
                        updateBar()
                    },
                )
            }
        }
        section("comment", footer = context.getString(R.string.oa_openarc_gets_the_reason_your_comment_the_answer_below_and_the_models_nam)) {
            add(ListRow.Custom("comment") { field })
        }
        section("email", footer = context.getString(R.string.oa_if_you_add_your_email_address_we_use_it_only_to_answer_your_report)) {
            add(ListRow.Custom("email") { email })
        }
        section("answer") {
            add(
                ListRow.Item(
                    "model", context.getString(R.string.oa_browser_max_provider),
                    value = answeredBy ?: context.getString(R.string.oa_browser_about_unknown_version),
                ),
            )
            add(ListRow.Custom("answer") { sent })
        }
    }

    private val Reason.title: Int
        get() = when (this) {
            Reason.HARMFUL -> R.string.oa_dangerous_or_harmful
            Reason.OFFENSIVE -> R.string.oa_offensive
            Reason.WRONG -> R.string.oa_incorrect
            Reason.OTHER -> R.string.oa_something_else
        }

    private fun send() {
        if (reason == null || isSending) return
        val written = email.text.toString()
        val address = AnswerReports.replyEmail(written)
        if (address == null && written.isNotBlank()) return tell(context.getString(R.string.oa_browser_sync_account_invalid_email))
        val report = report()
        isSending = true
        updateBar()
        context.window.hideKeyboard()
        context.activity.lifecycleScope.launch {
            val result = reports.send(report, address)
            isSending = false
            updateBar()
            val text = context.getString(
                when (result) {
                    AnswerReports.Result.SENT -> R.string.oa_browser_report_sent
                    AnswerReports.Result.TOO_MANY -> R.string.oa_browser_sync_account_too_many_requests
                    AnswerReports.Result.FAILED -> R.string.oa_browser_report_failed
                },
            )
            when {
                result == AnswerReports.Result.SENT -> if (isShown) dismiss { toast(text, "checkmark") } else toast(text, "checkmark")
                // All that was written stays for another try.
                isShown -> tell(text)
                else -> toast(text, "exclamationmark.triangle")
            }
        }
    }

    private fun tell(text: String) {
        Alert(context, null, text, actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL))).show()
    }

    companion object {
        fun show(context: Context, shell: Shell, answer: String, answeredBy: String?) {
            val activity = context.activity
            Sheet.show(
                activity,
                ReportScreen(activity, shell.services.ai.reports, answer, answeredBy) { text, symbol -> shell.toast(text, symbol) },
            )
        }
    }
}

/** The flag under an answer. Its press is the caller's to set. */
internal fun Context.reportButton() =
    symbolButton("flag", 16f, getString(R.string.oa_report_answer), SymbolWeight.MEDIUM, { ChatColors.MUTED }) {}
