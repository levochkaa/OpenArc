package com.levochkaa.openarc.data.ai

import android.util.LruCache
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.security.MessageDigest
import java.util.Locale
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow

/** Summaries of pages, asked for by the person. */
class PageSummaries internal constructor(
    private val device: AiProvider,
    /** The app's language as a BCP 47 tag: summaries come in it, not in the page's. */
    private val language: () -> String = { Locale.getDefault().toLanguageTag() },
    private val chosen: () -> AiProvider,
) {
    private class Summary(val text: String, val answeredBy: String)

    private val answers = LruCache<String, Summary>(24)

    /** Who summarizes [page]: the person's choice, but only the on-device model for a private tab. */
    fun provider(page: AiPage): AiProvider = if (page.isPrivate) device else chosen()

    /** The summary written before for the same page, text, provider and language. */
    fun cached(page: AiPage): String? = saved(page)?.text

    /** Who wrote the summary [summarize] just gave: the service and its model. */
    fun answeredBy(page: AiPage): String = saved(page)?.answeredBy ?: provider(page).signature

    private fun saved(page: AiPage) = key(page)?.let(answers::get)

    /** The summary so far, as it is written; [summaryParagraphs] reads it. Fails with [AiException]. */
    fun summarize(page: AiPage): Flow<String> = flow {
        cached(page)?.let {
            emit(it)
            return@flow
        }
        if (page.text.isBlank()) throw AiException(Reason.NOTHING_TO_READ)
        val key = key(page)
        var summary = ""
        // It goes after the page: said before a long one in another language, a small model forgets it.
        val languageRequest = "Write every word of the answer in ${languageName(language())}, whatever language the page is in."
        // The address and title add nothing to a summary, so they stay here.
        val content = page.copy(title = "", url = "")
        provider(page).answer(AiRequest(INSTRUCTIONS, listOf(AiMessage(true, languageRequest)), content)).collect {
            summary = it
            emit(it)
        }
        if (key != null) answers.put(key, Summary(summary, provider(page).signature))
    }

    internal fun clear() = answers.evictAll()

    private fun key(page: AiPage): String? {
        if (page.isPrivate) return null
        val input = "${provider(page).kind.key}\u0000${language()}\u0000${page.url}\u0000${page.text}"
        return MessageDigest.getInstance("SHA-256").digest(input.toByteArray()).joinToString("") { "%02x".format(it) }
    }

    private companion object {
        val INSTRUCTIONS = """
            Summarize the page. Start with one short paragraph giving the main point.
            Then give up to three key points, each with a short heading on a line starting with ## and
            one or two sentences on the next line. Use no other Markdown. Avoid repetition. Use only
            the text provided.
        """.trimIndent()
    }
}

data class SummaryParagraph(val text: String, val kind: Kind) {
    enum class Kind { LEAD, HEADING, BODY }
}

/** A summary's paragraphs, complete or still being written. */
fun summaryParagraphs(summary: String): List<SummaryParagraph> {
    val paragraphs = mutableListOf<SummaryParagraph>()
    for (line in summary.lineSequence().map(String::trim)) {
        val isHeading = line.startsWith("## ")
        val text = if (isHeading) line.drop(3).trim() else line
        if (text.isEmpty() || text == "#" || text == "##") continue
        val kind = when {
            isHeading -> SummaryParagraph.Kind.HEADING
            paragraphs.isEmpty() -> SummaryParagraph.Kind.LEAD
            else -> SummaryParagraph.Kind.BODY
        }
        paragraphs += SummaryParagraph(text, kind)
    }
    return paragraphs
}
