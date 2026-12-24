package com.levochkaa.openarc.data.updates

import android.content.Context
import androidx.core.content.edit
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.system.debugAddress
import com.levochkaa.openarc.data.system.isFromGooglePlay
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request

/** A newer version than the one that runs: the address and the size of its APK. */
data class AppUpdate(val version: String, val build: Long, val apk: String, val bytes: Long)

/**
 * Tells of a newer APK on GitHub, for a copy installed from a file; [install] brings it at the person's word. A copy
 * from Google Play never asks. One per process, on the main thread.
 */
class AppUpdates internal constructor(
    settings: Settings,
    private val scope: CoroutineScope,
    /** The version code of the app that runs. */
    private val installed: Long,
    private val isEnabled: Boolean,
    private val client: OkHttpClient,
    private val now: () -> Long,
    /** GitHub's API, or what stands in for it. Read off the main thread. */
    private val address: () -> String,
    createInstall: (OkHttpClient) -> UpdateInstall,
) {
    constructor(context: Context, settings: Settings, scope: CoroutineScope) : this(
        settings, scope,
        installed = context.packageManager.getPackageInfo(context.packageName, 0).longVersionCode,
        isEnabled = !context.isFromGooglePlay,
        client = OkHttpClient.Builder().callTimeout(30, TimeUnit.SECONDS).followSslRedirects(false).build(),
        now = System::currentTimeMillis,
        address = { context.debugAddress("releases") ?: GITHUB_API },
        createInstall = { UpdateInstall(context, scope, it, SystemInstaller(context)) },
    )

    private val preferences = settings.preferences
    private val current = MutableStateFlow(saved())

    /** Stays until it is installed. */
    val available: StateFlow<AppUpdate?> = current.asStateFlow()

    /** Downloads and installs [available]. */
    val install = createInstall(client)

    private var hasSettled = false
    private var job: Job? = null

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

    /** Whether it is time to tell of [available]: once a day, until the person takes it up. */
    val hasNews: Boolean
        get() = install.entries.value.isEmpty() && (current.value?.build ?: 0) > (preferences.getLong(TOLD, 0).takeIf { isRecent(TOLD_AT, PERIOD) } ?: 0)

    /** The version to tell of now, which counts as told. */
    fun claimNews(): AppUpdate? {
        val update = current.value?.takeIf { hasNews } ?: return null
        preferences.edit { putLong(TOLD, update.build).putLong(TOLD_AT, now()) }
        return update
    }

    private fun check() {
        if (job?.isActive == true || isRecent(CHECKED, PERIOD) || isRecent(FAILED, RETRY)) return
        job = scope.launch {
            try {
                withContext(Dispatchers.IO) { ask() }?.let(::save)
                preferences.edit {
                    putLong(CHECKED, now())
                    remove(FAILED)
                }
            } catch (_: IOException) {
                preferences.edit { putLong(FAILED, now()) }
            }
        }
    }

    /** A clock set back makes a time to come, which is not recent. */
    private fun isRecent(key: String, period: Long) = now() - preferences.getLong(key, 0) in 0 until period

    private class Answer(val update: AppUpdate?, val tag: String?)

    /** Null when nothing changed since the last answer. */
    private fun ask(): Answer? {
        val address = address()
        val request = Request.Builder().url("$address/repos/$REPOSITORY/releases?per_page=20")
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "OpenArc")
        // The last answer was read for the version that ran then, which may be this one's predecessor.
        if (preferences.getLong(TAG_BUILD, 0) == installed) preferences.getString(TAG, null)?.let { request.header("If-None-Match", it) }
        client.newCall(request.build()).execute().use { response ->
            if (response.code == 304) return null
            if (!response.isSuccessful) throw IOException("HTTP ${response.code}")
            val releases = try {
                json.decodeFromString<List<Release>>(response.body.string())
            } catch (error: IllegalArgumentException) {
                throw IOException(error)
            }
            return Answer(newest(releases, installed, files = if (address == GITHUB_API) GITHUB_FILES else "$address/"), response.header("ETag"))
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
    internal class Release(
        @SerialName("tag_name") val tag: String,
        val draft: Boolean = false,
        val prerelease: Boolean = false,
        val assets: List<Asset> = emptyList(),
    ) {
        @Serializable
        class Asset(val name: String, @SerialName("browser_download_url") val address: String, val size: Long)

        /** Null without an APK under [files]: one from elsewhere is not the project's own. */
        fun update(files: String): AppUpdate? {
            val (version, build) = TAG_NAME.matchEntire(tag)?.destructured ?: return null
            if (draft) return null
            val asset = assets.firstOrNull { it.name.equals("OpenArc-Android-$version-$build-arm64.apk", ignoreCase = true) } ?: return null
            val address = asset.address.toHttpUrlOrNull()?.toString() ?: return null
            if (!address.startsWith(files) || asset.size <= 0) return null
            return AppUpdate(version, build.toLongOrNull() ?: return null, address, asset.size)
        }
    }

    internal companion object {
        const val GITHUB_API = "https://api.github.com"
        const val REPOSITORY = "levochkaa/OpenArc"
        const val GITHUB_FILES = "https://github.com/$REPOSITORY/releases/download/"
        const val SETTLING = 30_000L
        const val PERIOD = 24 * 60 * 60 * 1000L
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
        private const val TOLD = "openarc.update.told"
        private const val TOLD_AT = "openarc.update.toldAt"

        /** The newest stable version after [installed]; while there is none, the newest pre-release. */
        fun newest(releases: List<Release>, installed: Long, files: String): AppUpdate? {
            val newer = releases.mapNotNull { release -> release.update(files)?.takeIf { it.build > installed }?.let { release.prerelease to it } }
            return newer.filter { (isPrerelease, _) -> !isPrerelease }.ifEmpty { newer }.maxByOrNull { (_, update) -> update.build }?.second
        }
    }
}
