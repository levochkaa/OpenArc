package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.ai.TranslationException.Reason
import com.levochkaa.openarc.engine.PageText
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PageTranslatorTest {
    private class FakeEngine(var identified: String? = "de") : TranslationEngine {
        val downloads = mutableListOf<Pair<List<String>, Boolean>>()
        val asked = mutableListOf<String>()

        override val languages = listOf("en", "de", "pt", "zh")
        override suspend fun identify(text: String) = identified
        override suspend fun missingModels(source: String, target: String) = if (downloads.isEmpty()) listOf("de") else emptyList()
        override suspend fun download(languages: List<String>, allowMetered: Boolean) {
            downloads += languages to allowMetered
        }
        override suspend fun downloadedModels() = emptyList<String>()
        override suspend fun deleteModel(language: String) = Unit
        override fun translate(texts: List<TranslatedText>, source: String, target: String): Flow<TranslatedText> = flow {
            for (text in texts) {
                asked += text.text
                emit(text.copy(text = text.text.trim().uppercase()))
            }
        }
    }

    private val engine = FakeEngine()
    private val translator = PageTranslator(engine, testSettings()) { listOf("en-GB", "pt-BR") }
    private val page = PageText(listOf("Eins ", "", " \n", "\nzwei"), "de-AT")

    private suspend fun reason(page: PageText = this.page, answer: ModelDownload = ModelDownload.WIFI_ONLY): Reason {
        try {
            translator.translate(page) { answer }.toList()
        } catch (error: TranslationException) {
            return error.reason
        }
        fail("Translated")
        return Reason.FAILED
    }

    @Test(timeout = 10_000)
    fun `texts keep their places and spaces, and a model downloads once agreed to`() = runTest {
        assertEquals(Reason.DECLINED, reason(answer = ModelDownload.DECLINED))
        assertTrue(engine.asked.isEmpty())

        val texts = translator.translate(page) { ModelDownload.WIFI_ONLY }.toList()

        assertEquals(listOf(TranslatedText(0, "EINS "), TranslatedText(3, "\nZWEI")), texts)
        assertEquals(listOf(listOf("de") to false), engine.downloads.toList())
        translator.translate(page) { error("Asked again") }.toList()
    }

    @Test(timeout = 10_000)
    fun `pages that need no translation say why`() = runTest {
        engine.identified = "pt"
        assertEquals(Reason.EXCLUDED, reason())
        translator.setExcluded("pt-PT", false)
        translator.target.value = "pt-BR"
        assertEquals(Reason.SAME_LANGUAGE, reason())
        translator.target.value = "en-US"
        assertEquals(Reason.DECLINED, reason(answer = ModelDownload.DECLINED))
        engine.identified = "tlh"
        assertEquals(Reason.UNSUPPORTED, reason())
        engine.identified = null
        assertEquals(Reason.UNSUPPORTED, reason(PageText(listOf("x"), "")))
        translator.target.value = "de"
        assertEquals("the declared language", Reason.SAME_LANGUAGE, reason())
    }

    @Test(timeout = 10_000)
    fun `system languages are excluded until taken off`() {
        assertEquals(setOf("en", "pt"), translator.excluded())
        translator.setExcluded("en", false)
        translator.setExcluded("zh-Hant", true)
        assertEquals(setOf("pt", "zh"), translator.excluded())
        translator.setExcluded("en-US", true)
        assertEquals(setOf("en", "pt", "zh"), translator.excluded())
        translator.target.value = ""
        assertEquals("en-GB", translator.targetLanguage)
    }
}
