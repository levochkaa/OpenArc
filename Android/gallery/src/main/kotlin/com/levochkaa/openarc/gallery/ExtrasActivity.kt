package com.levochkaa.openarc.gallery

import android.content.res.Configuration
import android.content.res.Resources
import android.os.Bundle
import android.os.LocaleList
import androidx.activity.ComponentActivity
import androidx.core.content.edit
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.onboarding.Onboarding
import com.levochkaa.openarc.ui.shell.BrowserWindow
import kotlinx.coroutines.launch

/**
 * The welcome, the tips and extensions in the real window. `--es show extensions|actions|onboarding|store|none`, none at
 * first launch brings the welcome by itself; `--es step TOUR` starts the welcome there, the default browser's step
 * included; `--ei tip 3` makes the third tip the next; `--ez asks true` lets the engine ask as Chromium does;
 * `--es error TEXT` fails the install; `--es locale ar`.
 */
class ExtrasActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        intent.getStringExtra("locale")?.let(::applyLocale)
        val services = services ?: fakeServices(this).also { services = it }
        val show = intent.getStringExtra("show") ?: "none"
        val preferences = services.settings.preferences
        services.settings.autoOpenKeyboard.value = false
        val extensions = services.engine.extensions as FakeExtensions
        extensions.asksItself = intent.getBooleanExtra("asks", false)
        extensions.nextError = intent.getStringExtra("error")
        preferences.edit {
            putBoolean("browser.mobile.onboardingDone", show != "none" || intent.hasExtra("tip"))
            putInt("BrowserMobileTips.shown", intent.getIntExtra("tip", 99) - 1)
        }
        lifecycleScope.launch {
            val workspace = FakeWorkspace.create(this@ExtrasActivity, services.engine, services)
            val window = BrowserWindow(this@ExtrasActivity, services, workspace)
            setContentView(window.view)
            when (show) {
                "store" -> workspace.openLink(
                    "https://chromewebstore.google.com/detail/quiet-pages/cjpalhdlnbpafiamejdnhcphjbkeiagm", inBackground = false, isPrivate = false,
                )
                "extensions" -> window.view.postDelayed({ window.show(ShellScreen.Extensions) }, 700)
                "actions" -> window.view.postDelayed({
                    window.show(ShellScreen.PageMenu)
                    window.view.postDelayed({ window.show(ShellScreen.Extensions) }, 700)
                }, 700)
                "onboarding" -> window.view.postDelayed({
                    val step = Onboarding.Step.valueOf(intent.getStringExtra("step") ?: "WELCOME")
                    Onboarding.show(window.view.context, window, Onboarding.Step.entries.filter { it >= step })
                }, 700)
            }
            if (intent.hasExtra("tip")) window.view.postDelayed({ workspace.reload() }, 700)
        }
    }

    /** apksim has no languages of its own per app, so this sets one before the views are made. */
    private fun applyLocale(tag: String) {
        val locales = if (tag.isEmpty()) Resources.getSystem().configuration.locales else LocaleList.forLanguageTags(tag)
        val configuration = Configuration(resources.configuration).apply { setLocales(locales) }
        @Suppress("DEPRECATION")
        for (each in listOf(resources, application.resources)) each.updateConfiguration(configuration, each.displayMetrics)
        window.decorView.layoutDirection = configuration.layoutDirection
    }

    private companion object {
        var services: Services? = null
    }
}
