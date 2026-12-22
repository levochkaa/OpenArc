package com.levochkaa.openarc.ui.settings

import android.app.Activity
import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.os.LocaleList
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.ui.R
import java.util.Locale

/**
 * The language of the interface. Android 13 and up keep it for the app, also in the system's settings; before that the
 * activity's resources are changed by hand. The activity takes the change without a restart (`locale|layoutDirection`
 * in its configChanges), so pages stay.
 */
object AppLanguage {
    /** Every language the strings come in, by BCP 47 tag. */
    val tags = listOf(
        "ar", "bn", "ca", "cs", "da", "de", "el", "en", "en-AU", "en-CA", "en-GB", "es", "es-MX", "fi", "fr", "fr-CA", "gu", "he",
        "hi", "hr", "hu", "id", "it", "ja", "kn", "ko", "ml", "mr", "ms", "nb", "nl", "or", "pa", "pl", "pt-BR", "pt-PT", "ro", "ru",
        "sk", "sl", "sv", "ta", "te", "th", "tr", "uk", "ur", "vi", "zh-Hans", "zh-Hant",
    )

    /** Call it before the activity makes its views, and in `onConfigurationChanged` before `super`. */
    fun apply(activity: Activity, settings: Settings) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // The person may have changed it in the system's settings.
            val current = activity.getSystemService(LocaleManager::class.java).applicationLocales
            settings.appLanguage.value = if (current.isEmpty) "" else known(current[0])
        } else {
            force(activity, settings.appLanguage.value)
        }
    }

    fun choose(activity: Activity, settings: Settings, tag: String) {
        settings.appLanguage.value = tag
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            activity.getSystemService(LocaleManager::class.java).applicationLocales = LocaleList.forLanguageTags(tag)
        } else {
            force(activity, tag)
            activity.window.decorView.dispatchConfigurationChanged(activity.resources.configuration)
        }
    }

    private fun force(activity: Activity, tag: String) {
        val locales = if (tag.isEmpty()) systemLocales else LocaleList.forLanguageTags(tag)
        for (resources in listOf(activity.resources, activity.applicationContext.resources)) {
            if (resources.configuration.locales == locales) continue
            val configuration = Configuration(resources.configuration).apply { setLocales(locales) }
            @Suppress("DEPRECATION") // What replaces it needs a new context, so a new activity.
            resources.updateConfiguration(configuration, resources.displayMetrics)
        }
        LocaleList.setDefault(locales)
        activity.window.decorView.layoutDirection = activity.resources.configuration.layoutDirection
    }

    private val systemLocales: LocaleList get() = Resources.getSystem().configuration.locales

    /** The tag of [tags] nearest to a locale of the system. */
    private fun known(locale: Locale): String =
        LocaleList(locale).getFirstMatch(tags.toTypedArray())?.takeIf { it.language == locale.language }
            ?.let { match -> tags.firstOrNull { Locale.forLanguageTag(it) == match } } ?: locale.toLanguageTag()

    /** A language by its own name, such as "Русский"; the system's with its name for an empty [tag]. */
    fun name(context: Context, tag: String): String {
        if (tag.isEmpty()) {
            val system = systemLocales.getFirstMatch(tags.toTypedArray()) ?: Locale.ENGLISH
            return context.getString(R.string.browser_settings_app_language_system, nativeName(system.toLanguageTag()))
        }
        return nativeName(tag)
    }

    /** What the languages of the app contain of [query]: a name of theirs, in the app's language or English, or a tag. */
    fun matching(context: Context, query: String): List<String> {
        val all = listOf("") + tags.sortedWith(compareBy(collator(), ::nativeName))
        if (query.isEmpty()) return all
        return all.filter { tag ->
            if (tag.isEmpty()) return@filter name(context, tag).contains(query, ignoreCase = true)
            matches(tag, query, context.locale) || Locale.forLanguageTag(tag).getDisplayName(Locale.ENGLISH).contains(query, ignoreCase = true)
        }
    }
}

internal val Context.locale: Locale get() = resources.configuration.locales[0]

/** "русский (Россия)" with a capital letter. */
internal fun nativeName(tag: String): String = Locale.forLanguageTag(tag).let { capitalized(it.getDisplayName(it), it) }

/** The language's name in the app's language. */
internal fun Context.languageName(tag: String): String = capitalized(Locale.forLanguageTag(tag).getDisplayName(locale), locale)

private fun capitalized(name: String, locale: Locale) = name.replaceFirstChar { it.titlecase(locale) }

internal fun matches(tag: String, query: String, locale: Locale): Boolean =
    listOf(tag, nativeName(tag), Locale.forLanguageTag(tag).getDisplayName(locale)).any { it.contains(query, ignoreCase = true) }
