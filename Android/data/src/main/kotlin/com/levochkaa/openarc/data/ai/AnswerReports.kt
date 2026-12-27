package com.levochkaa.openarc.data.ai

import android.content.Context
import com.levochkaa.openarc.data.account.AccountStore
import com.levochkaa.openarc.data.system.debugAddress
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.OkHttpClient
import okhttp3.Request
import uniffi.openarc_core.coreAccountReplyEmail

/** What a person says about an answer. The team reads it in English, so the parts are named in it. */
class AnswerReport(
    val reason: Reason,
    comment: String,
    answer: String,
    /** Who answered, as [AiProvider.signature]; null when nobody kept it. */
    model: String?,
    version: String,
) {
    enum class Reason(internal val key: String) { HARMFUL("dangerous or harmful"), OFFENSIVE("offensive"), WRONG("incorrect"), OTHER("other") }

    private val head = "AI answer report (Android ${version.line(50)})\nModel: ${model.orEmpty().line(150).ifEmpty { "unknown" }}\n" +
        "Reason: ${reason.key}\nComment: ${comment.line(COMMENT_LIMIT)}\n\n"

    /** As much of the answer as the server takes, which is what goes to it. */
    val answer: String = answer.replace("\u0000", "").trim().cut(LIMIT - head.length)

    internal val message: String get() = head + answer

    companion object {
        /** The server's own, in UTF-16 units. */
        internal const val LIMIT = 8000
        const val COMMENT_LIMIT = 1000

        private val space = Regex("""[\s\u0000]+""")

        private fun String.line(limit: Int) = replace(space, " ").trim().cut(limit)

        /** An ellipsis stands for the rest. No letter is cut in two. */
        private fun String.cut(limit: Int): String {
            if (length <= limit) return this
            val end = limit - 1
            return substring(0, if (this[end - 1].isHighSurrogate()) end - 1 else end) + "…"
        }
    }
}

/** Sends reports of answers to OpenArc's own server. Needs no account. */
class AnswerReports(client: OkHttpClient, val version: String, private val address: () -> String) {
    internal constructor(context: Context, client: OkHttpClient) : this(
        client, context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty(),
        { context.debugAddress("reports") ?: AccountStore.OFFICIAL_SERVER },
    )

    enum class Result { SENT, TOO_MANY, FAILED }

    private val client = client.newBuilder().callTimeout(30, TimeUnit.SECONDS).build()

    /** [email] is where a reply goes, as [replyEmail] gives it. */
    suspend fun send(report: AnswerReport, email: String? = null): Result {
        val server = withContext(Dispatchers.IO) { address() }
        val body = buildJsonObject {
            put("message", report.message)
            // Only when there is one: the server refuses a field it does not know.
            if (email != null) put("email", email)
        }.toBody()
        val reply = try {
            client.send(Request.Builder().url("$server/v1/issues").post(body).build())
        } catch (_: AiException) {
            return Result.FAILED
        }
        return when {
            reply.status == 202 && parseObject(reply.body).text("accepted") == "true" -> Result.SENT
            reply.status == 429 -> Result.TOO_MANY
            else -> Result.FAILED
        }
    }

    companion object {
        /** The address as the server takes it; null when it would refuse it. */
        fun replyEmail(text: String): String? = coreAccountReplyEmail(text)
    }
}
