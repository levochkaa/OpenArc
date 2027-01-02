package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.view.Gravity
import android.view.View
import androidx.activity.ComponentActivity
import androidx.core.view.isVisible
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.data.downloads.DownloadApps
import com.levochkaa.openarc.data.downloads.DownloadQuestions
import com.levochkaa.openarc.data.downloads.Downloads
import com.levochkaa.openarc.data.updates.UpdateInstall
import com.levochkaa.openarc.ui.kit.breakable
import com.levochkaa.openarc.ui.Messages
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.system.Clipboard
import com.levochkaa.openarc.ui.system.Notifications
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/** Has the window of [lifecycle] ask from its start to its end; the one that came to the front last goes first. */
internal fun Downloads.askIn(lifecycle: Lifecycle, questions: DownloadQuestions) {
    lifecycle.addObserver(LifecycleEventObserver { _, event ->
        when (event) {
            Lifecycle.Event.ON_CREATE, Lifecycle.Event.ON_RESUME -> addWindow(questions)
            Lifecycle.Event.ON_DESTROY -> removeWindow(questions)
            else -> {}
        }
    })
}

/** Whether a file may be written: its name, where it comes from, and the other app that could fetch it. */
internal class DownloadQuestion(
    private val activity: ComponentActivity,
    private val settings: Settings,
    private val messages: Messages,
    /** The person said yes: `start` lets the transfer go on. */
    private val onAccept: (download: Download, start: () -> Unit) -> Unit = { _, start -> start() },
) : DownloadQuestions {
    override fun ask(download: Download, answer: (Boolean) -> Unit) {
        val apps = DownloadApps(activity)
        val app = apps.chosen(settings.downloadApp.value)
        val intent = app?.let { apps.intent(download, it) }
        Alert(
            activity,
            title = activity.getString(R.string.oa_downloads_confirm_title, breakable(download.fileName)),
            message = message(activity, download),
            actions = listOfNotNull(
                // The other app fetches the file itself: the transfer here is dropped.
                intent?.let {
                    AlertAction(activity.getString(R.string.oa_download_with_arg, app.name), AlertAction.Role.PREFERRED) {
                        if (apps.open(intent)) answer(false) else accept(download, answer)
                    }
                },
                if (intent == null) {
                    AlertAction(activity.getString(R.string.oa_downloads_confirm_download), AlertAction.Role.PREFERRED) { accept(download, answer) }
                } else {
                    AlertAction(activity.getString(R.string.oa_download_with_arg, "OpenArc")) { accept(download, answer) }
                },
                // Instead of the file: the transfer is dropped.
                download.linkUrl?.let { url ->
                    AlertAction(activity.getString(R.string.oa_copy_link)) {
                        answer(false)
                        Clipboard.copyLink(activity, url, messages)
                    }
                },
                AlertAction(activity.getString(R.string.oa_cancel), AlertAction.Role.CANCEL) { answer(false) },
            ),
        ).show()
    }

    private fun accept(download: Download, answer: (Boolean) -> Unit) {
        onAccept(download) { answer(true) }
        Notifications.askForDownloads(activity)
    }

    companion object {
        /** Where the file comes from, and everything there is to warn about: nothing else asks about it. */
        fun message(context: Context, download: Download) = listOfNotNull(
            download.host?.let { context.getString(R.string.oa_downloads_confirm_source, it) },
            context.getString(R.string.oa_this_file_could_harm_your_device).takeIf { download.isDangerous },
            context.getString(R.string.oa_this_file_comes_over_an_unencrypted_connection).takeIf { download.isUnencrypted },
        ).joinToString("\n").ifEmpty { null }
    }
}

/**
 * Asks before a download is written and shows the ones this window started above the bar, which they ride. The app's own
 * update is among them in every window.
 */
internal class WindowDownloads(private val window: BrowserWindow) {
    private val activity = window.activity
    private val downloads = window.services.downloads
    private val updates = window.services.updates.install

    /** The person closed the update's row here. It comes back with the next download of one. */
    private var isUpdateClosed = false
    private var wasUpdating = false

    /** The newest first. */
    private var ids = listOf<String>()
    private val toasts = DownloadToasts(activity, ::open, ::close)
    private var isDropping = false
    private val drop = SpringValue(0f) { place() }

    init {
        window.chrome.addView(toasts, frame(WRAP, WRAP, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL))
        activity.lifecycleScope.launch { downloads.entries.collect { update() } }
        // Not at once: an update can be there already, and the window is still being made.
        activity.lifecycleScope.launch(Dispatchers.Main) {
            updates.entries.collect { entries ->
                val isUpdating = entries.any { it.status == Download.Status.DOWNLOADING }
                if (isUpdating && !wasUpdating) isUpdateClosed = false
                wasUpdating = isUpdating
                update()
            }
        }
        downloads.askIn(activity.lifecycle, DownloadQuestion(activity, window.services.settings, window, ::accept))
    }

    private fun accept(download: Download, start: () -> Unit) {
        ids = listOf(download.id) + ids
        start()
        update()
    }

    private fun update() {
        val entries = downloads.entries.value
        ids = ids.filter { id -> entries.any { it.id == id } }
        val own = if (isUpdateClosed) emptyList() else updates.entries.value
        val shown = own + ids.mapNotNull { id -> entries.firstOrNull { it.id == id } }
        if (isDropping && shown.isEmpty()) return
        isDropping = false
        val appears = toasts.visibility != View.VISIBLE && shown.isNotEmpty()
        toasts.show(shown)
        if (!appears) return
        // It rises out from under the bar once the question has gone.
        drop.snapTo(1f)
        toasts.postDelayed({ drop.animateTo(0f, Spring(0.16f), threshold = 0.002f) }, 100)
    }

    fun place(shift: Float) {
        toasts.translationX = shift
        toasts.requestLayout()
    }

    /**
     * Twenty dp above the bar, or above the system's navigation once the bar is gone; only over the page, and not while
     * Find on Page is in the bar's place.
     */
    fun place() {
        val rest = minOf(window.motion.top - window.view.height, -window.view.edges.bars.bottom.toFloat()) - activity.dp(20f)
        toasts.translationY = rest + drop.value * (window.barHeight + activity.dp(20f) + toasts.height)
        toasts.isAway = window.mode != BrowserWindow.Mode.BROWSING || !window.bar.isVisible
    }

    private fun open(download: Download) {
        if (download.id == UpdateInstall.ID) return Notifications.proceed(activity, updates)
        ids = ids - download.id
        update()
        window.show(ShellScreen.Downloads)
    }

    /** Cancels a transfer still running. The last toast drops under the bar. */
    private fun close(download: Download) {
        // Set before a cancelled one leaves its list, which else takes the row away at once.
        isDropping = toasts.count == 1
        val isUpdate = download.id == UpdateInstall.ID
        if (isUpdate) isUpdateClosed = true else ids = ids - download.id
        if (download.status == Download.Status.DOWNLOADING || download.status == Download.Status.PAUSED) {
            (if (isUpdate) updates else downloads).cancel(download.id)
        }
        if (!isDropping) return update()
        animate(0.06f, Curves.easeIn, onEnd = {
            if (isDropping) {
                isDropping = false
                toasts.show(emptyList())
            }
            drop.snapTo(0f)
        }) { drop.snapTo(it) }
    }
}
