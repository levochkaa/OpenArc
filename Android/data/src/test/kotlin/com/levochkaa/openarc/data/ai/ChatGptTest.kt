package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URLEncoder
import kotlin.random.Random
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.flow.last
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import mockwebserver3.MockWebServer
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class ChatGptTest {
    private val server = MockWebServer()
    /** Below the ports the system hands out, or another socket takes it before the sign-in listens. */
    private val port = generateSequence { Random.nextInt(20_000, 30_000) }.first { port ->
        runCatching { ServerSocket(port).close() }.isSuccess
    }
    private val models = """{"data":[{"id":"gpt-6-terra"},{"id":"gpt-6.9-luna"},{"id":"gpt-6.10-luna"},{"id":"gpt-image-2"}]}"""

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private fun signedIn(expires: Long = Long.MAX_VALUE) = MemorySecrets(
        "chatgpt" to Json.encodeToString(ChatGptCredential("old", "refresh-1", expires, "client-1")),
        "chatgpt.client" to "client-1",
    )

    private fun account(secrets: SecretStore) = ChatGptAccount(
        secrets, aiHttpClient(), server.url("/authorize").toString(), server.url("/token").toString(), port,
    )

    private fun chat(secrets: SecretStore) = ChatGpt(account(secrets), aiHttpClient(), server.url("/v1").toString())

    private fun token(access: String, refresh: String) = reply(
        200,
        """{"access_token":"$access","refresh_token":"$refresh","expires_in":3600,"scope":"openid chatgpt.tokens.use.direct"}""",
    )

    private fun answer(text: String) = events(
        """{"type":"response.output_text.delta","delta":"$text"}""",
        """{"type":"response.completed","response":{}}""",
    )

    private suspend fun get(url: HttpUrl) = OkHttpClient().send(Request.Builder().url(url).build())

    @Test(timeout = 10_000)
    fun `sign-in takes only the answer to its own request`() = runBlocking {
        val secrets = MemorySecrets()
        val account = account(secrets)
        server.enqueue(token("access-1", "refresh-1"))
        val opened = CompletableDeferred<HttpUrl>()
        val signIn = async(Dispatchers.Default) { account.signIn("Done & <done>") { opened.complete(it.toHttpUrl()) } }

        val page = opened.await()
        assertEquals("S256", page.queryParameter("code_challenge_method"))
        val redirect = page.queryParameter("redirect_uri")!!.toHttpUrl()
        assertEquals("http://127.0.0.1:$port/auth/callback", redirect.toString())
        val forged = redirect.newBuilder().addQueryParameter("state", "guess").addQueryParameter("code", "evil").build()
        assertEquals(404, get(forged).status)
        assertTrue(account.state.value.isSigningIn)
        val real = redirect.newBuilder().addQueryParameter("state", page.queryParameter("state"))
            .addQueryParameter("client_id", "client-1").addQueryParameter("code", "code-1").build()
        assertTrue("Done &amp; &lt;done>" in get(real).body)
        signIn.await()

        val form = server.takeRequest().body!!.utf8()
        assertTrue("grant_type=authorization_code&code=code-1&code_verifier=" in form)
        assertTrue("redirect_uri=" + URLEncoder.encode(redirect.toString(), "UTF-8") in form)
        val verifier = Regex("code_verifier=([^&]+)").find(form)!!.groupValues[1]
        assertEquals(page.queryParameter("code_challenge"), ChatGptAccount.challenge(verifier))
        assertEquals(ChatGptState(isSignedIn = true, isRegistered = true), account.state.value)
        assertEquals("access-1", account.token())
        account.signOut()
        assertEquals(ChatGptState(isRegistered = true), account.state.value)
        assertNull(secrets.read("chatgpt"))
    }

    @Test(timeout = 10_000)
    fun `cancelling a sign-in frees the port`() = runBlocking {
        val account = account(MemorySecrets())
        repeat(2) {
            val opened = CompletableDeferred<Unit>()
            val signIn = async(Dispatchers.Default) { account.signIn("") { opened.complete(Unit) } }
            opened.await()
            signIn.cancel()
            signIn.join()
            assertFalse(account.state.value.isSigningIn)
        }
        // The same address the sign-in listens on: beside a wildcard socket macOS lets it bind.
        ServerSocket(port, 1, InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))).use {
            assertEquals(Reason.PORT_IN_USE, failure { account.signIn("") {} }.reason)
        }
    }

    @Test(timeout = 10_000)
    fun `an old token is renewed once for everyone waiting`() = runBlocking {
        val account = account(signedIn(expires = 0))
        server.enqueue(token("new", "refresh-2"))

        val tokens = List(5) { async(Dispatchers.Default) { account.token() } }.awaitAll()

        assertEquals(List(5) { "new" }, tokens)
        assertEquals(1, server.requestCount)
        assertTrue("grant_type=refresh_token&refresh_token=refresh-1" in server.takeRequest().body!!.utf8())
    }

    @Test(timeout = 10_000)
    fun `a renewed token the disk refuses goes on and is saved later`() = runBlocking {
        val secrets = signedIn(expires = 0)
        val account = account(secrets)
        secrets.refuses = true
        server.enqueue(token("new", "refresh-2"))
        assertEquals("new", account.token())
        assertEquals("new", account.token())
        assertTrue("refresh-1" in secrets.read("chatgpt")!!)

        secrets.refuses = false
        assertEquals("new", account.token())
        assertTrue("refresh-2" in secrets.read("chatgpt")!!)
        assertEquals(1, server.requestCount)

        secrets.refuses = true
        server.enqueue(token("newer", "refresh-3"))
        assertEquals("newer", account.token(rejected = "new"))
        account.signOut()
        assertEquals(Reason.SIGN_IN_REQUIRED, failure { account.token() }.reason)
    }

    @Test(timeout = 10_000)
    fun `a revoked sign-in ends, a server failure does not end it`() = runBlocking {
        val secrets = signedIn(expires = 0)
        val account = account(secrets)
        server.enqueue(reply(503, ""))
        assertEquals(Reason.BUSY, failure { account.token() }.reason)
        assertNotNull(secrets.read("chatgpt"))
        server.enqueue(reply(400, """{"error":"invalid_grant"}"""))
        assertEquals(Reason.SIGN_IN_REQUIRED, failure { account.token() }.reason)
        assertFalse(account.state.value.isSignedIn)
    }

    @Test(timeout = 10_000)
    fun `a refused token is renewed and the lightest model that works answers`() = runBlocking {
        val chat = chat(signedIn())
        server.enqueue(reply(401, "{}"))
        server.enqueue(token("new", "refresh-2"))
        server.enqueue(reply(200, models))
        server.enqueue(reply(404, """{"error":{"code":"model_not_found"}}"""))
        server.enqueue(answer("Because."))
        server.enqueue(answer("Again."))

        assertEquals(listOf("Because."), chat.stream(question()).toList())
        assertEquals("Again.", chat.stream(question()).last())
        assertEquals("ChatGPT (gpt-6.9-luna)", chat.signature)

        val requests = List(6) { server.takeRequest() }
        assertEquals(listOf("/v1/models", "/token", "/v1/models", "/v1/responses", "/v1/responses", "/v1/responses"), requests.map { it.target })
        assertEquals("Bearer old", requests[0].headers["Authorization"])
        assertEquals("Bearer new", requests[3].headers["Authorization"])
        val bodies = requests.drop(3).map { parseObject(it.body!!.utf8()) }
        assertEquals(listOf("gpt-6.10-luna", "gpt-6.9-luna", "gpt-6.9-luna"), bodies.map { it.text("model") })
        assertEquals(listOf("false", "false", "false"), bodies.map { it.text("store") })
    }

    @Test(timeout = 10_000)
    fun `limits and regions have their own reasons`() = runBlocking {
        val chat = chat(signedIn())
        server.enqueue(reply(200, models))
        server.enqueue(reply(429, """{"error":{"code":"rate_limit_exceeded","message":"Try later."}}"""))
        assertEquals(AiFailure(Reason.LIMIT_REACHED, 429, "Try later."), failure { chat.stream(question()).last() })
        server.enqueue(reply(200, models))
        server.enqueue(reply(403, """{"error":{"code":"unsupported_country_region_territory"}}"""))
        assertEquals(Reason.REGION_NOT_SUPPORTED, failure { chat.stream(question()).last() }.reason)
        server.enqueue(reply(200, models))
        server.enqueue(events("""{"type":"response.failed","response":{"error":{"code":"server_is_overloaded"}}}"""))
        assertEquals(Reason.BUSY, failure { chat.stream(question()).last() }.reason)
    }

    @Test(timeout = 10_000)
    fun `Whisper gets the recording and names a wrong key`() = runBlocking {
        val whisper = Whisper(MemorySecrets("openai" to "sk-test-000000"), aiHttpClient(), server.url("/v1").toString())
        server.enqueue(reply(200, """{"text":" Hello. "}"""))
        assertEquals("Hello.", whisper.transcribe(Dictation.wav(ByteArray(320)), "pt-BR"))
        val body = server.takeRequest().body!!.utf8()
        assertTrue("name=\"language\"" in body && "\r\n\r\npt\r\n" in body && "RIFF" in body)
        server.enqueue(reply(401, "{}"))
        assertEquals(Reason.WRONG_KEY, failure { whisper.transcribe(ByteArray(0), null) }.reason)
    }
}
