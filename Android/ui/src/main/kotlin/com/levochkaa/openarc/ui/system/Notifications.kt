package com.levochkaa.openarc.ui.system

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.edit
import com.levochkaa.openarc.data.updates.UpdateInstall

/** Android's question about notifications, once for each thing that has something to tell outside the app. */
internal object Notifications {
    /**
     * For the notification that shows a transfer's progress; the window calls it after the first download the person
     * accepts. The transfer runs whatever they answer.
     */
    fun askForDownloads(activity: ComponentActivity) = ask(activity, "asked") {}

    /**
     * The next step of [install], after the question: the installation ends the app, and only a notification leads back.
     * It goes on whatever the person answers.
     */
    fun proceed(activity: ComponentActivity, install: UpdateInstall) = ask(activity, "askedForUpdate") { install.proceed() }

    internal fun ask(activity: ComponentActivity, reason: String, then: () -> Unit) {
        val asked = activity.getSharedPreferences("DownloadNotifications", 0)
        val isSettled = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || asked.getBoolean(reason, false) ||
            activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        if (isSettled) return then()
        asked.edit { putBoolean(reason, true) }
        var launcher: ActivityResultLauncher<String>? = null
        launcher = activity.activityResultRegistry.register("notifications.$reason", ActivityResultContracts.RequestPermission()) {
            launcher?.unregister()
            then()
        }
        launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
}
