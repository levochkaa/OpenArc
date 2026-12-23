package com.levochkaa.openarc.ui.shell

import android.view.Gravity
import android.view.View
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.ui.kit.breakable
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
import com.levochkaa.openarc.ui.spaces.askForDownloadNotifications
import kotlinx.coroutines.launch

/** Asks before a download is written and shows the ones this window started above the bar, which they ride. */
internal class WindowDownloads(private val window: BrowserWindow) {
    private val activity = window.activity
    private val downloads = window.services.downloads

    /** The newest first. */
    private var ids = listOf<String>()
    private val toasts = DownloadToasts(activity, ::open, ::close)
    private var isDropping = false
    private val drop = SpringValue(0f) { place() }

    private val question: (Download, (Boolean) -> Unit) -> Unit = ::ask

    init {
        window.chrome.addView(toasts, frame(WRAP, WRAP, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL))
        activity.lifecycleScope.launch { downloads.entries.collect { update() } }
        // The window in front asks.
        activity.lifecycle.addObserver(LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) downloads.confirmation = question
            if (event == Lifecycle.Event.ON_DESTROY && downloads.confirmation === question) downloads.confirmation = null
        })
    }

    private fun ask(download: Download, answer: (Boolean) -> Unit) {
        Alert(
            activity,
            title = activity.getString(R.string.oa_downloads_confirm_title, breakable(download.fileName)),
            message = download.host?.let { activity.getString(R.string.oa_downloads_confirm_source, it) },
            actions = listOf(
                AlertAction(activity.getString(R.string.oa_cancel), AlertAction.Role.CANCEL) { answer(false) },
                AlertAction(activity.getString(R.string.oa_downloads_confirm_download), AlertAction.Role.PREFERRED) {
                    ids = listOf(download.id) + ids
                    answer(true)
                    update()
                    askForDownloadNotifications(activity)
                },
            ),
        ).show()
    }

    private fun update() {
        val entries = downloads.entries.value
        ids = ids.filter { id -> entries.any { it.id == id } }
        val shown = ids.mapNotNull { id -> entries.firstOrNull { it.id == id } }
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

    /** Twenty dp above the bar; only over the page. */
    fun place() {
        val rest = window.motion.top - window.view.height - activity.dp(20f)
        toasts.translationY = rest + drop.value * (window.barHeight + activity.dp(20f) + toasts.height)
        toasts.alpha = if (window.mode == BrowserWindow.Mode.BROWSING) 1f else 0f
        toasts.isEnabled = window.mode == BrowserWindow.Mode.BROWSING
    }

    private fun open() {
        ids = emptyList()
        update()
        window.show(ShellScreen.Downloads)
    }

    /** Cancels a transfer still running. The last toast drops under the bar. */
    private fun close(download: Download) {
        if (download.status == Download.Status.DOWNLOADING || download.status == Download.Status.PAUSED) downloads.cancel(download.id)
        ids = ids - download.id
        if (ids.isNotEmpty()) return update()
        isDropping = true
        animate(0.06f, Curves.easeIn, onEnd = {
            if (isDropping) {
                isDropping = false
                toasts.show(emptyList())
            }
            drop.snapTo(0f)
        }) { drop.snapTo(it) }
    }
}
