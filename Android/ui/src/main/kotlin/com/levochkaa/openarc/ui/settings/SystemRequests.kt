package com.levochkaa.openarc.ui.settings

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProviderInfo
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.net.toUri
import com.levochkaa.openarc.data.system.GOOGLE_PLAY
import com.levochkaa.openarc.data.system.installer
import com.levochkaa.openarc.ui.kit.activity

/** The app's widgets, which the launcher adds with a question of its own. */
object HomeScreenWidgets {
    /** Empty when the launcher takes no such requests. */
    fun all(context: Context): List<AppWidgetProviderInfo> {
        val manager = AppWidgetManager.getInstance(context) ?: return emptyList()
        if (!manager.isRequestPinAppWidgetSupported) return emptyList()
        return manager.getInstalledProvidersForPackage(context.packageName, null)
    }

    fun add(context: Context, widget: AppWidgetProviderInfo) {
        AppWidgetManager.getInstance(context).requestPinAppWidget(widget.provider, null, null)
    }
}

object Support {
    const val RELEASES = "https://openarcbrowser.app/releases/"
    const val PRIVACY_POLICY = "https://openarcbrowser.app/privacy/"
    const val TERMS = "https://openarcbrowser.app/terms/"

    /** Takes one-time and monthly tips. Google Play forbids leading its copies to it. */
    const val TIPS = "https://ko-fi.com/levochka"
    private const val ADDRESS = "support@openarcbrowser.app"

    /** "1.0 (12)" */
    fun version(context: Context): String {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        return "${info.versionName} (${info.longVersionCode})"
    }

    /** A new email to the team that names the version and the system, so a reply needs no questions about them. */
    fun contact(context: Context): Boolean {
        val subject = "OpenArc ${version(context)}, Android ${Build.VERSION.RELEASE}"
        return context.open(Intent(Intent.ACTION_SENDTO, "mailto:$ADDRESS?subject=${Uri.encode(subject)}".toUri()))
    }

    /** The app's page in the store it came from. */
    fun rate(context: Context): Boolean {
        val page = Intent(Intent.ACTION_VIEW, "market://details?id=${context.packageName}".toUri())
        // A phone with two stores would ask which one to open. An app from a file has an installer that is no store.
        val stores = listOfNotNull(context.installer, GOOGLE_PLAY)
        return stores.any { context.open(Intent(page).setPackage(it)) } || context.open(page)
    }

    /** Plain text to any app. */
    fun share(context: Context, text: String) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        context.open(Intent.createChooser(send, null))
    }
}

private fun Context.open(intent: Intent): Boolean = try {
    activity.startActivity(intent)
    true
} catch (_: ActivityNotFoundException) {
    false
}
