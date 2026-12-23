package com.levochkaa.openarc.ui.settings

import android.content.Context
import com.levochkaa.openarc.data.ai.PageTranslator
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.SwipeAction

/** What pages are translated into and which languages are left as they are. */
class TranslationScreen(context: Context, shell: Shell) : SettingsList(context) {
    private val translator = shell.services.ai.translator

    override val title get() = context.getString(R.string.oa_translation)

    override fun ListBuilder.build() {
        section {
            val target = translator.target.value
            add(
                ListRow.Item(
                    "target", context.getString(R.string.oa_translate_into),
                    value = if (target.isEmpty()) appLanguage else context.languageName(target),
                    accessory = ListRow.Accessory.CHEVRON,
                ) {
                    push(
                        LanguagePicker(context, R.string.oa_translate_into, translator.engine.languages, target, appLanguage) {
                            translator.target.value = it
                        },
                    )
                },
            )
        }
        section(header = context.getString(R.string.oa_never_translate)) {
            val excluded = translator.excluded()
            for (code in excluded.sortedWith(compareBy(collator()) { context.languageName(it) })) {
                add(
                    ListRow.Item(
                        "never.$code", context.languageName(code),
                        swipe = listOf(
                            SwipeAction(context.getString(R.string.oa_remove), "trash", isDestructive = true) {
                                translator.setExcluded(code, false)
                                reload()
                            },
                        ),
                    ),
                )
            }
            add(ListRow.Item("add", context.getString(R.string.oa_add_language_2), accessory = ListRow.Accessory.CHEVRON) {
                val codes = translator.engine.languages.mapNotNull(PageTranslator::languageCode).distinct() - excluded
                push(LanguagePicker(context, R.string.oa_add_language_2, codes) { translator.setExcluded(it, true) })
            })
        }
    }

    private val appLanguage get() = context.getString(R.string.oa_browser_settings_app_language)
}
