package com.levochkaa.openarc.ui.extensions

import android.graphics.Color
import android.view.View
import androidx.activity.ComponentActivity
import androidx.core.view.isVisible
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.engine.EngineExtensionAction
import com.levochkaa.openarc.engine.EngineExtensionPopup
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/** A browser window's part in extensions: Add to OpenArc on a store page, the actions, their popups and the daily update. */
internal class WindowExtensions(
    private val activity: ComponentActivity,
    private val shell: Shell,
    /** What the actions and their popups stand over in a wide window. */
    private val anchor: View,
    /** The tab whose page is in front, with nothing over it. */
    private val page: () -> Tab?,
) {
    private val extensions: EngineExtensions? get() = shell.workspace.extensions
    private val installer = extensions?.let { ExtensionInstaller(activity, it) }
    private var storeId: String? = null

    /** The page an extension's popup stands over, and what closes it: with another page in front it has nothing to show. */
    private var popup: Pair<String, () -> Unit>? = null

    /** Stands over the bar's middle; the window moves it with the bar. */
    val storeButton: View = activity.row {
        minimumHeight = dp(48)
        padding(dp(18), dp(12))
        themed { background = rounded(it.blue, dp(24f)) }
        elevation = dp(6f)
        addView(context.symbol("puzzlepiece.extension.fill", 17f, SymbolWeight.SEMIBOLD) { Color.WHITE }, linear(WRAP, WRAP).apply { marginEnd = dp(8) })
        addView(context.text(TextStyle.HEADLINE) { Color.WHITE }.apply { themed { text = context.getString(R.string.oa_add_to_openarc) } }, linear(WRAP, WRAP))
        asButton()
        setOnClickListener { storeId?.let { id -> installer?.install(id) } }
        PressFeedback(this, 0.96f)
        isVisible = false
    }

    init {
        extensions?.let { extensions ->
            installer?.onChange = ::update
            // Not at once: the window is still being made.
            activity.lifecycleScope.launch(Dispatchers.Main) {
                extensions.installed.collect {
                    update()
                    checkForUpdates(extensions)
                }
            }
            activity.lifecycle.addObserver(LifecycleEventObserver { _, event ->
                if (event == Lifecycle.Event.ON_START) checkForUpdates(extensions)
            })
        }
    }

    private fun checkForUpdates(extensions: EngineExtensions) {
        val updates = ExtensionUpdates(shell.services.settings.preferences)
        if (extensions.installed.value.isNotEmpty() && updates.isDue) updates.check(extensions)
    }

    /** The page, its address or what stands over it changed. */
    fun update() {
        val extensions = extensions ?: return
        popup?.let { (pageId, close) -> if (pageId != shell.workspace.state.value.selectedTab?.pageId) close() }
        val id = storeId(page()?.url)
        storeId = id
        storeButton.isVisible = id != null && installer?.isBusy == false && extensions.installed.value.none { it.id == id }
    }

    /** The bar takes [height] pixels at the window's bottom now. */
    fun place(height: Int) {
        storeButton.translationY = -(height + activity.dp(16f))
    }

    fun showSettings() {
        extensions?.let { Sheet.show(activity, ExtensionsScreen(activity, shell, it)) }
    }

    fun showActions() {
        val extensions = extensions ?: return
        val pageId = shell.workspace.state.value.selectedTab?.pageId
        var close: (() -> Unit) -> Unit = {}
        val screen = ExtensionActionsScreen(
            activity, extensions, pageId,
            onPick = { action -> close { perform(action, pageId) } },
            onManage = { close(::showSettings) },
        )
        close = present(screen, width = 340, height = 380, isFixed = true)
    }

    private fun perform(action: EngineExtensionAction, pageId: String?) {
        extensions?.perform(action.extensionId, pageId ?: return) { popup -> show(popup, action.title, pageId) }
    }

    private fun show(popup: EngineExtensionPopup, title: String, pageId: String) {
        val close = present(ExtensionPopupScreen(activity, popup, title), width = 360, height = 520, isFixed = false) {
            this.popup = null
            popup.close()
        }
        popup.onClosed = { close {} }
        this.popup = pageId to { close {} }
    }

    /** A sheet, or a popover over the bar's button in a wide window. What it returns closes it. */
    private fun present(
        screen: Screen, width: Int, height: Int, isFixed: Boolean, onDismiss: () -> Unit = {},
    ): (() -> Unit) -> Unit {
        val window = anchor.context.window
        // A phone on its side is wide and too low for a card over the bar.
        if (!window.isWide || window.height < activity.dp(480)) {
            val sheet = Sheet.show(activity, screen, detent = { 0.55f }, onDismiss = onDismiss)
            return { onEnd -> sheet.dismiss(onEnd) }
        }
        val popover = Popover(activity, anchor, screen.title, screen.view, width, height, isFixed, onDismiss).show()
        return popover::dismiss
    }
}
