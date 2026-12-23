package com.levochkaa.openarc.data.ai

import com.levochkaa.openarc.data.ai.AiFailure.Reason
import java.io.IOException
import java.net.BindException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import java.util.UUID
import kotlin.math.roundToLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.FormBody
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request

data class ChatGptState(
    val isSignedIn: Boolean = false,
    val isSigningIn: Boolean = false,
    /** This device signed in before: offer Use Another Account beside Sign In. */
    val isRegistered: Boolean = false,
)

/** Tokens for the OpenAI API that draw on the person's own ChatGPT plan. */
@Serializable
internal data class ChatGptCredential(
    val access: String,
    val refresh: String,
    /** Milliseconds since 1970, a few minutes before the token really expires. */
    val expires: Long,
    /** The client OpenAI registered for this sign-in; renewing needs it. */
    val clientId: String,
)

/**
 * Sign in with ChatGPT, as the iOS app does it: a public client with no secret, PKCE, and OpenAI's page in a browser
 * tab that goes back to a loopback address this app listens on while the sign-in lasts.
 */
class ChatGptAccount internal constructor(
    private val secrets: SecretStore,
    private val client: OkHttpClient,
    private val authorizeUrl: String = "https://auth.openai.com/api/accounts/authorize",
    private val tokenUrl: String = "https://auth.openai.com/api/accounts/oauth/token",
    private val port: Int = 1455,
) {
    private val renewal = Mutex()

    /** What the disk did not take yet. OpenAI has dropped the token this one replaced, so the process goes on with it. */
    @Volatile
    private var unsaved: ChatGptCredential? = null
    private val current by lazy {
        MutableStateFlow(ChatGptState(credential() != null, isRegistered = secrets.read(CLIENT) != null))
    }

    val state: StateFlow<ChatGptState> get() = current.asStateFlow()

    /** Called after a sign-out, with the choices that depend on the account. */
    internal var onSignOut: () -> Unit = {}

    /**
     * Signs in and returns when it is done. [openPage] gets OpenAI's address to open in a tab; close that tab when
     * this returns or fails. Cancel the coroutine when the person closes the tab. [donePage] is the text the tab ends
     * on. HTTPS-only browsing must let `http://127.0.0.1` through.
     */
    suspend fun signIn(donePage: String, anotherAccount: Boolean = false, openPage: (String) -> Unit) {
        if (current.value.isSigningIn) return
        current.update { it.copy(isSigningIn = true) }
        try {
            val registered = if (anotherAccount) null else secrets.read(CLIENT)
            val request = SignInRequest(registered)
            listen().use { server ->
                openPage(request.url(authorizeUrl.toHttpUrl(), device(), redirect()).toString())
                val callback = withContext(Dispatchers.IO) { waitForCallback(server, request.state, donePage) }
                val clientId = callback.queryParameter("client_id")?.trim() ?: registered
                val code = callback.queryParameter("code")
                if (clientId.isNullOrEmpty() || code.isNullOrEmpty()) throw AiException(Reason.SERVICE)
                exchange(
                    clientId,
                    "grant_type" to "authorization_code",
                    "code" to code,
                    "code_verifier" to request.verifier,
                    "redirect_uri" to redirect(),
                )
            }
        } finally {
            current.update { it.copy(isSigningIn = false) }
        }
    }

    /** Forgets the tokens. OpenAI's registration of this device stays for the next sign-in. */
    fun signOut() {
        unsaved = null
        secrets.write(TOKENS, null)
        current.update { it.copy(isSignedIn = false) }
        onSignOut()
    }

    /** A token that works now. [rejected] is one OpenAI just refused. */
    internal suspend fun token(rejected: String? = null): String = renewal.withLock {
        unsaved?.let(::save)
        val credential = credential() ?: throw AiException(Reason.SIGN_IN_REQUIRED)
        if (credential.access != rejected && credential.expires > System.currentTimeMillis()) {
            return@withLock credential.access
        }
        exchange(credential.clientId, "grant_type" to "refresh_token", "refresh_token" to credential.refresh).access
    }

    /** Refresh tokens rotate: once asked for, a new one must be kept even if nobody waits for it any more. */
    private suspend fun exchange(
        clientId: String,
        vararg fields: Pair<String, String>,
    ) = withContext(NonCancellable + Dispatchers.IO) {
        val isRenewal = fields.any { it.first == "refresh_token" }
        val form = FormBody.Builder().add("client_id", clientId).add("resource", RESOURCE)
        for ((name, value) in fields) form.add(name, value)
        val reply = client.send(Request.Builder().url(tokenUrl).post(form.build()).build())
        if (reply.status != 200) {
            if (isRenewal && isRevoked(reply)) signOut()
            val reason = if (reply.status >= 500) Reason.BUSY else Reason.SIGN_IN_REQUIRED
            throw AiException(AiFailure(reason, reply.status))
        }
        val credential = credential(reply.body, clientId)
        // Signed out while the token was on its way.
        if (isRenewal && credential() == null) throw AiException(Reason.SIGN_IN_REQUIRED)
        save(credential)
        current.update { it.copy(isSignedIn = true, isRegistered = true) }
        credential
    }

    private fun save(credential: ChatGptCredential) {
        unsaved = credential
        try {
            secrets.write(TOKENS, Json.encodeToString(credential))
            secrets.write(CLIENT, credential.clientId)
            unsaved = null
        } catch (_: IOException) {
            // A full disk; the next request tries again.
        }
    }

    private fun credential(): ChatGptCredential? = unsaved ?: try {
        secrets.read(TOKENS)?.let { Json.decodeFromString<ChatGptCredential>(it) }
    } catch (_: SerializationException) {
        null
    }

    private fun redirect() = "http://127.0.0.1:$port/auth/callback"

    /** Names this installation to OpenAI. */
    private fun device(): String =
        secrets.read(DEVICE) ?: UUID.randomUUID().toString().also {
            try {
                secrets.write(DEVICE, it)
            } catch (_: IOException) {
                // The next sign-in names it again.
            }
        }

    private suspend fun listen(): ServerSocket = withContext(Dispatchers.IO) {
        val server = ServerSocket()
        try {
            server.reuseAddress = true
            server.bind(InetSocketAddress(InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1)), port))
            // `accept` cannot be cancelled, so it wakes up to look.
            server.soTimeout = 200
        } catch (error: BindException) {
            server.close()
            throw AiException(Reason.PORT_IN_USE, error)
        }
        server
    }

    /** Any app on the phone can reach the port, so a request with another state is not an answer. */
    private suspend fun waitForCallback(server: ServerSocket, state: String, donePage: String): HttpUrl {
        while (true) {
            currentCoroutineContext().ensureActive()
            val connection = try {
                server.accept()
            } catch (_: SocketTimeoutException) {
                continue
            }
            val address = connection.use { serve(it, state, donePage) } ?: continue
            if (address.queryParameter("error") != null) {
                val message = address.queryParameter("error_description") ?: address.queryParameter("error").orEmpty()
                throw AiException(AiFailure(Reason.SIGN_IN_DENIED, message = message.take(300)))
            }
            return address
        }
    }

    private fun serve(connection: Socket, state: String, donePage: String): HttpUrl? = try {
        connection.soTimeout = 2000
        // "GET /auth/callback?code=… HTTP/1.1"
        val reader = connection.getInputStream().bufferedReader()
        val target = reader.readLine().orEmpty().split(' ').getOrNull(1).orEmpty()
        // Unread headers would reset the connection before the page arrives.
        reader.lineSequence().takeWhile { it.isNotEmpty() }.count()
        val address = "http://127.0.0.1:$port$target".toHttpUrlOrNull()
            ?.takeIf { it.encodedPath == "/auth/callback" && it.queryParameter("state") == state }
        val text = if (address == null) "Not found" else donePage
        val page = """<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">""" +
            """<title>OpenArc</title><body style="font: 15px sans-serif; display: grid; place-items: center; """ +
            """height: 90vh; color: #333">${text.replace("&", "&amp;").replace("<", "&lt;")}</body>"""
        val body = page.toByteArray()
        val head = "HTTP/1.1 ${if (address == null) "404 Not Found" else "200 OK"}\r\n" +
            "Content-Type: text/html; charset=utf-8\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n"
        connection.getOutputStream().run {
            write(head.toByteArray() + body)
            flush()
        }
        address
    } catch (_: IOException) {
        null
    }

    private class SignInRequest(private val registered: String?) {
        val verifier = randomValue()
        val state = randomValue()

        fun url(page: HttpUrl, device: String, redirect: String): HttpUrl = page.newBuilder().apply {
            addQueryParameter("client_id", registered ?: "dynamic_agent_client")
            addQueryParameter("ext_agent_host_id", "urn:uuid:$device")
            addQueryParameter("response_type", "code")
            addQueryParameter("redirect_uri", redirect)
            addQueryParameter("resource", RESOURCE)
            addQueryParameter("scope", "openid profile email offline_access resource.invoke $TOKEN_SCOPE")
            addQueryParameter("state", state)
            addQueryParameter("code_challenge", challenge(verifier))
            addQueryParameter("code_challenge_method", "S256")
            addQueryParameter("nonce", randomValue())
            if (registered == null) addQueryParameter("agent_name_hint", "OpenArc")
        }.build()
    }

    internal companion object {
        const val RESOURCE = "https://api.openai.com/v1"
        private const val TOKEN_SCOPE = "chatgpt.tokens.use.direct"
        private const val TOKENS = "chatgpt"
        private const val CLIENT = "chatgpt.client"
        private const val DEVICE = "chatgpt.device"

        /** A token is renewed this long before it expires, so no request starts with one about to. */
        private const val EXPIRY_MARGIN = 180

        private val encoder = Base64.getUrlEncoder().withoutPadding()

        private fun randomValue(): String =
            encoder.encodeToString(ByteArray(32).also(SecureRandom()::nextBytes))

        fun challenge(verifier: String): String =
            encoder.encodeToString(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))

        private fun isRevoked(reply: Reply) =
            "invalid_grant" in reply.body || Regex("refresh_token_(expired|reused|invalidated)") in reply.body

        fun credential(body: String, clientId: String, now: Long = System.currentTimeMillis()): ChatGptCredential {
            val answer = parseObject(body)
            val access = answer.text("access_token")
            val refresh = answer.text("refresh_token")
            val lifetime = answer.text("expires_in")?.toDoubleOrNull() ?: 0.0
            val scopes = answer.text("scope").orEmpty().split(' ')
            if (access.isNullOrEmpty() || refresh.isNullOrEmpty() || lifetime <= 0 || TOKEN_SCOPE !in scopes) {
                throw AiException(AiFailure(Reason.SERVICE, message = "OpenAI's answer has no usable token"))
            }
            return ChatGptCredential(access, refresh, now + ((lifetime - EXPIRY_MARGIN) * 1000).roundToLong(), clientId)
        }
    }
}
