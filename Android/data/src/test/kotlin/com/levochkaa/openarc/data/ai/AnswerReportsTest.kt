package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.ai.AnswerReport.Reason
import com.levochkaa.openarc.data.ai.AnswerReports.Result
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import mockwebserver3.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class AnswerReportsTest {
    private val server = MockWebServer()

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private val reports get() = AnswerReports(aiHttpClient(), "0.6.3") { server.url("").toString().trimEnd('/') }

    private fun report(answer: String = "Because.", comment: String = "", model: String? = "Gemini (gemini-3-flash)") =
        AnswerReport(Reason.HARMFUL, comment, answer, model, "0.6.3")

    @Test(timeout = 10_000)
    fun `a report is one message and nothing else`() = runBlocking {
        server.enqueue(reply(202, """{"accepted":true}"""))
        assertEquals(Result.SENT, reports.send(report("Mix \"both\".\n\nThen drink.", " It is\npoison. ")))

        val request = server.takeRequest()
        assertEquals("POST /v1/issues", "${request.method} ${request.target}")
        assertEquals(
            buildJsonObject {
                put(
                    "message",
                    JsonPrimitive(
                        "AI answer report (Android 0.6.3)\nModel: Gemini (gemini-3-flash)\nReason: dangerous or harmful\n" +
                            "Comment: It is poison.\n\nMix \"both\".\n\nThen drink.",
                    ),
                )
            },
            parseObject(request.body!!.utf8()),
        )
        assertEquals(null, request.headers["Authorization"])
        assertEquals(null, request.headers["Cookie"])
    }

    @Test(timeout = 10_000)
    fun `an address for a reply goes beside the message`() = runBlocking {
        server.enqueue(reply(202, """{"accepted":true}"""))
        assertEquals(Result.SENT, reports.send(report(), AnswerReports.replyEmail(" reader@example.com ")))
        val sent = parseObject(server.takeRequest().body!!.utf8())!!
        assertEquals(setOf("message", "email"), sent.keys)
        assertEquals(JsonPrimitive("reader@example.com"), sent["email"])
        for (wrong in listOf("", " ", "reader", "reader@example", "a@example.com, b@example.com")) assertEquals(null, AnswerReports.replyEmail(wrong))
    }

    @Test
    fun `a long answer is cut to what the server takes, and the report shows the cut one`() {
        val whole = report("a".repeat(7000))
        assertEquals(7000, whole.answer.length)

        val cut = report("a".repeat(9000))
        assertEquals(8000, cut.message.length)
        assertTrue(cut.message.endsWith("a…"))
        assertTrue(cut.message.endsWith("\n\n" + cut.answer))

        val commented = report("a".repeat(9000), comment = "b".repeat(2000), model = "m".repeat(500))
        assertEquals(8000, commented.message.length)
        assertTrue("b".repeat(AnswerReport.COMMENT_LIMIT - 1) + "…\n\n" in commented.message)
        assertTrue(commented.answer.length > 6000)
    }

    @Test
    fun `no letter is cut in two, and what the server cannot keep is left out`() {
        for (start in listOf("", "a")) {
            val answer = report(start + "😀".repeat(5000)).answer
            assertFalse(answer.dropLast(1).last().isHighSurrogate())
            assertTrue(answer.endsWith("😀…"))
        }
        assertEquals("ab", report("a\u0000b\n").answer)
        assertTrue("\nModel: unknown\n" in report(model = null).message)
    }

    @Test(timeout = 10_000)
    fun `each refusal says whether to wait`() = runBlocking {
        val cases = listOf(
            reply(429, "{}") to Result.TOO_MANY,
            reply(500, "{}") to Result.FAILED,
            reply(400, "{}") to Result.FAILED,
            // A page of a network that wants a sign-in.
            reply(200, "<html>") to Result.FAILED,
            reply(202, "<html>") to Result.FAILED,
        )
        for ((reply, result) in cases) {
            server.enqueue(reply)
            assertEquals(result, reports.send(report()))
        }
        val gone = reports
        val address = server.url("").toString().trimEnd('/')
        server.close()
        assertEquals(Result.FAILED, AnswerReports(aiHttpClient(), gone.version) { address }.send(report()))
    }
}
