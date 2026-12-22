package com.levochkaa.openarc.data.ai

import android.content.res.Resources
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.engine.PageText
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import uniffi.openarc_core.coreTranslationBaseLanguage

/** The [index]th of the texts given, translated. */
data class TranslatedText(val index: Int, val text: String)

/** Translation on the phone, between any two of [languages]. `Android/device-ai` has Google's ML Kit. */
interface TranslationEngine {
    /** BCP 47 tags; empty when the build has no translator. */
    val languages: List<String>

    /** The language of [text], or null when it cannot tell. */
    suspend fun identify(text: String): String?

    /** The languages whose models a translation still has to download. */
    suspend fun missingModels(source: String, target: String): List<String>

    /** Downloads models and returns when they are ready. Without [allowMetered] it waits for Wi-Fi. */
    suspend fun download(languages: List<String>, allowMetered: Boolean)

    suspend fun downloadedModels(): List<String>

    suspend fun deleteModel(language: String)

    /** Translates one text after another, in order. */
    fun translate(texts: List<TranslatedText>, source: String, target: String): Flow<TranslatedText>

    companion object {
        /** About how much one language's model downloads, by Google's documentation. */
        const val MODEL_MEGABYTES = 30
    }
}

/** A build without a translator. */
object NoTranslationEngine : TranslationEngine {
    override val languages = emptyList<String>()
    override suspend fun identify(text: String) = null
    override suspend fun missingModels(source: String, target: String) = emptyList<String>()
    override suspend fun download(languages: List<String>, allowMetered: Boolean) = Unit
    override suspend fun downloadedModels() = emptyList<String>()
    override suspend fun deleteModel(language: String) = Unit
    override fun translate(texts: List<TranslatedText>, source: String, target: String) = flow<TranslatedText> { }
}

/** Why a page was not translated. [language] is the page's language, when known. */
class TranslationException(val reason: Reason, val language: String? = null, cause: Throwable? = null) :
    Exception("$reason $language", cause) {
    enum class Reason {
        /** The page is already in the language it would be translated into. */
        SAME_LANGUAGE,

        /** The person excluded the language in Translation settings. */
        EXCLUDED,
        UNSUPPORTED,

        /** The person declined the download. Show nothing. */
        DECLINED,
        NO_NETWORK,
        NO_SPACE,
        FAILED,
    }
}

/** What the person answered to the download of a language. */
enum class ModelDownload { DECLINED, WIFI_ONLY, ANY_NETWORK }

/** Translates the open page's texts and keeps the Translation settings. */
class PageTranslator internal constructor(
    val engine: TranslationEngine,
    private val settings: Settings,
    private val systemLanguages: () -> List<String> = {
        val locales = Resources.getSystem().configuration.locales
        List(locales.size()) { locales[it].toLanguageTag() }
    },
) {
    /** The language to translate into as a BCP 47 tag; empty follows the app's language. */
    val target = settings.text("BrowserMobileSettings.translationTarget", "")

    private val manual = settings.texts("BrowserMobileSettings.excludedLanguages")
    private val allowed = settings.texts("BrowserMobileSettings.allowedLanguages")

    /** [target], or the app's language. */
    val targetLanguage: String
        get() = target.value.ifEmpty { settings.appLanguage.value }.ifEmpty { systemLanguages().firstOrNull() ?: "en" }

    /** Never Translate: the person's own languages and the ones they added, as language codes. */
    fun excluded(): Set<String> =
        manual.value + (systemLanguages().mapNotNull(::languageCode).toSet() - allowed.value)

    /** Adds a language to Never Translate or takes it off; a system language taken off stays off. */
    fun setExcluded(language: String, isExcluded: Boolean) {
        val code = languageCode(language) ?: return
        manual.value = if (isExcluded) manual.value + code else manual.value - code
        allowed.value = if (isExcluded) allowed.value - code else allowed.value + code
    }

    /**
     * Translates a page's texts in order, each one as soon as it is done. [confirmDownload] asks the person before
     * the missing languages download, about [TranslationEngine.MODEL_MEGABYTES] each. Fails with
     * [TranslationException]; cancel it when the page changes or its own text comes back.
     */
    fun translate(page: PageText, confirmDownload: suspend (languages: List<String>) -> ModelDownload): Flow<TranslatedText> =
        flow {
            val target = targetLanguage
            val source = language(page) ?: throw TranslationException(TranslationException.Reason.UNSUPPORTED)
            val code = languageCode(source)
            if (code in excluded()) throw TranslationException(TranslationException.Reason.EXCLUDED, source)
            if (code == languageCode(target)) {
                throw TranslationException(TranslationException.Reason.SAME_LANGUAGE, source)
            }
            val known = engine.languages.mapNotNull(::languageCode)
            if (code !in known || languageCode(target) !in known) {
                throw TranslationException(TranslationException.Reason.UNSUPPORTED, source)
            }
            val missing = engine.missingModels(source, target)
            if (missing.isNotEmpty()) {
                val answer = confirmDownload(missing)
                if (answer == ModelDownload.DECLINED) {
                    throw TranslationException(TranslationException.Reason.DECLINED, source)
                }
                engine.download(missing, allowMetered = answer == ModelDownload.ANY_NETWORK)
            }
            val texts = page.texts.mapIndexed(::TranslatedText).filter { it.text.isNotBlank() }
            engine.translate(texts, source, target).collect { translated ->
                // The spaces around a text node hold words apart.
                val original = page.texts[translated.index]
                val text = original.takeWhile(Char::isWhitespace) + translated.text.trim() +
                    original.takeLastWhile(Char::isWhitespace)
                emit(translated.copy(text = text))
            }
        }

    /** The page's language: its text's, else what the document declares. */
    private suspend fun language(page: PageText): String? {
        val sample = StringBuilder()
        for (text in page.texts) {
            if (text.isNotEmpty()) sample.append(text).append('\n')
            if (sample.length > 4000) break
        }
        return engine.identify(sample.toString()) ?: page.language.trim().ifEmpty { null }
    }

    companion object {
        /** `pt` for `pt-BR`; null for what is no language. */
        fun languageCode(tag: String): String? = coreTranslationBaseLanguage(tag)?.substringBefore('-')
    }
}
