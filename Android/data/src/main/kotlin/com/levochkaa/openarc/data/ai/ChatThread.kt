package com.levochkaa.openarc.data.ai

import android.content.Context
import android.util.AtomicFile
import com.levochkaa.openarc.data.Tab
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** A question and its answer. It ended well when it is [complete] without [isStopped] and [failure]. */
@Serializable
data class ChatTurn(
    val prompt: String,
    val text: String = "",
    val complete: Boolean = false,
    val isStopped: Boolean = false,
    val failure: AiFailure? = null,
    /** The page the person asked about. */
    val page: AiPage? = null,
)

data class ChatState(
    val turns: List<ChatTurn> = emptyList(),
    val isAnswering: Boolean = false,
    /** False when the last save failed; the talk then lives only in memory. */
    val isSaved: Boolean = true,
)

/** The chats kept on this device, one file each, in the folder backups skip. Tabs and the archive hold only the id. */
class ChatFiles internal constructor(private val folder: File) {
    constructor(context: Context) : this(File(context.noBackupFilesDir, "chats"))

    /** Copies a chat with its messages for a duplicated tab. Returns the copy's id, or null when it was not saved. */
    fun copy(id: String): String? {
        val copy = UUID.randomUUID().toString()
        return try {
            save(copy, load(id))
            copy
        } catch (_: IOException) {
            null
        }
    }

    fun delete(id: String) {
        file(id)?.delete()
    }

    internal fun load(id: String): List<ChatTurn> = try {
        file(id)?.readFully()?.let { json.decodeFromString<List<ChatTurn>>(String(it)) }.orEmpty()
    } catch (_: IOException) {
        emptyList()
    } catch (_: IllegalArgumentException) {
        emptyList()
    }

    internal fun save(id: String, turns: List<ChatTurn>) {
        val file = file(id) ?: throw IOException("Not a chat's id")
        folder.mkdirs()
        file.replace(json.encodeToString(turns).toByteArray())
    }

    /** Ids come from addresses, so only a UUID names a file. */
    private fun file(id: String): AtomicFile? = try {
        AtomicFile(File(folder, "${UUID.fromString(id)}.json"))
    } catch (_: IllegalArgumentException) {
        null
    }

    private companion object {
        val json = Json { ignoreUnknownKeys = true }
    }
}

/** One chat. Main thread only. */
class ChatThread internal constructor(
    val id: String,
    /** A private chat is never stored. */
    val isPrivate: Boolean,
    private val files: ChatFiles,
    private val scope: CoroutineScope,
    private val provider: () -> AiProvider,
) {
    private val current = MutableStateFlow(ChatState(if (isPrivate) emptyList() else restored()))
    private var job: Job? = null

    val state: StateFlow<ChatState> = current.asStateFlow()

    /** The tab's title: the first question. */
    val title: String? get() = state.value.turns.firstOrNull()?.prompt?.take(100)

    /** Asks the chosen provider. Pass [page] only when the person asked about it; follow-ups keep it in mind. */
    fun ask(question: String, page: AiPage? = null) {
        val prompt = question.trim()
        if (prompt.isEmpty() || state.value.isAnswering) return
        require(isPrivate || page?.isPrivate != true) { "A private page belongs in a private chat" }
        val history = state.value.turns.takeLast(6).filter { it.complete && !it.isStopped && it.failure == null }
        val messages = history.flatMap { listOf(AiMessage(true, it.prompt), AiMessage(false, it.text)) }
        val request = AiRequest(
            INSTRUCTIONS,
            messages + AiMessage(true, prompt),
            page ?: history.lastOrNull { it.page != null }?.page,
        )
        current.value = state.value.copy(turns = state.value.turns + ChatTurn(prompt, page = page?.trimmed(PAGE_LIMIT)), isAnswering = true)
        save()
        val provider = provider()
        job = scope.launch {
            val failure = try {
                provider.answer(request).collect { text -> change { it.copy(text = text) } }
                null
            } catch (error: AiException) {
                ensureActive()
                error.failure
            }
            finish { it.copy(failure = failure) }
        }
    }

    /** Ends the answer; what came so far stays. */
    fun stop() {
        if (!state.value.isAnswering) return
        job?.cancel()
        finish { it.copy(isStopped = true) }
    }

    /** Asks the last question again in place of its answer. */
    fun retry() {
        val last = state.value.turns.lastOrNull() ?: return
        if (state.value.isAnswering) return
        current.value = state.value.copy(turns = state.value.turns.dropLast(1))
        ask(last.prompt, last.page)
    }

    /** An answer cut off with the app counts as stopped. */
    private fun restored() = files.load(id).map { if (it.complete) it else it.copy(complete = true, isStopped = true) }

    private fun change(change: (ChatTurn) -> ChatTurn) {
        val turns = state.value.turns
        current.value = state.value.copy(turns = turns.dropLast(1) + change(turns.last()))
    }

    private fun finish(end: (ChatTurn) -> ChatTurn) {
        change { end(it).copy(complete = true) }
        current.value = state.value.copy(isAnswering = false)
        save()
    }

    private fun save() {
        if (isPrivate) return
        val isSaved = try {
            files.save(id, state.value.turns)
            true
        } catch (_: IOException) {
            false
        }
        current.value = state.value.copy(isSaved = isSaved)
    }

    private companion object {
        /** No provider reads more of a page, so a chat keeps no more. */
        const val PAGE_LIMIT = 32000

        val INSTRUCTIONS = """
            Answer in the user's language. Use Markdown for structure and name languages in code fences.
            For a requested visual HTML preview, use an html-preview fence with self-contained static HTML,
            inline styles, no scripts or external resources. Use html fences for HTML source code.
        """.trimIndent()
    }
}

/** The open chats: a chat keeps answering while its tab is in the background. Main thread only. */
class ChatStore internal constructor(
    val files: ChatFiles,
    private val scope: CoroutineScope,
    /** Who answers in a private chat: only the model on the phone. */
    private val privateProvider: AiProvider = NoOnDeviceModel,
    private val provider: () -> AiProvider,
) {
    private val open = mutableMapOf<String, ChatThread>()

    /** An id for a new chat; its tab's address is `Tab.CHAT_PREFIX + id`. */
    fun newId(): String = UUID.randomUUID().toString()

    /** The chat a tab shows, from memory or its file. */
    fun open(id: String, isPrivate: Boolean = false): ChatThread =
        open.getOrPut(id) {
            ChatThread(id, isPrivate, files, scope, if (isPrivate) ({ privateProvider }) else provider)
        }

    /** The title of a chat this process has shown; the others are not read for it. */
    fun title(id: String): String? = open[id]?.title

    /** Stops a chat no tab ever showed and deletes it. */
    fun discard(id: String) {
        open.remove(id)?.stop()
        files.delete(id)
    }

    /** Stops and forgets the chats no tab shows any more; their files stay for the archive. */
    fun keepOnly(tabs: List<Tab>) {
        val shown = tabs.mapNotNull { it.chatId }.toSet()
        for (id in open.keys - shown) open.remove(id)?.stop()
    }
}
