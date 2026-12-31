package com.levochkaa.openarc.data.sync

import java.io.ByteArrayInputStream
import java.util.Base64
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.zip.GZIPInputStream
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest

/** One account's event log behind the server's HTTP API, enough for Spaces and mobile tabs. */
class TestServer : Dispatcher() {
    private val server = MockWebServer().also { it.dispatcher = this }
    private val events = CopyOnWriteArrayList<JsonObject>()
    private var tokens = 0

    val requests = CopyOnWriteArrayList<Pair<String, JsonObject>>()

    /** Answers every sync request with this instead. */
    @Volatile
    var syncStatus = 200

    /** Holds pulls back until it opens. */
    @Volatile
    var gate = CountDownLatch(0)

    /** Access tokens stop working after this many seconds. */
    @Volatile
    var tokenLife = 30L * 24 * 60 * 60

    /** Of the next token only. */
    @Volatile
    var nextTokenLife: Long? = null

    @Volatile
    var acceptsRefresh = true

    /** The linked providers; null for a server that cannot change them. */
    @Volatile
    var linked: List<String>? = emptyList()

    /** Holds back the next answer about the sign-in methods, which says how things were when it was asked for. */
    @Volatile
    var nextIdentities: CountDownLatch? = null

    /** The only access token the server takes. */
    @Volatile
    var token = ""

    @Volatile
    var refreshToken = ""

    val url: String get() = server.url("/").toString().trimEnd('/')

    val paths: List<String> get() = requests.map { it.first }

    fun start() = server.start()

    fun stop() = server.close()

    fun addSpace(id: String, title: String) = addEvent("space", id, space(id, title))

    override fun dispatch(request: RecordedRequest): MockResponse {
        val path = request.target
        val body = body(request)
        requests += path to body
        return when (path) {
            "/v1/auth/providers" -> json("""{"providers":["apple","google","github","email","passkey"]}""")
            "/v1/auth/email/start" -> json("""{"expiresIn":600,"resendIn":0}""", 202)
            "/v1/auth/email/verify" -> if (body.text("code") == CODE) session() else refusal(401, "Wrong code")
            "/v1/auth/web/exchange" -> if (body.text("code") == "web-code") session() else refusal(401, "Expired")
            "/v1/auth/refresh" ->
                if (acceptsRefresh && body.text("refreshToken") == refreshToken) session() else refusal(401, "Expired")
            else -> when {
                request.headers["Authorization"] != "Bearer $token" -> refusal(401, "Unauthorized")
                path == "/v1/account" -> MockResponse.Builder().code(204).build()
                path.startsWith("/v1/account/identities") -> identities(request.method, path, body)
                path == "/v1/sync/site-searches" -> json("[]")
                syncStatus != 200 -> refusal(syncStatus, "Try later")
                path == "/v1/sync/pull" -> pull(body)
                path == "/v1/sync/push" -> push(body)
                else -> refusal(404, "Not found")
            }
        }
    }

    private fun identities(method: String?, path: String, body: JsonObject): MockResponse {
        val linked = linked ?: return refusal(404, "Not found")
        when (method) {
            "POST" -> when (body.text("code")) {
                "link-code" -> this.linked = linked + "google"
                "taken-code" -> return refusal(409, "Taken")
                else -> return refusal(410, "Expired")
            }
            "DELETE" -> this.linked = linked - path.substringAfterLast('/')
        }
        val list = this.linked.orEmpty().joinToString { """{"provider":"$it","email":null,"canUnlink":true}""" }
        nextIdentities?.let {
            nextIdentities = null
            it.await(5, TimeUnit.SECONDS)
        }
        return json("""{"email":"$EMAIL","identities":[$list]}""", if (method == "POST") 201 else 200)
    }

    private fun session(): MockResponse {
        tokens++
        val tokenLife = nextTokenLife ?: tokenLife
        nextTokenLife = null
        val claims = """{"exp":${System.currentTimeMillis() / 1000 + tokenLife},"n":$tokens}"""
        token = "e30." + Base64.getUrlEncoder().withoutPadding().encodeToString(claims.toByteArray()) + ".sig"
        refreshToken = "refresh-$tokens"
        return json(
            """{"accessToken":"$token","refreshToken":"$refreshToken","tokenType":"Bearer","expiresIn":$tokenLife,
            "user":{"id":"$USER","email":"$EMAIL"},
            "device":{"id":"$DEVICE","name":"Pixel","platform":"Android","lastSeenAt":"$DATE"}}""",
            201,
        )
    }

    private fun pull(body: JsonObject): MockResponse {
        gate.await(5, TimeUnit.SECONDS)
        val cursor = body.getValue("cursor").jsonPrimitive.long
        val answer = buildJsonObject {
            // A device's first pull names no version and learns the server's.
            put("protocolVersion", body["protocolVersion"] ?: JsonPrimitive(2))
            put("supportedPushVersions", Json.parseToJsonElement("[2,3,4,5,6,7]"))
            put("cursor", events.size)
            put("events", JsonArray(events.drop(cursor.toInt())))
        }
        return json(answer.toString())
    }

    private fun push(body: JsonObject): MockResponse {
        val before = events.size
        val operations = body.getValue("operations").jsonArray.map { it.jsonObject }
        operations.forEach(::apply)
        val answer = buildJsonObject {
            put("protocolVersion", body.getValue("protocolVersion"))
            put("mutationID", body.getValue("mutationID"))
            put("cursor", events.size)
            put("events", JsonArray(events.drop(before)))
            put(
                "outcomes",
                buildJsonArray {
                    operations.indices.forEach { index ->
                        add(buildJsonObject { put("operationIndex", index); put("status", "applied") })
                    }
                },
            )
        }
        return json(answer.toString())
    }

    private fun apply(operation: JsonObject) {
        val id = operation.text("entityID")
        when (operation.text("entityType") to operation.text("kind")) {
            "space" to "create" -> addSpace(id, operation.getValue("data").jsonObject.text("title"))
            "space" to "patch" -> addSpace(id, operation.getValue("fields").jsonObject.text("title"))
            "mobileTab" to "upsert" ->
                addEvent("mobileTab", id, JsonObject(operation.getValue("data").jsonObject + ("id" to JsonPrimitive(id))))
            else -> error("unexpected operation: $operation")
        }
    }

    private fun space(id: String, title: String) = buildJsonObject {
        put("id", id)
        put("title", title)
        put("systemImageName", "globe")
        put("rank", 1024)
        put("isPinnedSectionCollapsed", false)
    }

    private fun addEvent(type: String, id: String, data: JsonElement) {
        events += buildJsonObject {
            put("serverSeq", events.size + 1)
            put("deviceID", DEVICE)
            put("entityType", type)
            put("entityID", id)
            put("op", "upsert")
            put("data", data)
            put("createdAt", DATE)
        }
    }

    private fun body(request: RecordedRequest): JsonObject {
        val bytes = request.body?.toByteArray()?.takeIf { it.isNotEmpty() } ?: return JsonObject(emptyMap())
        val isGzipped = request.headers["Content-Encoding"] == "gzip"
        val text = if (isGzipped) GZIPInputStream(ByteArrayInputStream(bytes)).readBytes() else bytes
        return Json.parseToJsonElement(text.decodeToString()).jsonObject
    }

    private fun json(text: String, status: Int = 200) =
        MockResponse.Builder().code(status).addHeader("Content-Type", "application/json").body(text).build()

    private fun refusal(status: Int, message: String) = json("""{"statusCode":$status,"message":"$message"}""", status)

    companion object {
        const val CODE = "123456"
        const val EMAIL = "person@example.com"
        const val USER = "user-1"
        const val DATE = "2026-12-23T10:00:00.000Z"
        val DEVICE = UUID.randomUUID().toString()
        val SPACE = UUID.randomUUID().toString().uppercase()

        fun JsonObject.text(key: String): String = this[key]?.jsonPrimitive?.content.orEmpty()
    }
}
