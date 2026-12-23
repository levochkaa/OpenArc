package com.levochkaa.openarc.data.ai

import android.content.Context
import android.util.AtomicFile
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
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
    /** The service and the model that wrote [text]; null in a chat saved before it was kept. */
    val answeredBy: String? = null,
)

data class ChatState(
    val turns: List<ChatTurn> = emptyList(),
    val isAnswering: Boolean = false,
    /** False when the last save failed; the talk then lives only in memory. */
    val isSaved: Boolean = true,
)

/**
 * The chats kept on this device, one file each, in the folder backups skip. Tabs and the archive hold only the id.
 *
 * One queue for the whole process reads and writes them in the order asked, so the main thread never waits, and a chat
 * read after a change has it. A change goes into the queue at once, whatever happens to the chat or its window next.
 */
class ChatFiles internal constructor(private val folder: File, private val disk: CoroutineDispatcher = queue) {
    constructor(context: Context) : this(File(context.noBackupFilesDir, "chats"))

    private val scope = CoroutineScope(SupervisorJob() + disk)

    /** Copies a chat with its messages for a duplicated tab. Returns the copy's id. */
    fun copy(id: String): String {
        val copy = UUID.randomUUID().toString()
        scope.launch { write(copy, read(id)) }
        return copy
    }

    fun delete(id: String) {
        val file = file(id) ?: return
        scope.launch {
            unsaved.remove(file.baseFile)
            file.delete()
        }
    }

    internal suspend fun load(id: String): List<ChatTurn> = withContext(disk) { read(id) }

    /** Whether it reached the disk. */
    internal fun save(id: String, turns: List<ChatTurn>): Deferred<Boolean> = scope.async { write(id, turns) }

    private fun read(id: String): List<ChatTurn> {
        val file = file(id) ?: return emptyList()
        unsaved[file.baseFile]?.let { return it }
        return try {
            json.decodeFromString<List<ChatTurn>>(String(file.readFully()))
        } catch (_: IOException) {
            emptyList()
        } catch (_: IllegalArgumentException) {
            emptyList()
        }
    }

    private fun write(id: String, turns: List<ChatTurn>): Boolean {
        val file = file(id) ?: return false
        return try {
            folder.mkdirs()
            file.replace(json.encodeToString(turns).toByteArray())
            unsaved.remove(file.baseFile)
            true
        } catch (_: IOException) {
            unsaved[file.baseFile] = turns
            false
        }
    }

    /** Ids come from addresses, so only a UUID names a file. */
    private fun file(id: String): AtomicFile? = try {
        AtomicFile(File(folder, "${UUID.fromString(id)}.json"))
    } catch (_: IllegalArgumentException) {
        null
    }

    private companion object {
        val json = Json { ignoreUnknownKeys = true }
        val queue = Dispatchers.IO.limitedParallelism(1)

        /** Chats the disk refused, until a save goes through or the process ends. Only the queue touches them. */
        val unsaved = HashMap<File, List<ChatTurn>>()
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
    private val current = MutableStateFlow(ChatState())
    private var job: Job? = null
    private var saving: Job? = null

    /** The file is read; until then a question waits, and whoever leaves the chat stops it. */
    private var isLoaded = isPrivate
    private var waiting: Pair<String, AiPage?>? = null
    private var isStoppedEarly = false
    private var isDiscarded = false

    val state: StateFlow<ChatState> = current.asStateFlow()

    /** The tab's title: the first question. */
    val title: String? get() = state.value.turns.firstOrNull()?.prompt?.take(100)

    /** Asks the chosen provider. Pass [page] only when the person asked about it; follow-ups keep it in mind. */
    fun ask(question: String, page: AiPage? = null) {
        val prompt = question.trim()
        if (prompt.isEmpty() || state.value.isAnswering) return
        require(isPrivate || page?.isPrivate != true) { "A private page belongs in a private chat" }
        if (!isLoaded) {
            waiting = waiting ?: (prompt to page)
            return
        }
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
                provider.answer(request).collect { text -> change { it.copy(text = text, answeredBy = provider.signature) } }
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
        if (!isLoaded) isStoppedEarly = true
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

    /** Stops for good and saves nothing more. */
    internal fun discard() {
        isDiscarded = true
        waiting = null
        stop()
    }

    private fun restore(turns: List<ChatTurn>) {
        isLoaded = true
        // An answer cut off with the app counts as stopped.
        current.value = ChatState(turns.map { if (it.complete) it else it.copy(complete = true, isStopped = true) })
        val (question, page) = waiting ?: return
        waiting = null
        ask(question, page)
        if (isStoppedEarly) stop()
    }

    private fun change(change: (ChatTurn) -> ChatTurn) {
        val turns = state.value.turns
        current.value = state.value.copy(turns = turns.dropLast(1) + change(turns.last()))
    }

    private fun finish(end: (ChatTurn) -> ChatTurn) {
        change { end(it).copy(complete = true) }
        current.value = state.value.copy(isAnswering = false, isSaved = true)
        save()
    }

    private fun save() {
        if (isPrivate || isDiscarded) return
        val written = files.save(id, state.value.turns)
        // Only the latest save tells; the ones before it are written all the same.
        saving?.cancel()
        saving = scope.launch {
            val isSaved = written.await()
            current.value = state.value.copy(isSaved = isSaved)
        }
    }

    init {
        if (!isPrivate) scope.launch { restore(files.load(id)) }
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
        open.remove(id)?.discard()
        files.delete(id)
    }

    /** Stops and forgets a chat whose tab closed; its file stays for the archive. */
    fun forget(id: String) {
        open.remove(id)?.stop()
    }
}
