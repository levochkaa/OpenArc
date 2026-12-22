package com.levochkaa.openarc.ui.spaces

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.ComponentActivity
import androidx.core.app.ActivityCompat

/**
 * Asks once for the notification that shows a transfer's progress outside the app; the window calls it after the first
 * download the person accepts. The transfer runs whatever they answer.
 */
fun askForDownloadNotifications(activity: ComponentActivity) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val permission = Manifest.permission.POST_NOTIFICATIONS
    val asked = activity.getSharedPreferences("DownloadNotifications", 0)
    if (asked.getBoolean("asked", false) || activity.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) return
    asked.edit().putBoolean("asked", true).apply()
    ActivityCompat.requestPermissions(activity, arrayOf(permission), 0)
}
