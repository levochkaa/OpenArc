package com.levochkaa.openarc.ui.ai

import android.content.Context
import android.text.InputType
import android.view.View
import android.view.inputmethod.EditorInfo
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.ai.AiException
import com.levochkaa.openarc.data.ai.AiProviderKind
import com.levochkaa.openarc.data.ai.KeyProblem
import com.levochkaa.openarc.data.ai.OnDeviceState
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.window
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/** Who answers summaries and chats, and what each of them needs. */
class AiProvidersScreen(
    context: Context,
    private val shell: Shell,
    /** Closes the screen and runs once the provider chosen for chats can answer. */
    private val onChatReady: (() -> Unit)? = null,
    /** Runs in place of coming back here when the person signed in for the page's summary. */
    private val onSummaryReady: (() -> Unit)? = null,
) : ListScreen(context) {
    private val ai = shell.services.ai
    private val scope = context.activity.lifecycleScope
    private var watch: Job? = null
    private var isDone = false

    override val title get() = context.getString(R.string.oa_browser_chat_models)

    override fun onShow() {
        watch = scope.launch {
            ai.device.refresh()
            // Signing out of ChatGPT also changes who writes the summaries.
            combine(ai.device.state, ai.chatGpt.account.state, ai.gemini.keyHint, ai.gemini.models, ai.summaryProvider.flow) { }
                .collect { refresh() }
        }
    }

    override fun onHide() {
        watch?.cancel()
    }

    private fun refresh() {
        reload()
        val then = onChatReady ?: return
        scope.launch {
            if (isDone || !ai.provider(ai.chatKind).isReady()) return@launch
            isDone = true
            dismiss(then)
        }
    }

    override fun ListBuilder.build() {
        val provider = context.getString(R.string.oa_gemini_nano_runs_on_this_phone_and_sends_nothing_chatgpt_and_gemini_get)
        if (onChatReady == null) {
            section("summaries", context.getString(R.string.oa_page_summaries)) { choices("summaries", ai.summaryProvider) }
        }
        section("chat", context.getString(R.string.oa_browser_settings_chat_section), provider) { choices("chat", ai.chatProvider) }
        device()
        chatGpt()
        gemini()
    }

    private fun MutableList<ListRow>.choices(id: String, setting: Settings.Setting<String>) {
        for (kind in AiProviderKind.entries) {
            val isChosen = setting.value == kind.key
            add(
                ListRow.Item(
                    "$id.${kind.key}", kind.title, subtitle = status(kind),
                    accessory = if (isChosen) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
                    isEnabled = isChosen || kind != AiProviderKind.ON_DEVICE || ai.device.state.value != OnDeviceState.Unavailable,
                ) { choose(kind, setting) },
            )
        }
    }

    /** What is missing before it can answer; null when nothing is. */
    private fun status(kind: AiProviderKind): String? = when (kind) {
        AiProviderKind.ON_DEVICE -> when (ai.device.state.value) {
            OnDeviceState.Unavailable -> context.getString(R.string.oa_unavailable_on_this_device)
            OnDeviceState.Ready -> null
            else -> deviceStatus()
        }
        AiProviderKind.CHATGPT ->
            if (ai.chatGpt.account.state.value.isSignedIn) null else context.getString(R.string.oa_browser_chat_sign_in_button)
        AiProviderKind.GEMINI -> if (ai.gemini.keyHint.value != null) null else context.getString(R.string.oa_add_a_key)
    }

    private fun choose(kind: AiProviderKind, setting: Settings.Setting<String>) {
        val then = {
            setting.value = kind.key
            refresh()
        }
        when {
            status(kind) == null -> then()
            kind == AiProviderKind.CHATGPT -> signIn(chosenFor = setting)
            kind == AiProviderKind.GEMINI -> push(GeminiKeyScreen(context, shell, then))
            ai.device.state.value == OnDeviceState.Downloadable -> askToDownload(then)
            else -> then()
        }
    }

    // Gemini Nano

    private fun ListBuilder.device() {
        val state = ai.device.state.value
        val note = if (state == OnDeviceState.Unavailable) {
            context.getString(R.string.oa_arg_isnt_available_on_this_phone_choose_another_model, AiProviderKind.ON_DEVICE.title)
        } else {
            context.getString(R.string.oa_runs_on_this_phone_nothing_is_sent)
        }
        section("device", AiProviderKind.ON_DEVICE.title, note) {
            add(
                ListRow.Item(
                    "device.state", deviceStatus(), symbol = "iphone",
                    subtitle = null,
                ),
            )
            if (state == OnDeviceState.Downloadable) {
                add(
                    ListRow.Item("device.download", context.getString(R.string.oa_downloads_confirm_download), role = ListRow.Role.ACTION) {
                        askToDownload {}
                    },
                )
            }
        }
    }

    private fun deviceStatus(): String = when (val state = ai.device.state.value) {
        OnDeviceState.Unavailable -> context.getString(R.string.oa_unavailable_on_this_device)
        OnDeviceState.Downloadable -> context.getString(R.string.oa_not_downloaded)
        OnDeviceState.Ready -> context.getString(R.string.oa_ready)
        is OnDeviceState.Downloading -> if (state.total > 0) {
            context.getString(R.string.oa_browser_chat_install_downloading, (state.bytes * 100 / state.total).toInt())
        } else {
            context.getString(R.string.oa_browser_downloads_status_in_progress)
        }
    }

    private fun askToDownload(then: () -> Unit) {
        val name = AiProviderKind.ON_DEVICE.title
        Alert(
            context, context.getString(R.string.oa_downloads_confirm_title, name),
            context.getString(R.string.oa_android_downloads_the_model_once_and_shares_it_between_apps_it_is_large),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_browser_action_cancel), AlertAction.Role.CANCEL),
                AlertAction(context.getString(R.string.oa_downloads_confirm_download), AlertAction.Role.PREFERRED) {
                    then()
                    scope.launch {
                        try {
                            ai.device.download()
                        } catch (error: AiException) {
                            tell(context, AiProblem.of(context, error.failure, AiProviderKind.ON_DEVICE, ai, isPrivate = false).text)
                        }
                    }
                },
            ),
        ).show()
    }

    // ChatGPT

    private fun ListBuilder.chatGpt() {
        val state = ai.chatGpt.account.state.value
        section("chatgpt", AiProviderKind.CHATGPT.title, context.getString(R.string.oa_browser_settings_chat_detail)) {
            if (state.isSignedIn) {
                add(
                    ListRow.Item(
                        "chatgpt.state", context.getString(R.string.oa_signed_in_3), symbol = "person.crop.circle.fill.badge.checkmark",
                    ),
                )
            } else {
                add(action("chatgpt.signIn", R.string.oa_browser_chat_sign_in_button, isEnabled = !state.isSigningIn) { signIn() })
            }
            if (state.isSignedIn || state.isRegistered) {
                add(action("chatgpt.other", R.string.oa_use_another_account, isEnabled = !state.isSigningIn) { signIn(anotherAccount = true) })
            }
            if (state.isSignedIn) {
                add(
                    ListRow.Item("chatgpt.signOut", context.getString(R.string.oa_sign_out_of_chatgpt), role = ListRow.Role.DESTRUCTIVE) {
                        ai.chatGpt.account.signOut()
                    },
                )
            }
        }
    }

    /** The sheet closes for OpenAI's page and comes back after it, unless a question waits. */
    private fun signIn(anotherAccount: Boolean = false, chosenFor: Settings.Setting<String>? = null) {
        val activity = context.activity
        AiSetup.signIn(activity, shell, anotherAccount) {
            chosenFor?.value = AiProviderKind.CHATGPT.key
            when {
                onChatReady != null && ai.chatKind == AiProviderKind.CHATGPT -> onChatReady.invoke()
                onSummaryReady != null && chosenFor === ai.summaryProvider -> onSummaryReady.invoke()
                else -> Sheet.show(activity, AiProvidersScreen(activity, shell, onChatReady, onSummaryReady))
            }
        }
    }

    // Gemini

    private fun ListBuilder.gemini() {
        val hint = ai.gemini.keyHint.value
        section("gemini", AiProviderKind.GEMINI.title, context.getString(R.string.oa_google_bills_the_keys_owner_once_billing_is_on_openarc_pays_for_nothing)) {
            add(
                ListRow.Item(
                    "gemini.key", context.getString(R.string.oa_gemini_api_key),
                    value = hint ?: context.getString(R.string.oa_add_a_key), symbol = "key",
                    accessory = ListRow.Accessory.CHEVRON,
                ) { push(GeminiKeyScreen(context, shell)) },
            )
            if (hint != null) {
                add(
                    ListRow.Item(
                        "gemini.model", context.getString(R.string.oa_browser_max_provider),
                        value = ai.gemini.chosenModel.ifEmpty { context.getString(R.string.oa_browser_settings_general_appearance_system) },
                        symbol = "cpu.fill", accessory = ListRow.Accessory.CHEVRON,
                    ) { push(GeminiModelScreen(context, shell)) },
                )
            }
        }
    }

    private fun action(id: String, title: Int, isEnabled: Boolean, onClick: () -> Unit) =
        ListRow.Item(id, context.getString(title), role = ListRow.Role.ACTION, isEnabled = isEnabled) { onClick() }
}

/** The person's Google AI Studio key: paste, check, replace, remove. */
class GeminiKeyScreen(context: Context, private val shell: Shell, private val onSaved: () -> Unit = {}) : ListScreen(context) {
    private val gemini = shell.services.ai.gemini
    private var text = ""
    private var isChecking = false

    override val title get() = context.getString(R.string.oa_gemini_api_key)

    override fun createView(): View = super.createView().apply {
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
    }

    override fun ListBuilder.build() {
        val hint = gemini.keyHint.value
        section(footer = context.getString(R.string.oa_the_key_stays_on_this_phone_encrypted_once_saved_only_its_last_character)) {
            if (hint != null) add(ListRow.Item("saved", context.getString(R.string.oa_saved_key), value = hint, symbol = "key.fill"))
            add(keyField(context.getString(R.string.oa_paste_your_key), text, ::check) {
                val couldCheck = canCheck
                text = it
                if (couldCheck != canCheck) reload(animated = false)
            })
            val save = if (isChecking) R.string.oa_checking_the_key else R.string.oa_check_and_save
            add(ListRow.Item("save", context.getString(save), role = ListRow.Role.ACTION, isEnabled = canCheck) { check() })
        }
        section(
            footer = context.getString(R.string.oa_with_a_free_key_google_uses_what_you_send_and_the_answers_to_improve_its) +
                "\n\n" + context.getString(R.string.oa_google_bills_the_keys_owner_once_billing_is_on_openarc_pays_for_nothing),
        ) {
            add(link("create", R.string.oa_get_a_key_in_google_ai_studio, "https://aistudio.google.com/apikey"))
            gemini.disclosure.accountUrl?.let { add(link("usage", R.string.oa_usage_and_limits, it)) }
            add(link("terms", R.string.oa_terms_of_use, gemini.disclosure.termsUrl))
        }
        if (hint != null) {
            section {
                add(ListRow.Item("remove", context.getString(R.string.oa_remove_key), role = ListRow.Role.DESTRUCTIVE) {
                    gemini.removeKey()
                    reload()
                })
            }
        }
    }

    private val canCheck get() = !isChecking && text.isNotBlank()

    private fun check() {
        if (!canCheck) return
        isChecking = true
        context.window.hideKeyboard()
        reload()
        context.activity.lifecycleScope.launch {
            try {
                val problem = gemini.saveKey(text)
                if (problem == null) text = ""
                isChecking = false
                reload()
                if (problem != null) return@launch tell(context, problem)
                onSaved()
                pop()
            } catch (error: AiException) {
                isChecking = false
                reload()
                tell(context, AiProblem.of(context, error.failure, AiProviderKind.GEMINI, shell.services.ai, isPrivate = false).text)
            }
        }
    }

    private fun link(id: String, title: Int, url: String) =
        ListRow.Item(id, context.getString(title), accessory = ListRow.Accessory.EXTERNAL) { shell.open(url) }
}

/** Which Gemini model answers. */
private class GeminiModelScreen(context: Context, shell: Shell) : ListScreen(context) {
    private val gemini = shell.services.ai.gemini
    private val ai = shell.services.ai
    private var problem: String? = null

    override val title get() = context.getString(R.string.oa_browser_max_provider)

    override fun onShow() {
        context.activity.lifecycleScope.launch {
            try {
                gemini.loadModels()
                problem = null
            } catch (error: AiException) {
                problem = AiProblem.of(context, error.failure, AiProviderKind.GEMINI, ai, isPrivate = false).text
            }
            reload()
        }
    }

    override fun ListBuilder.build() {
        section(footer = problem) {
            add(row("", context.getString(R.string.oa_browser_settings_general_appearance_system), null))
            for (model in gemini.models.value) add(row(model.id, model.name, model.id))
        }
    }

    private fun row(id: String, name: String, subtitle: String?) = ListRow.Item(
        "model.$id", name, subtitle = subtitle,
        accessory = if (gemini.chosenModel == id) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
    ) {
        gemini.chooseModel(id)
        reload()
    }
}

/** The OpenAI key that turns dictation over to Whisper. */
class WhisperKeyScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    private val key = shell.services.ai.whisper.key
    private var text = ""

    override val title get() = context.getString(R.string.oa_whisper_dictation)

    override fun createView(): View = super.createView().apply {
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
    }

    override fun ListBuilder.build() {
        val hint = key.hint.value
        section(
            header = context.getString(R.string.oa_openai_api_key),
            footer = context.getString(R.string.oa_with_a_key_openarc_sends_each_recording_to_openai_when_you_pause_and_ope) +
                "\n\n" + context.getString(R.string.oa_the_key_stays_on_this_phone_encrypted_once_saved_only_its_last_character),
        ) {
            if (hint != null) add(ListRow.Item("saved", context.getString(R.string.oa_saved_key), value = hint, symbol = "key.fill"))
            add(keyField("sk-…", text, ::save) {
                val wasEmpty = text.isBlank()
                text = it
                if (wasEmpty != it.isBlank()) reload(animated = false)
            })
            add(ListRow.Item("save", context.getString(R.string.oa_save), role = ListRow.Role.ACTION, isEnabled = text.isNotBlank()) { save() })
            add(
                ListRow.Item("create", context.getString(R.string.oa_create_an_openai_api_key), accessory = ListRow.Accessory.EXTERNAL) {
                    shell.open("https://platform.openai.com/api-keys")
                },
            )
        }
        if (hint != null) {
            section {
                add(ListRow.Item("remove", context.getString(R.string.oa_remove_key), role = ListRow.Role.DESTRUCTIVE) {
                    key.remove()
                    reload()
                })
            }
        }
    }

    private fun save() {
        if (text.isBlank()) return
        key.save(text)?.let { return tell(context, it) }
        text = ""
        context.window.hideKeyboard()
        reload()
    }
}

private fun keyField(hint: String, text: String, onSubmit: () -> Unit, onChange: (String) -> Unit) = ListRow.Field(
    "key", hint, text,
    inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD,
    imeAction = EditorInfo.IME_ACTION_DONE,
    onSubmit = onSubmit,
    onChange = onChange,
)

private fun tell(context: Context, problem: KeyProblem) = tell(
    context,
    context.getString(
        when (problem) {
            KeyProblem.NOT_A_KEY -> R.string.oa_this_isnt_a_whole_key_copy_it_and_paste_it_again
            KeyProblem.NO_SPACE -> R.string.oa_there_is_not_enough_free_space_on_this_device
            KeyProblem.NOT_STORED -> R.string.oa_changes_could_not_be_saved
        },
    ),
)

private fun tell(context: Context, text: String) {
    Alert(
        context, null, text, actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
    ).show()
}
