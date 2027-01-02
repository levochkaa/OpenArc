package com.levochkaa.openarc.data.updates

import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import androidx.core.content.edit
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.account.AccountStore
import com.levochkaa.openarc.data.system.debugAddress
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import uniffi.openarc_core.coreUsageMark
import uniffi.openarc_core.coreUsageMarkCheckSeconds
import uniffi.openarc_core.coreUsageMarkRetrySeconds

/**
 * Tells the project's server once a UTC day that a copy was used, without saying which (docs/usage-marks.md). The core
 * decides what a mark says and when it is due. One per process, on the main thread.
 */
class UsageMarks internal constructor(
    private val settings: Settings,
    private val scope: CoroutineScope,
    private val version: String,
    /** When this copy was installed, in milliseconds. */
    private val installedAt: Long,
    private val client: OkHttpClient,
    private val now: () -> Long,
    /** The project's server, or what stands in for it; null for a copy that sends nothing. Read off the main thread. */
    private val address: () -> String?,
) {
    constructor(context: Context, settings: Settings, scope: CoroutineScope) : this(
        settings, scope,
        // A test build adds a name to its version: "0.6.20-debug".
        version = context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty().substringBefore('-'),
        installedAt = context.packageManager.getPackageInfo(context.packageName, 0).firstInstallTime,
        client = OkHttpClient.Builder().callTimeout(30, TimeUnit.SECONDS).followSslRedirects(false).build(),
        now = System::currentTimeMillis,
        address = {
            // Nobody uses a debug build or an emulator's copy; a check names its own server.
            val isCheck = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0 ||
                Build.HARDWARE in setOf("ranchu", "goldfish")
            if (isCheck) context.debugAddress("usage") else AccountStore.OFFICIAL_SERVER
        },
    )

    private val preferences = settings.preferences
    private var windows = 0
    private var ticking: Job? = null
    private var sending: Job? = null
    private var failedAt: Long? = null

    /** A window came to the screen: looks now and every hour while one is there. */
    fun appeared() {
        windows += 1
        if (ticking?.isActive == true) return
        ticking = scope.launch {
            while (true) {
                sendIfDue()
                delay((coreUsageMarkCheckSeconds() * 1000).toLong())
            }
        }
    }

    /** A window left the screen. */
    fun left() {
        windows -= 1
        if (windows == 0) ticking?.cancel()
    }

    private fun sendIfDue() {
        if (!settings.sendsUsageMark.value || sending?.isActive == true) return
        if (failedAt?.let { now() - it in 0 until (coreUsageMarkRetrySeconds() * 1000).toLong() } == true) return
        val mark = coreUsageMark(preferences.getString(STATE, null), "android", version, now() / 1000.0, installedAt / 1000.0) ?: return
        sending = scope.launch {
            val isTaken = withContext(Dispatchers.IO) { send(mark.body) } ?: return@launch
            failedAt = if (isTaken) null else now()
            if (isTaken) preferences.edit { putString(STATE, mark.state) }
        }
    }

    /** Whether the server took it, or null where there is none to send to. */
    private fun send(body: String): Boolean? {
        val address = address() ?: return null
        val request = Request.Builder().url("$address/v1/usage").header("User-Agent", "OpenArc")
            .post(body.toRequestBody("application/json".toMediaType())).build()
        return try {
            client.newCall(request).execute().use { it.isSuccessful }
        } catch (_: IOException) {
            false
        }
    }

    internal companion object {
        const val STATE = "openarc.usageMark"
    }
}
