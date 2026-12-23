package com.levochkaa.openarc.ui.settings

import android.content.Context
import android.content.Intent
import android.os.Build
import android.speech.RecognizerIntent
import android.speech.RecognitionSupport
import android.speech.RecognitionSupportCallback
import android.speech.SpeechRecognizer
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.SwipeAction
import com.levochkaa.openarc.ui.kit.activity
import java.util.Locale

/** The language of the interface. */
class AppLanguageScreen(context: Context, private val shell: Shell) : SettingsList(context) {
    private val language = shell.services.settings.appLanguage

    override val title get() = context.getString(R.string.oa_browser_settings_app_language)

    override val searchHint get() = context.getString(R.string.oa_browser_settings_search)

    override val emptyText get() = context.getString(R.string.oa_browser_find_bar_not_found)

    override fun ListBuilder.build() {
        section {
            for (tag in AppLanguage.matching(context, query)) {
                add(
                    ListRow.Item(
                        "language.$tag", AppLanguage.name(context, tag),
                        accessory = if (tag == language.value) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
                    ) {
                        AppLanguage.choose(context.activity, shell.services.settings, tag)
                        reload(animated = false)
                        updateBar()
                    },
                )
            }
        }
    }
}

/** Any language of a list, by name with its own name below. */
class LanguagePicker(
    context: Context,
    private val name: Int,
    private val tags: List<String>,
    private val chosen: String? = null,
    /** A first choice that stands for no language in particular: its title for an empty tag. */
    private val automatic: String? = null,
    private val onChoose: (String) -> Unit,
) : SettingsList(context) {
    override val title get() = context.getString(name)

    override val searchHint get() = context.getString(R.string.oa_browser_settings_search)

    override val emptyText get() = context.getString(R.string.oa_browser_find_bar_not_found)

    override fun ListBuilder.build() {
        section {
            if (automatic != null && (query.isEmpty() || automatic.contains(query, ignoreCase = true))) add(row("", automatic, null))
            tags.filter { query.isEmpty() || matches(it, query, context.locale) }
                .map { Triple(it, context.languageName(it), nativeName(it)) }
                .sortedWith(compareBy(collator()) { it.second })
                .forEach { (tag, name, native) -> add(row(tag, name, native.takeIf { it != name })) }
        }
    }

    private fun row(tag: String, name: String, native: String?) = ListRow.Item(
        "language.$tag", name, native, accessory = if (tag == chosen) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
    ) {
        onChoose(tag)
        pop()
    }
}

/** The languages Voice Search may listen in. A tap makes one the language in use. */
class VoiceSearchScreen(context: Context, shell: Shell) : SettingsList(context) {
    private val languages = shell.services.settings.voiceLanguages
    private val chosen = shell.services.settings.voiceLanguage

    override val title get() = context.getString(R.string.oa_voice_search)

    override fun ListBuilder.build() {
        section(
            header = context.getString(R.string.oa_voice_search),
            footer = context.getString(R.string.oa_voice_search_listens_in_the_checked_language_keyboard_language_follows_t),
        ) {
            add(row("", context.getString(R.string.oa_keyboard_language), null))
            for (tag in languages.value) add(row(tag, context.languageName(tag), nativeName(tag)))
            add(ListRow.Item("add", context.getString(R.string.oa_add_language), role = ListRow.Role.ACTION) { pick() })
        }
    }

    private fun row(tag: String, name: String, native: String?) = ListRow.Item(
        "language.$tag", name, native.takeIf { it != name },
        accessory = if (tag == chosen.value) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
        swipe = if (tag.isEmpty()) emptyList() else listOf(
            SwipeAction(context.getString(R.string.oa_remove), "trash", isDestructive = true) {
                languages.value -= tag
                if (chosen.value == tag) chosen.value = ""
                reload()
            },
        ),
    ) {
        chosen.value = tag
        reload()
    }

    private fun pick() = SpeechLanguages.read(context) { all ->
        push(
            LanguagePicker(context, R.string.oa_add_language_2, all - languages.value.toSet()) {
                languages.value += it
                chosen.value = it
            },
        )
    }
}

/** What the phone's speech recognition understands. */
private object SpeechLanguages {
    fun read(context: Context, then: (List<String>) -> Unit) {
        var isDone = false
        fun finish(tags: List<String>?) {
            if (isDone) return
            isDone = true
            then(tags?.map { Locale.forLanguageTag(it.replace('_', '-')).toLanguageTag() }?.filter { it != "und" }?.distinct()
                ?.ifEmpty { null } ?: AppLanguage.tags)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && SpeechRecognizer.isRecognitionAvailable(context)) {
            val recognizer = SpeechRecognizer.createSpeechRecognizer(context.applicationContext)
            recognizer.checkRecognitionSupport(
                Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH), context.mainExecutor,
                object : RecognitionSupportCallback {
                    override fun onSupportResult(support: RecognitionSupport) {
                        recognizer.destroy()
                        finish(support.run { onlineLanguages + supportedOnDeviceLanguages + installedOnDeviceLanguages })
                    }

                    override fun onError(error: Int) {
                        recognizer.destroy()
                        ask(context, ::finish)
                    }
                },
            )
        } else {
            ask(context, ::finish)
        }
    }

    /** The older question, answered by a broadcast; a service that keeps silent gets the app's own languages. */
    private fun ask(context: Context, finish: (List<String>?) -> Unit) {
        val details = RecognizerIntent.getVoiceDetailsIntent(context)?.takeIf { it.component != null || it.`package` != null }
            ?: return finish(null)
        val main = android.os.Handler(context.mainLooper)
        main.postDelayed({ finish(null) }, 1500)
        context.sendOrderedBroadcast(
            details, null,
            object : android.content.BroadcastReceiver() {
                override fun onReceive(receiver: Context, intent: Intent) =
                    finish(getResultExtras(true).getStringArrayList(RecognizerIntent.EXTRA_SUPPORTED_LANGUAGES))
            },
            main, android.app.Activity.RESULT_OK, null, null,
        )
    }
}
