package com.levochkaa.openarc.data.system

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build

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
 * Null without one, and always in a build people get. Read in this process: `apksim` sometimes crashes as an app starts
 * another one, such as `getprop`.
 */
@SuppressLint("PrivateApi")
internal fun Context.debugAddress(name: String): String? {
    if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0) return null
    return try {
        val get = Class.forName("android.os.SystemProperties").getMethod("get", String::class.java)
        (get.invoke(null, "debug.openarc.$name") as String).trim().ifEmpty { null }
    } catch (_: ReflectiveOperationException) {
        null
    }
}
