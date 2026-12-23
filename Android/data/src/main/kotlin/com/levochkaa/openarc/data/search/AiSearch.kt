package com.levochkaa.openarc.data.search

import android.content.Context
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.Settings
import uniffi.openarc_core.CoreAiSearchProvider
import uniffi.openarc_core.coreAiSearchUrl

/** The assistant offered beside a web search; [id] is what the settings keep. */
enum class AiSearch(val id: String, private val label: String?, private val text: Int, private val core: CoreAiSearchProvider?) {
    OFF("off", null, R.string.oa_off, null),
    OPENARC_CHAT("openArcChat", "OpenArc Chat", 0, null),
    GOOGLE_AI("googleAI", "Google AI Mode", 0, CoreAiSearchProvider.GOOGLE_AI),
    CHATGPT("chatGPT", null, R.string.oa_browser_settings_ai_search_provider_chatgpt, CoreAiSearchProvider.CHAT_GPT),
    CLAUDE("claude", null, R.string.oa_browser_settings_ai_search_provider_claude, CoreAiSearchProvider.CLAUDE),
    PERPLEXITY("perplexity", null, R.string.oa_browser_settings_ai_search_provider_perplexity, CoreAiSearchProvider.PERPLEXITY),
    GEMINI("gemini", null, R.string.oa_browser_settings_ai_search_provider_gemini, CoreAiSearchProvider.GEMINI),
    DEEP_SEEK("deepSeek", null, R.string.oa_browser_settings_ai_search_provider_deepseek, CoreAiSearchProvider.DEEP_SEEK),
    DUCK_AI("duckAI", "Duck.ai", 0, CoreAiSearchProvider.DUCK_AI),
    BRAVE("brave", null, R.string.oa_browser_settings_search_engine_brave, CoreAiSearchProvider.BRAVE),
    KAGI("kagi", "Kagi", 0, CoreAiSearchProvider.KAGI);

    fun title(context: Context): String = label ?: context.getString(text)

    /** The page that answers [query]; null for [OFF] and for the app's own chat. */
    fun url(query: String): String? = core?.let { coreAiSearchUrl(it, query) }

    companion object {
        /** The assistant the person chose. */
        fun current(settings: Settings): AiSearch = entries.firstOrNull { it.id == settings.aiSearch.value } ?: GOOGLE_AI
    }
}
