package com.levochkaa.openarc.gallery

import android.content.res.Configuration
import android.content.res.Resources
import android.os.Bundle
import android.os.LocaleList
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.settings.AppIconScreen
import com.levochkaa.openarc.ui.settings.AppLanguage
import com.levochkaa.openarc.ui.settings.AppLanguageScreen
import com.levochkaa.openarc.ui.settings.Appearance
import com.levochkaa.openarc.ui.settings.ClearDataScreen
import com.levochkaa.openarc.ui.settings.LicensesScreen
import com.levochkaa.openarc.ui.settings.PrivacyScreen
import com.levochkaa.openarc.ui.settings.SettingsScreen
import com.levochkaa.openarc.ui.settings.SiteSettingsScreen
import com.levochkaa.openarc.ui.settings.TranslationScreen
import com.levochkaa.openarc.ui.settings.VoiceSearchScreen
import com.levochkaa.openarc.ui.settings.WebsiteDataScreen
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch

/** `--es show settings|site|privacy|data|clear|language|voice|translation|licenses|icon`. */
class SettingsActivity : ComponentActivity() {
    private var shell: FakeShell? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        FakeShell.start(this) { shell ->
            this.shell = shell
            AppLanguage.apply(this, shell.services.settings)
            if (!isStarted) {
                isStarted = true
                shell.services.privacy.start()
                shell.services.sites.start()
                Appearance.start(shell.services.settings, MainScope())
            }
            lifecycleScope.launch { shell.services.settings.appLanguage.flow.collect(::applyLocale) }
            shell.onShow = { if (it == ShellScreen.Settings) open(shell, "settings") else shell.toast("show $it") }
            open(shell, intent.getStringExtra("show") ?: "settings")
        }
    }

    /** apksim keeps the language chosen for the app but does not send the change, so this does. */
    private fun applyLocale(tag: String) {
        val locales = if (tag.isEmpty()) Resources.getSystem().configuration.locales else LocaleList.forLanguageTags(tag)
        if (locales == resources.configuration.locales) return
        val configuration = Configuration(resources.configuration).apply { setLocales(locales) }
        @Suppress("DEPRECATION")
        for (each in listOf(resources, application.resources)) each.updateConfiguration(configuration, each.displayMetrics)
        onConfigurationChanged(configuration)
        window.decorView.dispatchConfigurationChanged(configuration)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        shell?.let { AppLanguage.apply(this, it.services.settings) }
        super.onConfigurationChanged(newConfig)
    }

    private fun open(shell: FakeShell, name: String) {
        when (name) {
            "icon" -> AppIconScreen.show(this)
            "clear" -> ClearDataScreen.show(this, shell)
            else -> Sheet.show(
                this,
                when (name) {
                    "site" -> SiteSettingsScreen(this, shell)
                    "privacy" -> PrivacyScreen(this, shell)
                    "data" -> WebsiteDataScreen(this, shell)
                    "language" -> AppLanguageScreen(this, shell)
                    "voice" -> VoiceSearchScreen(this, shell)
                    "translation" -> TranslationScreen(this, shell)
                    "licenses" -> LicensesScreen(this, shell)
                    else -> SettingsScreen(this, shell)
                },
            )
        }
    }

    private companion object {
        var isStarted = false
    }
}
