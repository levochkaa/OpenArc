package com.levochkaa.openarc.data.downloads

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import android.text.format.Formatter
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.levochkaa.openarc.data.R
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Keeps the process alive while a transfer runs and shows its progress. Without the permission for notifications it
 * works the same, unseen.
 */
class DownloadService : Service() {
    private val scope = MainScope()

    override fun onBind(intent: Intent?): IBinder? = null

    private var watching: Job? = null
    private var lastStart = 0

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStart = startId
        val downloads = downloads
        intent?.getStringExtra(CANCEL)?.let { downloads?.cancel(it) }
        show(downloads?.entries?.value.orEmpty())
        // Anew with each start: one that comes while the service ends keeps it, and its transfer may have ended too.
        watching?.cancel()
        if (downloads == null) stop() else watching = scope.launch { watch(downloads) }
        return START_NOT_STICKY
    }

    private suspend fun watch(downloads: Downloads) {
        downloads.entries.collect { entries ->
            if (entries.none { it.isActive }) return@collect stop()
            show(entries)
            // The system drops updates that come faster; the flow keeps the latest.
            delay(500)
        }
    }

    private fun stop() {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        // Not one whose next start is on its way: Android ends an app whose service goes before it answers a start.
        stopSelf(lastStart)
    }

    private fun show(entries: List<Download>) {
        val notification = notification(entries.filter { it.isActive })
        try {
            ServiceCompat.startForeground(this, NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } catch (_: IllegalStateException) {
            // Android 15 gives this kind six hours a day, and they are used up. The transfer runs without a service.
            stop()
        }
    }

    /** Anyone who sees the screen can read it, so a private page's file has no name here. */
    private fun notification(active: List<Download>): Notification {
        val single = active.singleOrNull()
        val names = active.filter { !it.isPrivate }.map { it.fileName }
        val received = active.sumOf { it.receivedBytes }
        val total = active.sumOf { it.totalBytes ?: 0 }.takeIf { active.isNotEmpty() && active.all { it.progress != null } }
        val builder = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(names.singleOrNull()?.takeIf { single != null } ?: getString(R.string.oa_downloading))
            .setContentText(if (single == null) names.joinToString() else progress(this, single))
            .setProgress(1000, if (total == null) 0 else (received * 1000 / total).toInt(), total == null)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_PROGRESS)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        packageManager.getLaunchIntentForPackage(packageName)?.let {
            it.putExtra(SHOWS_DOWNLOADS, true)
            builder.setContentIntent(PendingIntent.getActivity(this, 0, it, FLAGS))
        }
        if (single != null) {
            val cancel = Intent(this, DownloadService::class.java).putExtra(CANCEL, single.id)
            builder.addAction(0, getString(R.string.oa_cancel), PendingIntent.getService(this, 1, cancel, FLAGS))
        }
        return builder.build()
    }

    /** Android 15 ends this kind of service after six hours; the transfer goes on for as long as the process lives. */
    override fun onTimeout(startId: Int, fgsType: Int) = stop()

    override fun onDestroy() = scope.cancel()

    companion object {
        /** An extra of the launcher intent behind the notification: open the Downloads screen. */
        const val SHOWS_DOWNLOADS = "openarc.showsDownloads"
        private const val CANCEL = "cancel"
        private const val CHANNEL = "downloads"
        private const val NOTIFICATION = 1
        private const val FLAGS = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT

        private var downloads: Downloads? = null

        fun start(context: Context, downloads: Downloads) {
            this.downloads = downloads
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, context.getString(R.string.oa_downloads), NotificationManager.IMPORTANCE_LOW),
            )
            try {
                ContextCompat.startForegroundService(context, Intent(context, DownloadService::class.java))
            } catch (_: IllegalStateException) {
                // The app is in the background, where Android 12 and up start no service. The transfer runs without one
                // until a window comes back ([Downloads.addWindow]).
            }
        }

        /** The amount of a transfer, after "Paused" for one that stands still, or why it does. */
        fun progress(context: Context, download: Download): String {
            val amount = amount(context, download)
            if (download.status != Download.Status.PAUSED) return amount
            return download.error ?: "${context.getString(R.string.oa_paused)} · $amount"
        }

        /** "1.3 MB of 3 MB", or the bytes alone while the size is unknown. */
        private fun amount(context: Context, download: Download): String {
            val received = Formatter.formatShortFileSize(context, download.receivedBytes)
            val total = download.totalBytes?.takeIf { it > 0 } ?: return received
            return context.getString(R.string.oa_downloads_toast_progress, received, Formatter.formatShortFileSize(context, total))
        }
    }
}
