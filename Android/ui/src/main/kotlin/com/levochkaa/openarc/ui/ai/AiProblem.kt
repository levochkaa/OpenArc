package com.levochkaa.openarc.ui.ai

import android.content.Context
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import com.levochkaa.openarc.data.ai.AiProviderKind
import com.levochkaa.openarc.data.ai.AiServices
import com.levochkaa.openarc.data.ai.OnDeviceState
import com.levochkaa.openarc.ui.R

/** Product names are the same in every language. */
internal val AiProviderKind.title: String
    get() = when (this) {
        AiProviderKind.ON_DEVICE -> "Gemini Nano"
        AiProviderKind.CHATGPT -> "ChatGPT"
        AiProviderKind.GEMINI -> "Gemini"
    }

internal val AiServices.chatKind: AiProviderKind
    get() = AiProviderKind.of(chatProvider.value) ?: AiProviderKind.ON_DEVICE

internal val AiServices.summaryKind: AiProviderKind
    get() = AiProviderKind.of(summaryProvider.value) ?: AiProviderKind.ON_DEVICE

/** Why there is no answer, in words, and the step that helps. */
internal class AiProblem(val text: String, val step: Step) {
    enum class Step { NONE, RETRY, SIGN_IN, SET_UP }

    companion object {
        fun of(context: Context, failure: AiFailure, kind: AiProviderKind, ai: AiServices, isPrivate: Boolean): AiProblem {
            val name = kind.title
            fun problem(step: Step, text: Int, vararg arguments: Any) = AiProblem(context.getString(text, *arguments), step)
            return when (failure.reason) {
                Reason.NOT_READY -> when {
                    kind == AiProviderKind.GEMINI ->
                        problem(Step.SET_UP, R.string.oa_add_your_gemini_api_key_or_choose_another_model)
                    kind == AiProviderKind.CHATGPT -> problem(Step.SIGN_IN, R.string.oa_browser_chat_sign_in_button)
                    ai.device.state.value == OnDeviceState.Unavailable && isPrivate ->
                        problem(Step.NONE, R.string.oa_private_tabs_use_only_arg_and_this_phone_doesnt_have_it, name)
                    ai.device.state.value == OnDeviceState.Unavailable ->
                        problem(Step.SET_UP, R.string.oa_arg_isnt_available_on_this_phone_choose_another_model, name)
                    else -> problem(Step.SET_UP, R.string.oa_arg_isnt_downloaded_yet_download_it_or_choose_another_model, name)
                }
                Reason.SIGN_IN_REQUIRED -> problem(Step.SIGN_IN, R.string.oa_browser_chat_sign_in_button)
                Reason.WRONG_KEY -> problem(Step.SET_UP, R.string.oa_google_didnt_accept_the_key_check_it_in_google_ai_studio)
                Reason.LIMIT_REACHED -> problem(Step.RETRY, R.string.oa_arg_has_reached_its_limit_try_again_later, name)
                Reason.PAYMENT_REQUIRED ->
                    problem(Step.SET_UP, R.string.oa_the_keys_credit_is_used_up_top_it_up_in_google_ai_studio)
                Reason.REGION_NOT_SUPPORTED ->
                    problem(Step.SET_UP, R.string.oa_arg_isnt_available_in_your_country_or_region, name)
                Reason.ACCESS_DENIED -> problem(Step.SET_UP, R.string.oa_this_account_or_key_has_no_access_to_arg, name)
                Reason.MODEL_UNAVAILABLE ->
                    problem(Step.SET_UP, R.string.oa_this_model_is_no_longer_available_choose_another_one)
                Reason.NO_NETWORK ->
                    problem(Step.RETRY, R.string.oa_arg_didnt_answer_check_your_connection_and_try_again, name)
                Reason.BUSY -> problem(Step.RETRY, R.string.oa_arg_is_busy_try_again_in_a_moment, name)
                Reason.TOO_LONG -> problem(Step.SET_UP, R.string.oa_this_is_too_long_for_arg, name)
                Reason.BLOCKED -> problem(Step.NONE, R.string.oa_arg_cant_help_with_that, name)
                Reason.UPDATE_REQUIRED -> problem(Step.SET_UP, R.string.oa_arg_needs_a_system_update, name)
                Reason.NO_SPACE -> problem(Step.NONE, R.string.oa_there_isnt_enough_free_space_to_download_arg, name)
                Reason.PRIVATE_PAGE -> problem(Step.NONE, R.string.oa_private_tabs_use_only_arg, AiProviderKind.ON_DEVICE.title)
                Reason.NOTHING_TO_READ -> problem(Step.NONE, R.string.oa_no_readable_text_on_this_page)
                Reason.PORT_IN_USE -> problem(Step.NONE, R.string.oa_browser_chat_sign_in_port_in_use)
                Reason.SIGN_IN_DENIED -> problem(Step.NONE, R.string.oa_browser_chat_sign_in_denied, failure.message)
                Reason.NOT_ON_SCREEN, Reason.SERVICE -> problem(Step.RETRY, R.string.oa_arg_couldnt_answer_try_again, name)
            }
        }
    }
}
