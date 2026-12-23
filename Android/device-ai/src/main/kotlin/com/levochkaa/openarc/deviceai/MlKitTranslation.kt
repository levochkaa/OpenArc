package com.levochkaa.openarc.deviceai

import android.content.Context
import com.google.android.gms.tasks.Task
import com.google.mlkit.common.MlKitException
import com.google.mlkit.common.model.DownloadConditions
import com.google.mlkit.common.model.RemoteModelManager
import com.google.mlkit.nl.languageid.LanguageIdentification
import com.google.mlkit.nl.translate.TranslateLanguage
import com.google.mlkit.nl.translate.TranslateRemoteModel
import com.google.mlkit.nl.translate.Translation
import com.google.mlkit.nl.translate.TranslatorOptions
import com.levochkaa.openarc.data.ai.PageTranslator
import com.levochkaa.openarc.data.ai.TranslatedText
import com.levochkaa.openarc.data.ai.TranslationEngine
import com.levochkaa.openarc.data.ai.TranslationException
import com.levochkaa.openarc.data.ai.TranslationException.Reason
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.suspendCancellableCoroutine

/** Google's ML Kit: about 60 languages, every pair through English, whose model comes with the app. */
class MlKitTranslation(private val context: Context) : TranslationEngine {
    private val models by lazy {
        startMlKit(context)
        RemoteModelManager.getInstance()
    }
    private val identifier by lazy {
        startMlKit(context)
        LanguageIdentification.getClient()
    }

    override val languages: List<String> = TranslateLanguage.getAllLanguages()

    override suspend fun identify(text: String): String? =
        if (text.isBlank()) null else identifier.identifyLanguage(text).await().takeIf { it != "und" }

    override suspend fun missingModels(source: String, target: String): List<String> =
        listOf(code(source), code(target)).distinct().filter { it != TranslateLanguage.ENGLISH } - downloadedModels().toSet()

    override suspend fun download(languages: List<String>, allowMetered: Boolean) {
        val conditions = DownloadConditions.Builder().apply { if (!allowMetered) requireWifi() }.build()
        // Started together, so the next one does not wait for the one before.
        languages.map { models.download(model(it), conditions) }.forEach { it.await() }
    }

    override suspend fun downloadedModels(): List<String> =
        models.getDownloadedModels(TranslateRemoteModel::class.java).await().map { it.language }
            .filter { it != TranslateLanguage.ENGLISH }

    override suspend fun deleteModel(language: String) {
        models.deleteDownloadedModel(model(language)).await()
    }

    override fun translate(texts: List<TranslatedText>, source: String, target: String): Flow<TranslatedText> = flow {
        startMlKit(context)
        val options = TranslatorOptions.Builder().setSourceLanguage(code(source)).setTargetLanguage(code(target)).build()
        Translation.getClient(options).use { translator ->
            for (text in texts) emit(text.copy(text = translator.translate(text.text).await()))
        }
    }

    private fun model(language: String) = TranslateRemoteModel.Builder(code(language)).build()

    /** ML Kit names languages by their two letters: `pt` for `pt-BR`. */
    private fun code(language: String): String =
        TranslateLanguage.fromLanguageTag(PageTranslator.languageCode(language) ?: language)
            ?: throw TranslationException(Reason.UNSUPPORTED, language)
}

private suspend fun <T> Task<T>.await(): T = suspendCancellableCoroutine { continuation ->
    addOnSuccessListener { continuation.resume(it) }
    addOnFailureListener { error ->
        val reason = when ((error as? MlKitException)?.errorCode) {
            MlKitException.NETWORK_ISSUE, MlKitException.UNAVAILABLE -> Reason.NO_NETWORK
            MlKitException.NOT_ENOUGH_SPACE -> Reason.NO_SPACE
            else -> Reason.FAILED
        }
        continuation.resumeWithException(TranslationException(reason, cause = error))
    }
}
