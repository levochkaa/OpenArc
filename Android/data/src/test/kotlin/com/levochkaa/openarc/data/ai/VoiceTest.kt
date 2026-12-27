package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.ai.AiFailure.Reason
import com.levochkaa.openarc.data.ai.SpeechPause.Verdict
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class VoiceTest {
    private class FakeInput : VoiceInput {
        var listener: VoiceInput.Listener? = null
        var language: String? = null

        override fun start(language: String?, listener: VoiceInput.Listener) {
            this.language = language
            this.listener = listener
        }
        override fun finish() = Unit
        override fun stop() {
            listener = null
        }
    }

    private class FakeOutput : VoiceOutput {
        val said = mutableListOf<String>()
        val languages = mutableListOf<String>()
        var end = CompletableDeferred<Unit>()

        override suspend fun speak(text: String, language: String) {
            said += text
            languages += language
            end.await()
        }
        override fun release() = Unit
    }

    private class Log : VoiceAssistant.Listener {
        val events = mutableListOf<String>()
        val answers = mutableListOf<String>()

        override fun onPhase(phase: VoiceAssistant.Phase) {
            events += phase.name
        }
        override fun onText(text: String) {
            events += text
        }
        override fun onAnswer(text: String, answeredBy: String) {
            answers += "$answeredBy: $text"
        }
        override fun onLevel(level: Float) = Unit
        override fun onSearch(question: String) {
            events += "search $question"
        }
        override fun onFinish(failure: AiFailure?) {
            events += listOfNotNull("finish", failure?.reason).joinToString(" ")
        }
    }

    private val input = FakeInput()
    private val output = FakeOutput()
    private val log = Log()
    private val page = AiPage("Title", "https://example.com/", "Text")

    private fun TestScope.assistant(device: AiProvider, cloud: AiProvider) =
        VoiceAssistant(input, output, backgroundScope, device) { cloud }

    private fun TestScope.say(text: String) {
        input.listener!!.onText(text)
        advanceTimeBy(1300)
        runCurrent()
    }

    @Test(timeout = 10_000)
    fun `it answers aloud about the page and listens again`() = runTest {
        val device = FakeProvider(AiProviderKind.ON_DEVICE, 1000, "Yes.", Reason.BLOCKED)
        assistant(device, FakeProvider()).start(page, "en-US", "Sorry.", log)
        say("Is it?")
        assertEquals(listOf("LISTENING", "Is it?", "THINKING", "Yes.", "SPEAKING"), log.events)
        assertEquals(page, device.requests.single().page)

        output.end.complete(Unit)
        runCurrent()
        say("Sure?")
        assertEquals(listOf("Is it?", "Yes.", "Sure?"), device.requests.last().messages.map { it.text })
        assertEquals(listOf("Yes.", "Sorry."), output.said)
        // An apology is the app's own.
        assertEquals(listOf("Gemini Nano: Yes."), log.answers)
    }

    @Test(timeout = 10_000)
    fun `it is told to answer in the language it listens and speaks in`() = runTest {
        val device = FakeProvider(AiProviderKind.ON_DEVICE, 1000, "Evet.")
        assistant(device, FakeProvider()).start(page, "tr-TR", "", log)
        assertEquals("tr-TR", input.language)
        say("Bu ne?")
        val instructions = device.requests.single().instructions
        assertTrue(instructions, "Always answer in Turkish (" in instructions)
        assertEquals(listOf("tr-TR"), output.languages)
    }

    @Test(timeout = 10_000)
    fun `a cloud provider hears the question but not the page, and nothing from a private tab`() = runTest {
        val device = FakeProvider(AiProviderKind.ON_DEVICE).apply { ready = false }
        val cloud = FakeProvider(answers = arrayOf("Yes."))
        assistant(device, cloud).start(page, "en-US", "", log)
        say("Is it?")
        assertNull(cloud.requests.single().page)

        val private = Log()
        assistant(device, cloud).start(page.copy(isPrivate = true), "en-US", "", private)
        say("Is it?")
        assertEquals("search Is it?", private.events.last())
        assertEquals(1, cloud.requests.size)
    }

    @Test(timeout = 10_000)
    fun `a question waits for 1200 ms of silence and takes 6000 characters of the page`() = runTest {
        val device = FakeProvider(AiProviderKind.ON_DEVICE, 9000, "Yes.")
        assistant(device, FakeProvider()).start(page.copy(text = "a".repeat(7000)), "en-US", "", log)
        input.listener!!.onText("Is")
        advanceTimeBy(1000)
        input.listener!!.onText("Is it?")
        advanceTimeBy(1199)
        assertTrue(device.requests.isEmpty())
        advanceTimeBy(2)
        assertEquals("Is it?", device.requests.single().messages.single().text)
        assertEquals(6000, device.requests.single().page!!.text.length)
    }

    @Test(timeout = 10_000)
    fun `silence ends it`() = runTest {
        assistant(FakeProvider(), FakeProvider()).start(null, "en-US", "", log)
        input.listener!!.onEnd(null)
        assertEquals("finish", log.events.last())

        val refused = Log()
        assistant(FakeProvider(), FakeProvider()).start(null, "en-US", "", refused)
        input.listener!!.onEnd(AiFailure(Reason.WRONG_KEY))
        assertEquals("finish WRONG_KEY", refused.events.last())
    }

    @Test(timeout = 10_000)
    fun `a recording ends after a pause, or when nobody speaks`() {
        val silent = SpeechPause()
        assertEquals(Verdict.LISTENING, silent.hear(0.1f, 0))
        assertEquals(Verdict.NOTHING_SAID, silent.hear(0.1f, 8000))

        val speech = SpeechPause()
        assertEquals(Verdict.LISTENING, speech.hear(0.6f, 0))
        assertEquals(Verdict.LISTENING, speech.hear(0.1f, 9000))
        assertEquals(Verdict.LISTENING, speech.hear(0.6f, 10_000))
        assertEquals(Verdict.LISTENING, speech.hear(0.1f, 10_100))
        assertEquals(Verdict.DONE, speech.hear(0.1f, 11_400))
        assertEquals(Verdict.DONE, speech.hear(0.6f, 60_000))
    }

    @Test(timeout = 10_000)
    fun `sound levels and the WAV header`() {
        assertEquals(0f, Dictation.soundLevel(ByteArray(200), 200))
        val loud = ByteArray(200) { if (it % 2 == 0) 0 else 0x7F }
        assertTrue(Dictation.soundLevel(loud, 200) > 0.95f)
        val wav = Dictation.wav(loud)
        assertEquals("RIFF", String(wav, 0, 4))
        assertEquals(244, wav.size)
    }
}
