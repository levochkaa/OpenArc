package com.levochkaa.openarc.data.ai

import android.system.ErrnoException
import android.system.OsConstants
import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.last
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class GeminiTest {
    private val server = MockWebServer()
    private val key = "test-key-0123456789abcd"

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private fun gemini(secrets: SecretStore = MemorySecrets("gemini" to key)) =
        Gemini(secrets, testSettings(), aiHttpClient(), server.url("/v1beta").toString())

    private fun chunk(text: String, end: String = "") =
        """{"candidates":[{"content":{"parts":[{"text":"$text"}],"role":"model"}$end,"index":0}]}"""

    @Test(timeout = 10_000)
    fun `an answer streams`() = runBlocking {
        server.enqueue(events(chunk("Because"), chunk(" so."), chunk("", ""","finishReason":"STOP"""")))

        assertEquals(listOf("Because", "Because so."), gemini().stream(question()).toList())

        val request = server.takeRequest()
        assertEquals("/v1beta/models/gemini-helium:streamGenerateContent?alt=sse", request.target)
        assertEquals(key, request.headers["x-goog-api-key"])
        assertEquals(
            """{"systemInstruction":{"parts":[{"text":"Be brief."}]},"contents":[{"role":"user","parts":""" +
                """[{"text":"Why?"}]}],"store":false,"generationConfig":{"thinkingConfig":{"thinkingLevel":"LOW"}}}""",
            request.body!!.utf8(),
        )
    }

    @Test(timeout = 10_000)
    fun `a stream cut short is a network failure, a blocked one says so`() = runBlocking {
        server.enqueue(events(chunk("Beca")))
        assertEquals(Reason.NO_NETWORK, failure { gemini().stream(question()).last() }.reason)

        server.enqueue(events("""{"promptFeedback":{"blockReason":"SAFETY"}}"""))
        assertEquals(Reason.BLOCKED, failure { gemini().stream(question()).last() }.reason)
    }

    @Test(timeout = 10_000)
    fun `each refusal has its own reason`() = runBlocking {
        val wrongKey = """{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.",""" +
            """"status":"INVALID_ARGUMENT","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo",""" +
            """"reason":"API_KEY_INVALID","domain":"googleapis.com"}]}}"""
        val region = """{"error":{"code":400,"message":"User location is not supported for the API use.",""" +
            """"status":"FAILED_PRECONDITION"}}"""
        val limit = """{"error":{"code":429,"message":"You exceeded your current quota.","status":"RESOURCE_EXHAUSTED",""" +
            """"details":[{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"34s"}]}}"""
        val cases = listOf(
            reply(400, wrongKey) to Reason.WRONG_KEY,
            reply(400, region) to Reason.REGION_NOT_SUPPORTED,
            reply(402, "{}") to Reason.PAYMENT_REQUIRED,
            reply(403, "{}") to Reason.ACCESS_DENIED,
            reply(404, "{}") to Reason.MODEL_UNAVAILABLE,
            reply(429, limit) to Reason.LIMIT_REACHED,
            reply(503, "{}") to Reason.BUSY,
            reply(500, "not JSON") to Reason.SERVICE,
        )
        for ((reply, reason) in cases) {
            server.enqueue(reply)
            val failure = failure { gemini().stream(question()).last() }
            assertEquals(reason, failure.reason)
            if (reason == Reason.LIMIT_REACHED) assertEquals(34, failure.retryAfterSeconds)
        }
        server.close()
        assertEquals(Reason.NO_NETWORK, failure { gemini().stream(question()).last() }.reason)
    }

    @Test(timeout = 10_000)
    fun `a key is saved only once Google takes it, and only its end is shown`() = runBlocking {
        val secrets = MemorySecrets()
        val gemini = gemini(secrets)
        assertEquals(KeyProblem.NOT_A_KEY, gemini.saveKey("два слова"))
        server.enqueue(reply(400, """{"error":{"details":[{"reason":"API_KEY_INVALID"}]}}"""))
        assertEquals(Reason.WRONG_KEY, failure { gemini.saveKey(key) }.reason)
        assertTrue(secrets.values.isEmpty())

        val chat = """"supportedGenerationMethods":["generateContent","countTokens"]"""
        server.enqueue(
            reply(
                200,
                """{"models":[{"name":"models/gemini-3-flash","displayName":"Gemini 3 Flash",$chat},""" +
                    """{"name":"models/gemini-3-flash-image","displayName":"Image",$chat},""" +
                    """{"name":"models/gemini-embedding-1","supportedGenerationMethods":["embedContent"]}]}""",
            ),
        )
        assertNull(gemini.saveKey(" $key\n"))

        assertEquals("…abcd", gemini.keyHint.value)
        assertEquals(listOf(GeminiModel("gemini-3-flash", "Gemini 3 Flash")), gemini.models.value)
        assertEquals("gemini-3-flash", gemini.model)
        assertTrue(gemini.isReady())
        gemini.removeKey()
        assertNull(gemini.keyHint.value)
        assertFalse(gemini.isReady())
    }

    @Test
    fun `a key the device did not store says why and leaves the old one`() {
        fun save(error: IOException): KeyProblem? {
            val key = ApiKey(
                object : SecretStore {
                    override fun read(name: String) = "old-key-0123456789wxyz"

                    override fun write(name: String, value: String?) = throw error
                },
                "gemini",
            )
            return key.save(this.key).also { assertEquals("…wxyz", key.hint.value) }
        }
        val full = IOException("Failed to create new file", IOException(ErrnoException("open", OsConstants.ENOSPC)))
        assertEquals(KeyProblem.NO_SPACE, save(full))
        assertEquals(KeyProblem.NOT_STORED, save(IOException(GeneralSecurityException())))
    }

    @Test(timeout = 10_000)
    fun `cancelling ends the request`() = runBlocking {
        // The rest of the body would take minutes.
        val body = "data: ${chunk("Beca")}\n\n" + "data: ${chunk("x")}\n\n".repeat(1000)
        server.enqueue(MockResponse.Builder().body(body).throttleBody(chunk("Beca").length + 8L, 1, TimeUnit.SECONDS).build())
        val client = aiHttpClient()
        val gemini = Gemini(MemorySecrets("gemini" to key), testSettings(), client, server.url("/v1beta").toString())

        assertEquals("Beca", gemini.stream(question()).first())
        repeat(100) { if (client.dispatcher.runningCallsCount() > 0) Thread.sleep(20) }
        assertEquals(0, client.dispatcher.runningCallsCount())
    }
}
