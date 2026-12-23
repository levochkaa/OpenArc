package com.levochkaa.openarc.gallery

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.core.content.edit
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.onboarding.Onboarding
import com.levochkaa.openarc.ui.shell.BrowserWindow
import kotlinx.coroutines.launch

/**
 * The welcome, the tips and extensions in the real window. `--es show extensions|actions|empty|onboarding|store|none`, none at
 * first launch brings the welcome by itself; `--es step TOUR` starts the welcome there, the default browser's step
 * included; `--ei tip 3` makes the third tip the next; `--ez asks true` lets the engine ask as Chromium does;
 * `--es error TEXT` fails the install.
 */
class ExtrasActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val services = services ?: fakeServices(this).also { services = it }
        val show = intent.getStringExtra("show") ?: "none"
        val preferences = services.settings.preferences
        services.settings.autoOpenKeyboard.value = false
        val extensions = services.engine.extensions as FakeExtensions
        extensions.asksItself = intent.getBooleanExtra("asks", false)
        if (show == "empty") extensions.installed.value = emptyList()
        extensions.nextError = intent.getStringExtra("error")
        preferences.edit {
            putBoolean("browser.mobile.onboardingDone", show != "none" || intent.hasExtra("tip"))
            putInt("BrowserMobileTips.shown", intent.getIntExtra("tip", 99) - 1)
        }
        lifecycleScope.launch {
            val workspace = FakeWorkspace.create(this@ExtrasActivity, services.engine, services)
            val window = BrowserWindow(this@ExtrasActivity, services, workspace, fakeFolds()).also { cutOut(it.view) }
            setContentView(window.view)
            when (show) {
                "store" -> workspace.openLink(
                    "https://chromewebstore.google.com/detail/quiet-pages/cjpalhdlnbpafiamejdnhcphjbkeiagm", inBackground = false, isPrivate = false,
                )
                "extensions" -> window.view.postDelayed({ window.show(ShellScreen.Extensions) }, 700)
                "actions", "empty" -> window.view.postDelayed({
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

    private companion object {
        var services: Services? = null
    }
}
