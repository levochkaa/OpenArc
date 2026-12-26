package com.levochkaa.openarc.data.downloads

import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.net.Uri
import androidx.core.net.toUri

/** The download managers on this device: apps that take the address of any file, but not of any page as a browser does. */
class DownloadApps(private val context: Context) {
    /** [id] is what the setting keeps. [part] names the app's screen when several of them take files. */
    data class App(val id: String, val name: String, val part: String? = null)

    private val packages get() = context.packageManager

    /** By name. */
    fun all(): List<App> {
        val takers = takers(view(ANY_FILE.toUri(), ANY_TYPE))
        // A download manager's own browser is a screen of its own.
        val browsers = takers(view(ANY_PAGE.toUri(), null)).mapTo(HashSet()) { it.component }
        val screens = takers.filter { it.component !in browsers }.distinctBy { it.component }
        return screens.map { screen ->
            val hasSeveral = screens.count { it.packageName == screen.packageName } > 1
            App(
                screen.component.flattenToString(), screen.applicationInfo.loadLabel(packages).toString(),
                if (hasSeveral) screen.loadLabel(packages).toString() else null,
            )
        }.sortedBy { it.name.lowercase() }
    }

    /** The app the setting names, while it is on this device. */
    fun chosen(id: String): App? = if (id == OPENARC) null else all().firstOrNull { it.id == id }

    /**
     * What opens [download] in [app]. Null when it does not take this type, and for what never leaves the browser: a private
     * page's file, and one the page made, which has no address.
     */
    fun intent(download: Download, app: App): Intent? {
        val url = download.linkUrl?.takeIf { !download.isPrivate } ?: return null
        val component = ComponentName.unflattenFromString(app.id) ?: return null
        // Android refuses an intent the app does not declare, also one that names its screen.
        return listOf(download.mimeType, ANY_TYPE)
            .map { view(url.toUri().normalizeScheme(), it).setPackage(component.packageName) }
            .firstOrNull { intent -> takers(intent).any { it.component == component } }
            ?.setComponent(component)
    }

    /** False when the app could not be opened. */
    fun open(intent: Intent): Boolean = try {
        context.startActivity(intent)
        true
    } catch (_: ActivityNotFoundException) {
        false
    } catch (_: SecurityException) {
        false
    }

    private val ActivityInfo.component get() = ComponentName(packageName, name)

    private fun takers(intent: Intent): List<ActivityInfo> = packages.queryIntentActivities(intent, PackageManager.MATCH_ALL)
        .map { it.activityInfo }
        .filter { it.exported && it.permission == null && it.packageName != context.packageName }

    private fun view(url: Uri, type: String?) = Intent(Intent.ACTION_VIEW).setDataAndType(url, type)
        .addCategory(Intent.CATEGORY_BROWSABLE).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    companion object {
        /** The setting's value for the browser's own downloads. */
        const val OPENARC = "openarc"

        private const val ANY_PAGE = "https://example.com/"
        private const val ANY_FILE = "https://example.com/file.bin"
        private const val ANY_TYPE = "application/octet-stream"
    }
}
