package com.levochkaa.openarc.check

import android.content.Intent
import android.content.SharedPreferences
import android.os.Handler
import android.os.Looper
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.core.content.edit
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.Workspace
import java.io.BufferedReader
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import org.json.JSONTokener

/**
 * Lets `script/mobile_ui.sh` read and touch this app's interface (docs/mobile-ui-checks.md). It listens only when the
 * launch names a port and a token: one JSON request a line on 127.0.0.1, one answer a line.
 */
class AppCheck private constructor(
    private val activity: ComponentActivity,
    private val workspace: Workspace,
    private val token: String,
) {
    private val main = Handler(Looper.getMainLooper())
    private val tree = CheckTree(workspace)
    private val hands = CheckHands(activity, tree, ::onMain)

    private fun listen(port: Int) {
        val server = ServerSocket(port, 4, InetAddress.getByName("127.0.0.1"))
        activity.lifecycle.addObserver(object : androidx.lifecycle.DefaultLifecycleObserver {
            override fun onDestroy(owner: androidx.lifecycle.LifecycleOwner) {
                thread { server.close() }
            }
        })
        thread(name = "app-check", isDaemon = true) {
            while (!server.isClosed) {
                val client = runCatching { server.accept() }.getOrNull() ?: break
                thread(name = "app-check-client", isDaemon = true) { client.use(::serve) }
            }
        }
    }

    private fun serve(client: Socket) {
        val lines = client.getInputStream().bufferedReader()
        val answers = client.getOutputStream()
        // The other side may leave before its answer.
        runCatching { lines.eachLine { answers.write((answer(it).toString() + "\n").toByteArray()) } }
    }

    private inline fun BufferedReader.eachLine(take: (String) -> Unit) {
        while (true) take(readLine() ?: return)
    }

    private fun answer(line: String): JSONObject = try {
        val request = JSONObject(line)
        if (request.optString("token") != token) throw CheckProblem("Not a request of this check.")
        JSONObject().put("result", run(request.getString("method"), request.optJSONObject("params") ?: JSONObject()))
    } catch (problem: CheckProblem) {
        JSONObject().put("error", problem.message)
    } catch (problem: JSONException) {
        JSONObject().put("error", problem.message)
    }

    private fun run(method: String, parameters: JSONObject): JSONObject {
        when (method) {
            "tree" -> return onMain(tree::read)
            "touch" -> hands.touch(parameters)
            "key" -> hands.press(parameters.getString("key"), parameters.optJSONArray("modifiers").texts())
            "fill" -> onMain { hands.fill(tree.view(parameters.getInt("key")), parameters.getString("text")) }
            "reveal" -> onMain { tree.reveal(parameters.getInt("key")) }
            "tabs" -> return onMain {
                val state = workspace.state.value
                JSONObject().put("tabs", JSONArray(state.tabs.map { describe(it, it.id == state.selectedTab?.id) }))
            }
            "open" -> onMain { workspace.openLinkFromAnotherApp(parameters.getString("url")) }
            "navigate" -> onMain { workspace.submit(parameters.getString("url")) }
            "select" -> onMain { workspace.selectTab(existing(parameters.getString("tab"))) }
            "close" -> onMain { workspace.closeTab(existing(parameters.getString("tab"))) }
            "eval" -> return JSONObject().put("value", evaluate(parameters.getString("script")))
            else -> throw CheckProblem("Unknown request $method.")
        }
        return JSONObject()
    }

    private fun describe(tab: Tab, isActive: Boolean) = JSONObject()
        .put("id", tab.id).put("title", tab.title).put("url", tab.url).put("active", isActive).put("private", tab.isPrivate)

    private fun existing(id: String): String =
        if (workspace.state.value.tabs.any { it.id == id }) id else throw CheckProblem("No tab $id.")

    private fun evaluate(script: String): String {
        val answer = CompletableFuture<String?>()
        onMain {
            val page = tree.page() as? WebView ?: throw CheckProblem("No page shows.")
            page.evaluateJavascript(
                "(() => { const value = (0, eval)(${JSONObject.quote(script)}); " +
                    "return JSON.stringify(value === undefined ? null : value) })()",
                answer::complete,
            )
        }
        val text = answer.get(LIMIT, TimeUnit.SECONDS)
        // A script that threw answers with null, and so does no other: its null comes as a text.
        return JSONTokener(text ?: "null").nextValue() as? String ?: throw CheckProblem("The script failed.")
    }

    /** Runs [act] on the main thread and waits for it. */
    private fun <T> onMain(act: () -> T): T {
        val done = CompletableFuture<T>()
        main.post {
            try {
                done.complete(act())
            } catch (@Suppress("TooGenericExceptionCaught") problem: Exception) {
                done.completeExceptionally(problem)
            }
        }
        try {
            return done.get(LIMIT, TimeUnit.SECONDS)
        } catch (problem: ExecutionException) {
            val cause = problem.cause
            throw cause as? CheckProblem ?: CheckProblem(cause.toString())
        } catch (_: java.util.concurrent.TimeoutException) {
            throw CheckProblem("The app's main thread is busy for $LIMIT seconds.")
        }
    }

    companion object {
        private const val LIMIT = 20L
        private const val TOKEN = "openarc.check.token"

        /** Before the browser's window: without the welcome and the tips, unless a check asks for them. */
        fun prepare(intent: Intent, preferences: SharedPreferences) {
            if (!intent.hasExtra(TOKEN)) return
            if (intent.getBooleanExtra("openarc.check.silent", false)) SilentNotifications.install()
            if (intent.getBooleanExtra("openarc.check.onboarding", false)) return
            preferences.edit { putBoolean("browser.mobile.onboardingDone", true).putInt("BrowserMobileTips.shown", 99) }
        }

        fun start(activity: ComponentActivity, workspace: Workspace) {
            val token = activity.intent.getStringExtra(TOKEN)?.takeIf(String::isNotEmpty) ?: return
            val port = activity.intent.getIntExtra("openarc.check.port", 0).takeIf { it in 1..0xFFFF } ?: return
            AppCheck(activity, workspace, token).listen(port)
        }
    }
}

/** Why a request was refused, for who sent it. */
internal class CheckProblem(message: String) : Exception(message)

internal fun JSONArray?.texts(): List<String> = List(this?.length() ?: 0) { this!!.getString(it) }
