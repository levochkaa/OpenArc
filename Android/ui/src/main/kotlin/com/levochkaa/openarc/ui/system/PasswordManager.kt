package com.levochkaa.openarc.ui.system

import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.UserManager
import android.provider.Settings
import android.view.autofill.AutofillManager
import androidx.core.net.toUri
import com.levochkaa.openarc.ui.kit.activity

/** The system's autofill service, which saves and fills passwords for OpenArc: it keeps none itself. */
object PasswordManager {
    /** What [AutofillManager.isAutofillSupported] asks the service for, which can keep the main thread for 5 s and throw. */
    fun isAvailable(context: Context): Boolean = manager(context) != null &&
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_AUTOFILL) &&
        context.getSystemService(UserManager::class.java)?.hasUserRestriction(UserManager.DISALLOW_AUTOFILL) != true

    fun isOn(context: Context): Boolean = service(context) != null

    /** Null when the person has none on. */
    fun name(context: Context): String? {
        val service = service(context) ?: return null
        val packages = context.packageManager
        // Google's service lives in Play services, whose name tells nobody anything.
        if (service.packageName == "com.google.android.gms") return "Google"
        return try {
            packages.getServiceInfo(service, 0).loadLabel(packages).toString()
        } catch (_: PackageManager.NameNotFoundException) {
            service.packageName
        }
    }

    /** The system's list of password managers. */
    fun choose(context: Context) {
        // The system asks which app wants to be chosen, and lists them all for one it does not know.
        val list = Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, "package:any".toUri())
        for (page in listOf(list, Intent(Settings.ACTION_SETTINGS))) {
            try {
                return context.activity.startActivity(page)
            } catch (_: ActivityNotFoundException) {
                // The next page is less exact and more common.
            }
        }
    }

    private fun service(context: Context): ComponentName? = try {
        manager(context)?.autofillServiceComponentName
    } catch (_: RuntimeException) {
        // The system did not answer in time.
        null
    }

    private fun manager(context: Context): AutofillManager? = context.getSystemService(AutofillManager::class.java)
}
