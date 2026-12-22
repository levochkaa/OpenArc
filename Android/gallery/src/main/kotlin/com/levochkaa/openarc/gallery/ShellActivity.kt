package com.levochkaa.openarc.gallery

import android.graphics.Color
import android.graphics.Rect
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import androidx.window.layout.FoldingFeature
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.shell.BrowserWindow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch

/**
 * The browser window over painted pages. `--es url https://…` opens an address, one with `fail` in it as an error;
 * `--ez blank true` a new tab, `--ez private true` a private one; `--es show search|menu|find|tabs|toast|download|settings` goes on;
 * `--es fold book|table` stands the device half open.
 */
class ShellActivity : ComponentActivity() {
    private var window: BrowserWindow? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The first frame waits for the tabs, as nothing but the backdrop would show.
        super.getWindow().setBackgroundDrawable(null)
        super.getWindow().decorView.setBackgroundColor(Color.BLACK)
        val services = services ?: fakeServices(this).also { services = it }
        // A page to look at, and no search over it.
        services.settings.autoOpenKeyboard.value = intent.getStringExtra("url") == null
        lifecycleScope.launch {
            val workspace = FakeWorkspace.create(this@ShellActivity, services.engine, services)
            val window = when (val fold = intent.getStringExtra("fold")) {
                null -> BrowserWindow(this@ShellActivity, services, workspace)
                else -> BrowserWindow(this@ShellActivity, services, workspace, flowOf(Fold(isBook = fold == "book")))
            }
            this@ShellActivity.window = window
            val isPrivate = intent.getBooleanExtra("private", false)
            val url = intent.getStringExtra("url")
            when {
                url != null -> workspace.openLink(url, inBackground = false, isPrivate)
                isPrivate -> workspace.newPrivateTab()
                intent.getBooleanExtra("blank", false) -> workspace.newTab()
            }
            setContentView(window.view)
            intent.getStringExtra("show")?.let { window.view.postDelayed({ show(window, it) }, 700) }
        }
    }

    private fun show(window: BrowserWindow, name: String) = when (name) {
        "search" -> window.show(ShellScreen.Search())
        "menu" -> window.show(ShellScreen.PageMenu)
        "find" -> window.show(ShellScreen.Find)
        "tabs" -> window.show(ShellScreen.Tabs)
        "download" -> window.services.downloads.start("https://example.com/a-long-name-of-a-file-to-save-for-later.zip")
        "settings" -> window.show(ShellScreen.Settings)
        else -> window.toast("Tab Closed", "xmark", ToastAction("Undo") {})
    }

    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean =
        window?.onShortcut(keyCode) == true || super.onKeyShortcut(keyCode, event)

    /** The middle of the window, as nothing here has a hinge. */
    private inner class Fold(isBook: Boolean) : FoldingFeature {
        override val orientation = if (isBook) FoldingFeature.Orientation.VERTICAL else FoldingFeature.Orientation.HORIZONTAL
        override val isSeparating = true
        override val occlusionType = FoldingFeature.OcclusionType.NONE
        override val state = FoldingFeature.State.HALF_OPENED
        override val bounds = resources.displayMetrics.run {
            if (isBook) Rect(widthPixels / 2, 0, widthPixels / 2, heightPixels) else Rect(0, heightPixels / 2, widthPixels, heightPixels / 2)
        }
    }

    private companion object {
        var services: Services? = null
    }
}
