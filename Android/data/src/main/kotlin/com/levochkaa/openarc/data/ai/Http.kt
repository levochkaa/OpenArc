package com.levochkaa.openarc.data.ai

import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.channels.trySendBlocking
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

internal class Reply(val status: Int, val body: String, val retryAfterSeconds: Long)

/** A redirect would carry a key to another host, so none is followed. Thinking models stay silent for a while. */
internal fun aiHttpClient() = OkHttpClient.Builder()
    .followRedirects(false)
    .readTimeout(120, TimeUnit.SECONDS)
    .writeTimeout(60, TimeUnit.SECONDS)
    .build()

internal suspend fun OkHttpClient.send(request: Request): Reply = suspendCancellableCoroutine { continuation ->
    val call = newCall(request)
    continuation.invokeOnCancellation { call.cancel() }
    call.enqueue(object : Callback {
        override fun onFailure(call: Call, e: IOException) = continuation.resumeWithException(noNetwork(e))

        override fun onResponse(call: Call, response: Response) {
            val reply = try {
                response.use { it.reply() }
            } catch (error: IOException) {
                return continuation.resumeWithException(noNetwork(error))
            }
            continuation.resume(reply)
        }
    })
}

/** The `data:` lines of a stream of server-sent events. Any other status fails with what [failure] makes of it. */
internal fun OkHttpClient.serverEvents(request: Request, failure: (Reply) -> AiException): Flow<JsonObject> =
    callbackFlow {
        val call = newCall(request)
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                close(noNetwork(e))
            }

            override fun onResponse(call: Call, response: Response) {
                try {
                    response.use {
                        if (!it.isSuccessful) {
                            close(failure(it.reply()))
                            return
                        }
                        val source = it.body.source()
                        while (true) {
                            val line = source.readUtf8Line() ?: break
                            if (line.startsWith("data:")) parseObject(line.substring(5))?.let(::trySendBlocking)
                        }
                    }
                    close()
                } catch (error: IOException) {
                    close(noNetwork(error))
                }
            }
        })
        awaitClose { call.cancel() }
    }

private fun Response.reply() = Reply(code, body.string(), header("Retry-After")?.toLongOrNull() ?: 0)

internal fun noNetwork(cause: Throwable? = null) = AiException(AiFailure.Reason.NO_NETWORK, cause)

internal fun JsonObject.toBody(): RequestBody = toString().toRequestBody("application/json".toMediaType())

internal fun parseObject(text: String): JsonObject? = try {
    Json.parseToJsonElement(text) as? JsonObject
} catch (_: SerializationException) {
    null
}

internal fun JsonElement?.at(key: String): JsonElement? = (this as? JsonObject)?.get(key)

internal fun JsonElement?.text(key: String): String? = (at(key) as? JsonPrimitive)?.contentOrNull

internal fun JsonElement?.list(key: String): List<JsonElement> = at(key) as? JsonArray ?: emptyList()
