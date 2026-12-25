package com.levochkaa.openarc.data.account

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import uniffi.openarc_core.CoreAuthSession
import uniffi.openarc_core.CoreQueuedMutation
import uniffi.openarc_core.CoreSiteSearch
import uniffi.openarc_core.CoreSiteSearchChanges
import uniffi.openarc_core.CoreSyncPullResponse
import uniffi.openarc_core.CoreSyncPushResponse
import uniffi.openarc_core.CoreSyncRequestBody
import uniffi.openarc_core.coreSiteSearchIsUsable
import uniffi.openarc_core.coreSiteSearchesRead
import uniffi.openarc_core.coreSiteSearchesWrite
import uniffi.openarc_core.coreSyncBootstrapVersion
import uniffi.openarc_core.coreSyncDecodePullResponse
import uniffi.openarc_core.coreSyncDecodePushResponse
import uniffi.openarc_core.coreSyncPullBody
import uniffi.openarc_core.coreSyncPushBody
import uniffi.openarc_core.coreSyncPushConflict
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** The server answered, but not with success. */
class ServerRefusal(val status: Int, val body: ByteArray) : Exception("HTTP $status") {
    /** What the server says about it, in English. */
    val serverMessage: String?
        get() = runCatching {
            Json.parseToJsonElement(body.decodeToString()).jsonObject["message"]?.jsonPrimitive?.contentOrNull
        }.getOrNull()

    val bootstrapVersion: Long? get() = if (status == 409) coreSyncBootstrapVersion(body) else null

    /** The server already has a receipt with other content for the pushed row. */
    val isPushConflict: Boolean get() = status == 409 && coreSyncPushConflict(body)
}

/** This phone as the server lists it. */
class DeviceIdentity(name: String) {
    val name: String = name.trim().take(MAX_NAME).ifEmpty { PLATFORM }
    val platform: String get() = PLATFORM

    private companion object {
        const val PLATFORM = "Android"
        const val MAX_NAME = 120
    }
}

/** The sync server's HTTP API (`Backend/openapi.yaml`). Keeps the saved session's access token current. */
class ServerClient(
    val baseUrl: String,
    private val sessions: SessionStore,
    private val device: DeviceIdentity,
    private val now: () -> Double = { System.currentTimeMillis() / 1000.0 },
) {
    /** One renewal at a time; requests that wait for it take its token. */
    private val renewal = Mutex()

    @Volatile
    private var nextRenewal = 0.0

    // Sign-in

    suspend fun providers(): List<String> = answer<Providers>(send("GET", "/v1/auth/providers")).providers

    /** Seconds until another code can be sent. */
    suspend fun sendEmailCode(email: String): Int =
        answer<EmailCode>(post("/v1/auth/email/start", "email" to email)).resendIn

    suspend fun verifyEmailCode(email: String, code: String): AuthSession =
        signIn("/v1/auth/email/verify", "email" to email, "code" to code)

    suspend fun exchangeWebSignIn(code: String, verifier: String): AuthSession =
        signIn("/v1/auth/web/exchange", "code" to code, "codeVerifier" to verifier)

    private suspend fun signIn(path: String, vararg fields: Pair<String, String>): AuthSession {
        val body = buildJsonObject {
            fields.forEach { (name, value) -> put(name, JsonPrimitive(value)) }
            put("deviceName", JsonPrimitive(device.name))
            put("devicePlatform", JsonPrimitive(device.platform))
            put("issueRefreshToken", JsonPrimitive(true))
        }
        return session(send("POST", path, json(body)))
    }

    /** Null from a server that cannot change them. */
    suspend fun signInMethods(session: AuthSession): Identities? = try {
        identities(session, "GET", IDENTITIES)
    } catch (refusal: ServerRefusal) {
        if (refusal.status == 404) null else throw refusal
    }

    /** Adds the provider whose page, started for linking, ended with [code]. */
    suspend fun linkWebSignIn(session: AuthSession, code: String, verifier: String): Identities {
        val body = buildJsonObject {
            put("code", JsonPrimitive(code))
            put("codeVerifier", JsonPrimitive(verifier))
        }
        return identities(session, "POST", IDENTITIES, body)
    }

    suspend fun unlink(session: AuthSession, provider: String): Identities =
        identities(session, "DELETE", "$IDENTITIES/$provider")

    private suspend fun identities(session: AuthSession, method: String, path: String, body: JsonElement? = null): Identities =
        answer(authorized(session) { send(method, path, body?.let(::json), it.accessToken) })

    /** 204 also when the account is already gone, so a retry after a lost reply succeeds. */
    suspend fun deleteAccount(session: AuthSession) {
        authorized(session) { send("DELETE", "/v1/account", token = it.accessToken) }
    }

    // Sync

    suspend fun pull(cursor: Long, protocolVersion: Long, session: CoreAuthSession): CoreSyncPullResponse {
        val body = coreSyncPullBody(session.deviceId, cursor, PULL_LIMIT, protocolVersion)
        val answer = exchange("/v1/sync/pull", body, session)
        return withContext(Dispatchers.Default) { coreSyncDecodePullResponse(answer) }
    }

    suspend fun push(mutation: CoreQueuedMutation, session: CoreAuthSession): CoreSyncPushResponse {
        val answer = exchange("/v1/sync/push", coreSyncPushBody(mutation, session.deviceId), session)
        return withContext(Dispatchers.Default) { coreSyncDecodePushResponse(mutation.protocolVersion, answer) }
    }

    /** Sends this device's changes to the custom site searches and returns the account's list. */
    suspend fun syncSites(changes: CoreSiteSearchChanges, session: CoreAuthSession): List<CoreSiteSearch> {
        val body = buildJsonObject {
            put("deviceID", JsonPrimitive(session.deviceId))
            put("upsert", Json.parseToJsonElement(coreSiteSearchesWrite(changes.upsert).decodeToString()))
            put("removed", JsonArray(changes.removed.map(::JsonPrimitive)))
        }
        val request = CoreSyncRequestBody(body.toString().encodeToByteArray(), gzipped = false)
        val sites = coreSiteSearchesRead(exchange("/v1/sync/site-searches", request, session))
        if (sites == null || !sites.all { coreSiteSearchIsUsable(it.keyword, it.urlTemplate) }) {
            throw IOException("unusable site searches")
        }
        return sites
    }

    private suspend fun exchange(path: String, body: CoreSyncRequestBody, session: CoreAuthSession): ByteArray {
        val known = AuthSession(
            session.accessToken, null, session.userId, session.userEmail, session.deviceId, baseUrl,
        )
        return authorized(known) {
            send("POST", path, body.body.toRequestBody(JSON), it.accessToken, isGzipped = body.gzipped)
        }
    }

    // Tokens

    /** Renews a token near its end first, and once more when the server refuses it. */
    private suspend fun <T> authorized(session: AuthSession, request: suspend (AuthSession) -> T): T {
        val current = fresh(session)
        try {
            return request(current)
        } catch (refusal: ServerRefusal) {
            if (refusal.status != 401) throw refusal
            val renewed = try {
                renewed(current)
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                throw refusal
            }
            return request(renewed)
        }
    }

    private suspend fun fresh(session: AuthSession): AuthSession {
        val current = latest(session)
        val now = now()
        if (!current.needsRenewal(now) || now < nextRenewal) return current
        return try {
            renewed(current)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (error: Exception) {
            nextRenewal = now + RENEWAL_RETRY_SECONDS
            if ((current.expiry ?: now) <= now) throw error
            current
        }
    }

    /** The saved session may hold newer tokens than the caller. */
    private fun latest(session: AuthSession): AuthSession = sessions.load()?.takeIf { it.isSame(session) } ?: session

    // Not cancellable: the server drops the old refresh token as it answers, so the new one must be saved.
    private suspend fun renewed(old: AuthSession): AuthSession = withContext(NonCancellable) {
        renewal.withLock {
            val current = latest(old)
            if (current.accessToken != old.accessToken) return@withLock current
            val renewed = refresh(current)
            if (!renewed.isSame(current) || !sessions.renew(renewed)) throw ServerRefusal(401, ByteArray(0))
            nextRenewal = 0.0
            renewed
        }
    }

    /** A session from before refresh tokens sends its access token, which gets the first one. */
    private suspend fun refresh(session: AuthSession): AuthSession = session(
        if (session.refreshToken != null) {
            post("/v1/auth/refresh", "refreshToken" to session.refreshToken)
        } else {
            post("/v1/auth/refresh", "accessToken" to session.accessToken, "deviceID" to session.deviceId)
        },
    )

    // HTTP

    private suspend fun post(path: String, vararg fields: Pair<String, String>): ByteArray =
        send("POST", path, json(buildJsonObject { fields.forEach { (name, value) -> put(name, JsonPrimitive(value)) } }))

    private fun json(body: JsonElement): RequestBody = body.toString().encodeToByteArray().toRequestBody(JSON)

    private suspend fun send(
        method: String,
        path: String,
        body: RequestBody? = null,
        token: String? = null,
        isGzipped: Boolean = false,
    ): ByteArray {
        val request = Request.Builder().url(baseUrl + path).method(method, body).apply {
            if (token != null) header("Authorization", "Bearer $token")
            if (isGzipped) header("Content-Encoding", "gzip")
        }.build()
        return http.newCall(request).await()
    }

    private suspend fun Call.await(): ByteArray = suspendCancellableCoroutine { continuation ->
        continuation.invokeOnCancellation { cancel() }
        enqueue(
            object : Callback {
                override fun onFailure(call: Call, e: IOException) = continuation.resumeWithException(e)

                override fun onResponse(call: Call, response: Response) {
                    val body = try {
                        response.use { it.body.bytes() }
                    } catch (error: IOException) {
                        return continuation.resumeWithException(error)
                    }
                    if (response.isSuccessful) {
                        continuation.resume(body)
                    } else {
                        continuation.resumeWithException(ServerRefusal(response.code, body))
                    }
                }
            },
        )
    }

    private inline fun <reified T> answer(body: ByteArray): T = answers.decodeFromString<T>(body.decodeToString())

    private fun session(body: ByteArray): AuthSession {
        val answer = answer<SessionAnswer>(body)
        return AuthSession(
            answer.accessToken, answer.refreshToken, answer.user.id, answer.user.email, answer.device.id, baseUrl,
        )
    }

    @Serializable
    private class Providers(val providers: List<String>)

    @Serializable
    class Identities(val email: String? = null, val identities: List<Identity>)

    @Serializable
    class Identity(val provider: String, val email: String? = null, val canUnlink: Boolean)

    @Serializable
    private class EmailCode(val resendIn: Int)

    @Serializable
    private class SessionAnswer(
        val accessToken: String,
        val refreshToken: String? = null,
        val user: User,
        val device: Device,
    ) {
        @Serializable
        class User(val id: String, val email: String? = null)

        @Serializable
        class Device(val id: String)
    }

    private companion object {
        const val PULL_LIMIT = 500L
        const val IDENTITIES = "/v1/account/identities"
        const val RENEWAL_RETRY_SECONDS = 5 * 60
        const val TIMEOUT_SECONDS = 60L
        val JSON = "application/json".toMediaType()
        val answers = Json { ignoreUnknownKeys = true }
        val http = OkHttpClient.Builder()
            // A redirect to plain HTTP would carry the tokens along.
            .followSslRedirects(false)
            .readTimeout(TIMEOUT_SECONDS, TimeUnit.SECONDS)
            .writeTimeout(TIMEOUT_SECONDS, TimeUnit.SECONDS)
            .build()
    }
}

/** The protocol a queued row was written for, which decides how its receipt reads. */
private val CoreQueuedMutation.protocolVersion: Long
    get() = when (this) {
        is CoreQueuedMutation.Legacy -> 2
        is CoreQueuedMutation.Semantic -> 3
        is CoreQueuedMutation.Folders -> 4
        is CoreQueuedMutation.Expiry -> 5
        is CoreQueuedMutation.Boosts -> 6
        is CoreQueuedMutation.MobileTabs -> 7
    }
