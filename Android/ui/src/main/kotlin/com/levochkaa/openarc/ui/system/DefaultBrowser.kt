package com.levochkaa.openarc.ui.system

import android.app.Activity
import android.app.role.RoleManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import com.levochkaa.openarc.ui.kit.activity

/** OpenArc as the app that opens the links of others. */
object DefaultBrowser {
    fun isAvailable(context: Context): Boolean = role(context)?.isRoleAvailable(RoleManager.ROLE_BROWSER) == true

    fun isDefault(context: Context): Boolean = role(context)?.isRoleHeld(RoleManager.ROLE_BROWSER) == true

    /** The system's own question; its page of default apps when OpenArc is the browser or the question may not show. */
    fun ask(context: Context, onAnswer: () -> Unit) {
        val roles = role(context)
        if (roles == null || isDefault(context)) {
            openSettings(context)
            return onAnswer()
        }
        val asked = System.currentTimeMillis()
        var launcher: ActivityResultLauncher<Intent>? = null
        launcher = context.activity.activityResultRegistry.register(
            "defaultBrowser", ActivityResultContracts.StartActivityForResult(),
        ) { result ->
            launcher?.unregister()
            // After two refusals the system answers for the person at once.
            if (result.resultCode != Activity.RESULT_OK && System.currentTimeMillis() - asked < 500) openSettings(context)
            onAnswer()
        }
        try {
            launcher.launch(roles.createRequestRoleIntent(RoleManager.ROLE_BROWSER))
        } catch (_: ActivityNotFoundException) {
            // The role is there and its question is not, as on some trimmed-down systems.
            launcher.unregister()
            openSettings(context)
            onAnswer()
        }
    }

    private fun openSettings(context: Context) {
        try {
            context.activity.startActivity(Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS))
        } catch (_: ActivityNotFoundException) {
            // A device without that page keeps its choice.
        }
    }

    private fun role(context: Context): RoleManager? = context.getSystemService(RoleManager::class.java)
}
