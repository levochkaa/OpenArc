package com.levochkaa.openarc.ui.settings

import android.app.Activity
import android.app.role.RoleManager
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProviderInfo
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.net.toUri
import com.levochkaa.openarc.ui.kit.activity

/** OpenArc as the app that opens the links of others. */
object DefaultBrowser {
    fun isAvailable(context: Context): Boolean = role(context)?.isRoleAvailable(RoleManager.ROLE_BROWSER) == true

    fun isDefault(context: Context): Boolean = role(context)?.isRoleHeld(RoleManager.ROLE_BROWSER) == true

    /** The system's own question; its page of default apps when OpenArc is the browser or the question may not show. */
    fun ask(context: Context, onAnswer: () -> Unit) {
        val roles = role(context)
        if (roles == null || isDefault(context)) return openSettings(context)
        val asked = System.currentTimeMillis()
        var launcher: androidx.activity.result.ActivityResultLauncher<Intent>? = null
        launcher = context.activity.activityResultRegistry.register(
            "defaultBrowser", ActivityResultContracts.StartActivityForResult(),
        ) { result ->
            launcher?.unregister()
            // After two refusals the system answers for the person at once.
            if (result.resultCode != Activity.RESULT_OK && System.currentTimeMillis() - asked < 500) openSettings(context)
            onAnswer()
        }
        launcher.launch(roles.createRequestRoleIntent(RoleManager.ROLE_BROWSER))
    }

    private fun openSettings(context: Context) {
        context.open(Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS))
    }

    private fun role(context: Context): RoleManager? = context.getSystemService(RoleManager::class.java)
}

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
    fun rate(context: Context): Boolean =
        context.open(Intent(Intent.ACTION_VIEW, "market://details?id=${context.packageName}".toUri()))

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
