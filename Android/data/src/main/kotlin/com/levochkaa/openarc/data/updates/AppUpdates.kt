package com.levochkaa.openarc.data.updates

import android.content.Context
import androidx.core.content.edit
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.account.AccountStore
import com.levochkaa.openarc.data.system.debugAddress
import com.levochkaa.openarc.data.system.isFromGooglePlay
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request

/** A newer version than the one that runs: the address and the size of its APK. */
data class AppUpdate(val version: String, val build: Long, val apk: String, val bytes: Long)

/**
 * Asks the project's server for a newer APK, as the desktop apps do, for a copy installed from a file; [install] brings it
 * at the person's word. A copy from Google Play never asks. One per process, on the main thread.
 */
class AppUpdates internal constructor(
    private val settings: Settings,
    private val scope: CoroutineScope,
    /** The version code of the app that runs. */
    private val installed: Long,
    /** This copy updates itself. */
    val isEnabled: Boolean,
    private val client: OkHttpClient,
    private val now: () -> Long,
    /** The project's server, or what stands in for it. Read off the main thread. */
    private val address: () -> String,
    createInstall: (OkHttpClient) -> UpdateInstall,
) {
    constructor(context: Context, settings: Settings, scope: CoroutineScope) : this(
        settings, scope,
        installed = context.packageManager.getPackageInfo(context.packageName, 0).longVersionCode,
        isEnabled = !context.isFromGooglePlay,
        client = OkHttpClient.Builder().callTimeout(30, TimeUnit.SECONDS).followSslRedirects(false).build(),
        now = System::currentTimeMillis,
        address = { context.debugAddress("releases") ?: AccountStore.OFFICIAL_SERVER },
        createInstall = { UpdateInstall(context, scope, it, SystemInstaller(context)) },
    )

    private val preferences = settings.preferences
    private val current = MutableStateFlow(saved())

    /** Stays until it is installed. */
    val available: StateFlow<AppUpdate?> = current.asStateFlow()

    /** Downloads and installs [available]. */
    val install = createInstall(client)

    private val takesBeta get() = settings.updateChannel.value == "beta"

    private var hasSettled = false
    private var job: Deferred<Boolean>? = null

    /** Call it once, at launch: the first check waits until the launch has settled. */
    fun start() {
        if (!isEnabled) return
        install.follow(current.value)
        scope.launch {
            delay(SETTLING)
            hasSettled = true
            check()
        }
    }

    /** A window came to the screen. */
    fun appeared() {
        install.appeared()
        if (hasSettled) check()
    }

    /** Whether it is time to tell of [available]: once a day, whatever the version, until the person takes it up. */
    val hasNews: Boolean
        get() = current.value != null && install.entries.value.isEmpty() && !isRecent(TOLD_AT, TELLING)

    /** The version to tell of now, which counts as told. */
    fun claimNews(): AppUpdate? {
        val update = current.value?.takeIf { hasNews } ?: return null
        preferences.edit { putLong(TOLD_AT, now()) }
        return update
    }

    /** The person asks now. [done] gets whether the server answered; what it told of is in [available]. */
    fun checkNow(done: (Boolean) -> Unit) {
        scope.launch {
            val didAnswer = (job?.takeIf { it.isActive } ?: request()).await()
            // They look at it, so no message has to say it today.
            if (current.value != null) preferences.edit { putLong(TOLD_AT, now()) }
            done(didAnswer)
        }
    }

    /** Takes pre-releases too, or stable versions alone. What the other channel had goes, and [done] is as in [checkNow]. */
    fun choose(channel: String, done: (Boolean) -> Unit) {
        if (channel == settings.updateChannel.value) return
        settings.updateChannel.value = channel
        save(Answer(null, null))
        checkNow(done)
    }

    private fun check() {
        if (job?.isActive == true || isRecent(CHECKED, PERIOD) || isRecent(FAILED, RETRY)) return
        request()
    }

    private fun request(): Deferred<Boolean> = scope.async {
        try {
            // An answer for the channel left meanwhile does not count.
            do {
                val beta = takesBeta
                val answer = withContext(Dispatchers.IO) { ask(beta) }
                if (beta == takesBeta) answer?.let(::save)
            } while (beta != takesBeta)
            preferences.edit {
                putLong(CHECKED, now())
                remove(FAILED)
            }
            true
        } catch (_: IOException) {
            preferences.edit { putLong(FAILED, now()) }
            false
        }
    }.also { job = it }

    /** A clock set back makes a time to come, which is not recent. */
    private fun isRecent(key: String, period: Long) = now() - preferences.getLong(key, 0) in 0 until period

    private class Answer(val update: AppUpdate?, val tag: String?)

    /** Null when nothing changed since the last answer. */
    private fun ask(beta: Boolean): Answer? {
        val address = address()
        val channel = if (beta) "" else "&channel=stable"
        val request = Request.Builder().url("$address/v1/releases?limit=20$channel").header("User-Agent", "OpenArc")
        // The last answer was read for the version that ran then, which may be this one's predecessor.
        if (preferences.getLong(TAG_BUILD, 0) == installed) preferences.getString(TAG, null)?.let { request.header("If-None-Match", it) }
        client.newCall(request.build()).execute().use { response ->
            if (response.code == 304) return null
            if (!response.isSuccessful) throw IOException("HTTP ${response.code}")
            val releases = try {
                json.decodeFromString<Index>(response.body.string()).releases
            } catch (error: IllegalArgumentException) {
                throw IOException(error)
            }
            return Answer(newest(releases, installed, files = "$address$FILES", beta), response.header("ETag"))
        }
    }

    private fun save(answer: Answer) {
        preferences.edit {
            putString(TAG, answer.tag)
            putLong(TAG_BUILD, installed)
            putString(VERSION, answer.update?.version)
            putLong(BUILD, answer.update?.build ?: 0)
            putString(APK, answer.update?.apk)
            putLong(BYTES, answer.update?.bytes ?: 0)
        }
        current.value = answer.update
        install.follow(answer.update)
    }

    private fun saved(): AppUpdate? {
        if (!isEnabled || preferences.getLong(BUILD, 0) <= installed) return null
        val version = preferences.getString(VERSION, null) ?: return null
        return AppUpdate(version, preferences.getLong(BUILD, 0), preferences.getString(APK, null) ?: return null, preferences.getLong(BYTES, 0))
    }

    @Serializable
    internal class Index(val releases: List<Release>)

    @Serializable
    internal class Release(val tagName: String, val channel: String, val assets: List<Asset> = emptyList()) {
        val isStable get() = channel == "stable"

        @Serializable
        class Asset(val name: String, val downloadURL: String, val size: Long? = null)

        /** Null without an APK under [files]: one from elsewhere is not the project's own. */
        fun update(files: String): AppUpdate? {
            val (version, build) = TAG_NAME.matchEntire(tagName)?.destructured ?: return null
            val asset = assets.firstOrNull { it.name.equals("OpenArc-Android-$version-$build-arm64.apk", ignoreCase = true) } ?: return null
            val address = asset.downloadURL.toHttpUrlOrNull()?.toString() ?: return null
            val size = asset.size?.takeIf { it > 0 && address.startsWith(files) } ?: return null
            return AppUpdate(version, build.toLongOrNull() ?: return null, address, size)
        }
    }

    internal companion object {
        /** Where the server hands on the files of releases. */
        const val FILES = "/v1/releases/assets/"
        const val SETTLING = 30_000L
        const val PERIOD = 6 * 60 * 60 * 1000L
        const val TELLING = 24 * 60 * 60 * 1000L
        const val RETRY = 60 * 60 * 1000L

        /** `v0.6.2-42`: the version and its code. */
        private val TAG_NAME = Regex("""v(\d+(?:\.\d+)*)-(\d+)""")
        private val json = Json { ignoreUnknownKeys = true }

        private const val CHECKED = "openarc.update.checkedAt"
        private const val FAILED = "openarc.update.failedAt"
        private const val TAG = "openarc.update.etag"
        private const val TAG_BUILD = "openarc.update.etagBuild"
        private const val VERSION = "openarc.update.version"
        private const val BUILD = "openarc.update.build"
        private const val APK = "openarc.update.apk"
        private const val BYTES = "openarc.update.bytes"
        private const val TOLD_AT = "openarc.update.toldAt"

        /** The newest version after [installed], a pre-release only where [beta] takes them. */
        fun newest(releases: List<Release>, installed: Long, files: String, beta: Boolean): AppUpdate? =
            releases.filter { beta || it.isStable }.mapNotNull { it.update(files) }.filter { it.build > installed }.maxByOrNull { it.build }
    }
}
