package com.levochkaa.openarc.ui.ai

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.icu.util.ULocale
import android.net.Uri
import android.view.inputmethod.InputMethodManager
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.onWindowFocus
import com.levochkaa.openarc.ui.settings.locale
import java.util.Locale

internal object Microphone {
    /** Asks on first use and tells whether the app may listen. Once Android no longer asks, the way to its settings shows. */
    fun request(context: Context, onAnswer: (Boolean) -> Unit) {
        val activity = context.activity
        if (activity.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            onAnswer(true)
            return
        }
        var launcher: ActivityResultLauncher<String>? = null
        launcher = activity.activityResultRegistry.register("microphone", ActivityResultContracts.RequestPermission()) { isAllowed ->
            launcher?.unregister()
            if (!isAllowed && !activity.shouldShowRequestPermissionRationale(Manifest.permission.RECORD_AUDIO)) explain(activity)
            activity.window.decorView.onWindowFocus { onAnswer(isAllowed) }
        }
        launcher.launch(Manifest.permission.RECORD_AUDIO)
    }

    private fun explain(context: Context) {
        Alert(
            context, null, context.getString(R.string.oa_dictation_needs_the_microphone_allow_it_for_openarc_in_settings),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_browser_action_cancel), AlertAction.Role.CANCEL),
                AlertAction(context.getString(R.string.oa_browser_share_open_settings), AlertAction.Role.PREFERRED) {
                    val page = Intent(
                        android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null),
                    )
                    try {
                        context.startActivity(page)
                    } catch (_: ActivityNotFoundException) {
                        // Some work profiles have no settings to show.
                    }
                },
            ),
        ).show()
    }

    /** The language chosen for Voice Search, else the keyboard's, else null for the system's. */
    fun language(context: Context, settings: Settings): String? {
        chosen(settings)?.let { return it }
        val keyboard = context.getSystemService(InputMethodManager::class.java)?.currentInputMethodSubtype
        return keyboard?.languageTag?.takeIf { it.isNotEmpty() }
    }

    /**
     * The language the voice assistant listens and answers in: the one chosen for Voice Search, else the app's. The
     * keyboard, which nobody sees there, is often left in English.
     */
    fun assistantLanguage(context: Context, settings: Settings): String = chosen(settings) ?: withRegion(context.locale)

    private fun chosen(settings: Settings) =
        settings.preferences.getString("browser.settings.voiceSearchLanguage", null)?.takeIf { it.isNotEmpty() }

    /** `ru-RU` for `ru` and `zh-CN` for `zh-Hans`: speech recognizers name their languages by region. */
    internal fun withRegion(locale: Locale): String {
        val full = ULocale.addLikelySubtags(ULocale.forLocale(locale))
        return if (full.country.isEmpty()) locale.toLanguageTag() else "${full.language}-${full.country}"
    }
}
