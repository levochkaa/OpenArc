package com.levochkaa.openarc.data.account

import com.levochkaa.openarc.data.ai.SecretStore
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.double
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import uniffi.openarc_core.CoreAuthSession
import java.util.Base64

// Not in a private companion: the serializer lives in the companion, and SessionStore reads it.
private const val RENEWAL_LEAD_SECONDS = 7 * 24 * 60 * 60

/** A signed-in device. Not a data class: its text must never carry the tokens into a log. */
@Serializable
class AuthSession(
    val accessToken: String,
    val refreshToken: String?,
    val userId: String,
    val email: String?,
    val deviceId: String,
    val serverUrl: String,
) {
    val core: CoreAuthSession get() = CoreAuthSession(accessToken, userId, email, deviceId, serverUrl)

    /** Seconds since 1970, from the token's `exp`; null when it has none. */
    val expiry: Double? by lazy {
        val payload = accessToken.split('.').takeIf { it.size == 3 }?.get(1) ?: return@lazy null
        runCatching {
            Json.parseToJsonElement(Base64.getUrlDecoder().decode(payload).decodeToString())
                .jsonObject.getValue("exp").jsonPrimitive.double
        }.getOrNull()
    }

    /** Renewed a week early, so a phone that sleeps for days wakes with a token the server takes. */
    fun needsRenewal(now: Double): Boolean {
        val expiry = expiry ?: return false
        return refreshToken == null || expiry - now < RENEWAL_LEAD_SECONDS
    }

    /** The same signed-in device, whatever its tokens. */
    fun isSame(other: AuthSession): Boolean =
        userId == other.userId && deviceId == other.deviceId && serverUrl == other.serverUrl
}

/** The saved session. Sync asks for it around every request, so it is decrypted once. Any thread. */
class SessionStore(private val secrets: SecretStore) {
    private var isLoaded = false
    private var session: AuthSession? = null

    @Synchronized
    fun load(): AuthSession? {
        if (!isLoaded) {
            session = secrets.read(NAME)?.let {
                try {
                    Json.decodeFromString<AuthSession>(it)
                } catch (_: IllegalArgumentException) {
                    null
                }
            }
            isLoaded = true
        }
        return session
    }

    @Synchronized
    fun save(new: AuthSession) {
        secrets.write(NAME, Json.encodeToString(new))
        session = new
        isLoaded = true
    }

    /** Keeps renewed tokens, unless the device signed out or changed accounts while the server answered. */
    @Synchronized
    fun renew(new: AuthSession): Boolean {
        if (load()?.isSame(new) != true) return false
        // The server has dropped the old refresh token: go on with the new one even if the disk is full.
        session = new
        runCatching { save(new) }
        return true
    }

    @Synchronized
    fun clear() {
        session = null
        isLoaded = true
        secrets.write(NAME, null)
    }

    private companion object {
        const val NAME = "account.session"
    }
}
