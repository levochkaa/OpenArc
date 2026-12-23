package com.levochkaa.openarc.data.system

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import java.io.IOException

const val GOOGLE_PLAY = "com.android.vending"

/** The package of the app that installed this one. */
val Context.installer: String?
    get() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        packageManager.getInstallSourceInfo(packageName).installingPackageName
    } else {
        @Suppress("DEPRECATION")
        packageManager.getInstallerPackageName(packageName)
    }

/** Google Play updates this copy by itself. The build made for it says so whoever installed it. */
val Context.isFromGooglePlay: Boolean
    get() = installer == GOOGLE_PLAY ||
        packageManager.getApplicationInfo(packageName, PackageManager.GET_META_DATA).metaData?.getString(STORE) == "play"

private const val STORE = "com.levochkaa.openarc.store"

/**
 * An address that stands in for a server while a debug build is checked: `adb shell setprop debug.openarc.NAME http://…`.
 * Null without one, and always in a build people get. Reads from another process, so not on the main thread.
 */
internal fun Context.debugAddress(name: String): String? {
    if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0) return null
    return try {
        ProcessBuilder("getprop", "debug.openarc.$name").start().inputStream.bufferedReader().use { it.readText() }.trim().ifEmpty { null }
    } catch (_: IOException) {
        null
    }
}
