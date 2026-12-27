package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.last
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ChatThreadTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val here = UnconfinedTestDispatcher()
    private val scope = CoroutineScope(SupervisorJob() + here)
    private val chats get() = File(folder.root, "chats")
    private val page = AiPage("Title", "https://example.com/", "Text")

    private fun store(provider: AiProvider, device: AiProvider = NoOnDeviceModel, disk: CoroutineDispatcher = here) =
        ChatStore(ChatFiles(chats, disk), scope, device) { provider }

    @Test(timeout = 10_000)
    fun `a talk remembers what ended well and its page, and comes back`() = runTest {
        val provider = FakeProvider(answers = arrayOf<Any>("First", Reason.LIMIT_REACHED, "Third"))
        val store = store(provider)
        val id = store.newId()
        val chat = store.open(id)
        chat.ask(" One ", page)
        chat.ask("Two")
        chat.ask("Three")

        assertEquals(listOf("One", "First", "Three"), provider.requests.last().messages.map { it.text })
        assertEquals(page, provider.requests.last().page)
        assertEquals(Reason.LIMIT_REACHED, chat.state.value.turns[1].failure?.reason)
        assertEquals("One", chat.title)
        assertTrue(chat.state.value.isSaved)
        assertSame(chat, store.open(id))
        assertEquals(chat.state.value.turns, store(provider).open(id).state.value.turns)

        val copy = store.files.copy(id)
        store.files.delete(id)
        assertEquals(chat.state.value.turns, store.files.load(copy))
        assertTrue(store.files.load(id).isEmpty())
    }

    @Test(timeout = 10_000)
    fun `a question goes with the last six turns, and the tab with 100 characters of the first`() {
        val provider = FakeProvider(answers = Array(8) { "Answer $it" })
        val chat = store(provider).run { open(newId()) }
        repeat(8) { chat.ask("$it".repeat(200)) }
        assertEquals(13, provider.requests.last().messages.size)
        assertEquals("1", provider.requests.last().messages.first().text.take(1))
        assertEquals("0".repeat(100), chat.title)
    }

    @Test(timeout = 10_000)
    fun `stop keeps the start of an answer, retry replaces it`() = runTest {
        val provider = FakeProvider(answers = arrayOf("hang", "Whole"))
        val chat = store(provider).run { open(newId()) }
        chat.ask("One", page)
        chat.ask("Ignored while answering")
        assertEquals("So far", chat.state.value.turns.single().text)
        assertTrue(chat.state.value.isAnswering)

        chat.stop()
        provider.cancelled.await()
        assertEquals(ChatTurn("One", "So far", complete = true, isStopped = true, page = page, answeredBy = "ChatGPT"), chat.state.value.turns.single())
        assertFalse(chat.state.value.isAnswering)

        provider.model = "gpt-6"
        chat.retry()
        assertEquals(ChatTurn("One", "Whole", complete = true, page = page, answeredBy = "ChatGPT (gpt-6)"), chat.state.value.turns.single())
    }

    @Test(timeout = 10_000)
    fun `an answer the app died in comes back stopped, and a closed tab stops one`() = runTest {
        val provider = FakeProvider(answers = arrayOf("hang"))
        val store = store(provider)
        val id = store.newId()
        store.open(id).ask("One")
        assertTrue(store(provider).open(id).state.value.turns.single().isStopped)

        store.forget(id)
        provider.cancelled.await()
        assertTrue(store.open(id).state.value.turns.single().isStopped)
    }

    @Test(timeout = 10_000)
    fun `a private chat stays on the device and leaves no file, and only a chat's id names one`() = runTest {
        val store = store(FakeProvider(answers = arrayOf("Cloud")), device = FakeProvider(answers = arrayOf("Hi")))
        val chat = store.open(store.newId(), isPrivate = true)
        chat.ask("Secret")
        assertEquals("Hi", chat.state.value.turns.single().text)
        assertNull(chats.list())
        store.files.delete("../../settings")
        assertTrue(store.files.load("../chats/x").isEmpty())
    }

    @Test(timeout = 10_000)
    fun `a slow disk holds nothing up and keeps the order`() = runTest {
        val disk = StandardTestDispatcher(testScheduler)
        val provider = FakeProvider(answers = arrayOf("First", "Second", "Third"))
        val store = store(provider, disk = disk)
        val id = store.newId()
        store.open(id).ask("One")
        // The question waits for the file, which may have a talk in it.
        assertTrue(provider.requests.isEmpty())
        disk.scheduler.advanceUntilIdle()
        assertEquals("First", store.open(id).state.value.turns.single().text)

        // Everything here is asked for before the disk does any of it.
        store.open(id).ask("Two")
        store.forget(id)
        val copy = store.files.copy(id)
        val reopened = store.open(id)
        reopened.ask("Three")
        val gone = store.open(store.newId())
        gone.ask("Four")
        store.discard(gone.id)
        disk.scheduler.advanceUntilIdle()
        assertEquals(listOf("One", "Two", "Three"), reopened.state.value.turns.map { it.prompt })
        assertEquals(listOf("One", "Two"), store.files.load(copy).map { it.prompt })
        assertEquals(setOf("$id.json", "$copy.json"), chats.list()?.toSet())
        assertEquals(3, provider.requests.size)
    }

    @Test(timeout = 10_000)
    fun `a chat left before its file was read keeps the question, stopped`() = runTest {
        val disk = StandardTestDispatcher(testScheduler)
        val store = store(FakeProvider(answers = arrayOf("hang")), disk = disk)
        val id = store.newId()
        store.open(id).ask("One")
        store.forget(id)
        disk.scheduler.advanceUntilIdle()
        val turn = store.files.load(id).single()
        assertEquals("One", turn.prompt)
        assertTrue(turn.isStopped)
    }

    @Test(timeout = 10_000)
    fun `a chat the disk refused stays in memory and says so`() = runTest {
        chats.writeText("a file where the folder should be")
        val store = store(FakeProvider(answers = arrayOf("First", "Second")))
        val id = store.newId()
        store.open(id).ask("One")
        assertFalse(store.open(id).state.value.isSaved)
        store.forget(id)
        assertEquals("First", store.open(id).state.value.turns.single().text)

        assertTrue(chats.delete())
        store.open(id).ask("Two")
        assertTrue(store.open(id).state.value.isSaved)
        assertEquals(2, ChatFiles(chats, here).load(id).size)
    }

    @Test(timeout = 10_000)
    fun `a summary comes in the app's language and is written again in a new one`() = runTest {
        val cloud = FakeProvider(answers = arrayOf("Главное", "Ana fikir"))
        var language = "ru"
        val summaries = PageSummaries(FakeProvider(AiProviderKind.ON_DEVICE), { language }) { cloud }
        assertEquals("Главное", summaries.summarize(page).last())
        language = "tr"
        assertEquals("Ana fikir", summaries.summarize(page).last())
        assertEquals(
            listOf("Russian", "Turkish"),
            cloud.requests.map { it.messages.single().text.substringAfter("answer in ").substringBefore(',') },
        )
    }

    @Test(timeout = 10_000)
    fun `a page is summarized once, a private one always, and only on the device`() = runTest {
        val device = FakeProvider(AiProviderKind.ON_DEVICE, 1000, "Private one", "Private two")
        val cloud = FakeProvider(answers = arrayOf("Lead\n## Point\nMore"))
        val summaries = PageSummaries(device) { cloud }

        assertEquals(listOf("L", "Lead\n## Point\nMore"), summaries.summarize(page).toList())
        assertEquals(listOf("Lead\n## Point\nMore"), summaries.summarize(page).toList())
        assertEquals("", cloud.requests.single().page!!.url)
        assertEquals("ChatGPT", summaries.answeredBy(page))
        val hidden = page.copy(isPrivate = true)
        assertEquals("Private one", summaries.summarize(hidden).last())
        assertEquals("Private two", summaries.summarize(hidden).last())
        assertNull(summaries.cached(hidden))
        assertEquals("Gemini Nano", summaries.answeredBy(hidden))
        assertEquals(Reason.NOTHING_TO_READ, failure { summaries.summarize(page.copy(text = " ")).last() }.reason)
        assertEquals(
            listOf(SummaryParagraph.Kind.LEAD, SummaryParagraph.Kind.HEADING, SummaryParagraph.Kind.BODY),
            summaryParagraphs(summaries.cached(page)!!).map { it.kind },
        )
    }
}
