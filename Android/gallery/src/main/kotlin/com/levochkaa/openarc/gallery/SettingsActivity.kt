package com.levochkaa.openarc.gallery

import android.content.res.Configuration
import android.os.Bundle
import androidx.activity.ComponentActivity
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
                Appearance.start(shell.services.settings, kotlinx.coroutines.MainScope())
            }
            shell.onShow = { if (it == ShellScreen.Settings) open(shell, "settings") else shell.toast("show $it") }
            open(shell, intent.getStringExtra("show") ?: "settings")
        }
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
