package com.levochkaa.openarc.data.updates

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.IntentCompat
import androidx.core.content.edit
import com.levochkaa.openarc.data.R
import com.levochkaa.openarc.data.updates.ApkInstaller.Outcome
import java.io.File
import java.io.IOException

/**
 * Android's own installer. It takes only an APK of this app with the same key that is not older. From Android 12 on it
 * mostly asks nothing more once the person allowed OpenArc to install apps.
 */
internal class SystemInstaller(private val context: Context) : ApkInstaller {
    override var listener: ((Outcome) -> Unit)? = null

    @Volatile
    private var session = 0

    init {
        current = this
    }

    override val isAllowed: Boolean get() = context.packageManager.canRequestPackageInstalls()

    override fun askToBeAllowed() =
        open(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", context.packageName, null)))

    override fun install(apk: File) {
        val installer = context.packageManager.packageInstaller
        try {
            // Those the person never answered.
            installer.mySessions.forEach { installer.abandonSession(it.sessionId) }
            val params = SessionParams(SessionParams.MODE_FULL_INSTALL)
            params.setAppPackageName(context.packageName)
            params.setSize(apk.length())
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) params.setRequireUserAction(SessionParams.USER_ACTION_NOT_REQUIRED)
            session = installer.createSession(params)
            installer.openSession(session).use { open ->
                open.openWrite("OpenArc.apk", 0, apk.length()).use { output ->
                    apk.inputStream().use { it.copyTo(output, 1 shl 16) }
                    open.fsync(output)
                }
                UpdatedReceiver.expect(context, true)
                open.commit(answer(session).intentSender)
            }
        } catch (error: SecurityException) {
            // Installing is not allowed on this device at all.
            throw IOException(error)
        } catch (error: IllegalStateException) {
            throw IOException(error)
        }
    }

    /** The system fills the outcome in. */
    private fun answer(session: Int): PendingIntent {
        val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        val intent = Intent(context, InstallReceiver::class.java)
        return PendingIntent.getBroadcast(context, session, intent, mutable or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    fun received(answer: Intent) {
        if (answer.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, 0) != session) return
        val status = answer.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            // With the app away Android starts nothing, and the person asks again.
            // A question they left is still in the installer's task, and Android would show that one again.
            IntentCompat.getParcelableExtra(answer, Intent.EXTRA_INTENT, Intent::class.java)
                ?.let { open(it.addFlags(Intent.FLAG_ACTIVITY_CLEAR_TASK)) }
        }
        val outcome = when (status) {
            PackageInstaller.STATUS_SUCCESS -> return
            PackageInstaller.STATUS_PENDING_USER_ACTION -> Outcome.ASKING
            // The file is good, but the person or something on the device does not let it in.
            PackageInstaller.STATUS_FAILURE_ABORTED, PackageInstaller.STATUS_FAILURE_BLOCKED -> Outcome.DECLINED
            PackageInstaller.STATUS_FAILURE_STORAGE -> Outcome.NO_SPACE
            else -> Outcome.FAILED
        }
        if (outcome == Outcome.FAILED) Log.w("OpenArc", "update: ${answer.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
        if (outcome != Outcome.ASKING) UpdatedReceiver.expect(context, false)
        listener?.invoke(outcome)
    }

    private fun open(screen: Intent) {
        try {
            context.startActivity(screen.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (error: ActivityNotFoundException) {
            Log.w("OpenArc", "update: no such screen", error)
        }
    }

    companion object {
        /** The receiver is made by the system, which knows no other way to it. */
        internal var current: SystemInstaller? = null
    }
}

/** What the system says of an installation. */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        SystemInstaller.current?.received(intent)
    }
}

/**
 * Android ends the app to install an update and lets nothing bring it back, so the new version says that it is there and a
 * tap opens it. Not after an installation the person did elsewhere.
 */
class UpdatedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_MY_PACKAGE_REPLACED || !preferences(context).getBoolean(EXPECTED, false)) return
        expect(context, false)
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return
        val manager = context.getSystemService(NotificationManager::class.java)
        val channel = NotificationChannel(CHANNEL, context.getString(R.string.oa_browser_settings_updates), NotificationManager.IMPORTANCE_HIGH)
        // It shows over the home screen, but quietly.
        channel.setSound(null, null)
        manager.createNotificationChannel(channel)
        val version = context.packageManager.getPackageInfo(context.packageName, 0).run { "$versionName ($longVersionCode)" }
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setContentTitle("OpenArc")
            .setContentText(context.getString(R.string.oa_browser_whats_new_card_title, version))
            .setContentIntent(PendingIntent.getActivity(context, 0, launch, PendingIntent.FLAG_IMMUTABLE))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .build()
        manager.notify(NOTIFICATION, notification)
    }

    companion object {
        private const val EXPECTED = "isExpected"
        private const val CHANNEL = "updates"
        private const val NOTIFICATION = 2

        private fun preferences(context: Context) = context.getSharedPreferences("AppUpdate", Context.MODE_PRIVATE)

        /** Written at once: the process may end any moment. */
        internal fun expect(context: Context, isExpected: Boolean) =
            preferences(context).edit(commit = true) { putBoolean(EXPECTED, isExpected) }
    }
}
