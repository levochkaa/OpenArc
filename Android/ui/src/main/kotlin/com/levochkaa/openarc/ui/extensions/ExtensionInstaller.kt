package com.levochkaa.openarc.ui.extensions

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import android.view.Gravity
import android.view.View
import android.widget.ImageView
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.edit
import com.levochkaa.openarc.engine.EngineExtensionPrompt
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.ui.kit.centered
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.text
import uniffi.openarc_core.coreWebExtensionUpdateInterval
import uniffi.openarc_core.coreWebExtensionUpdateIsDue

/**
 * Installs one extension at a time and shows the way there: the download with its Cancel, the question about what the
 * extension can do, and what went wrong. Chromium asks that question in a dialog of its own and never calls `confirm`.
 */
internal class ExtensionInstaller(private val context: Context, private val extensions: EngineExtensions) {
    private class Run {
        var isOver = false
    }

    private var run: Run? = null
        set(value) {
            field = value
            onChange()
        }

    val isBusy: Boolean get() = run != null

    var onChange: () -> Unit = {}

    fun install(storeId: String) {
        val run = begin() ?: return
        val isNew = extensions.installed.value.none { it.id == storeId }
        val progress = Alert(
            context, context.getString(R.string.oa_downloading_extension),
            actions = listOf(AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL) { end(run) }),
        ).show()
        extensions.install(
            storeId,
            confirm = { prompt, answer ->
                if (run.isOver) {
                    answer(false)
                } else {
                    progress.dismiss()
                    ExtensionPromptScreen.show(context, prompt) { isAllowed ->
                        if (!isAllowed) end(run)
                        answer(isAllowed)
                    }
                }
            },
        ) { result ->
            when {
                !run.isOver -> {
                    progress.dismiss()
                    finish(run, result)
                }
                // The engine cannot stop midway, so what came after Cancel goes again.
                result.isSuccess && isNew -> extensions.uninstall(storeId)
            }
        }
    }

    fun install(file: Uri) {
        val run = begin() ?: return
        extensions.install(context, file) { finish(run, it) }
    }

    /** A .crx or a .zip out of the system's file picker, which knows neither as a type everywhere. */
    fun pickFile() {
        if (isBusy) return
        var launcher: ActivityResultLauncher<Array<String>>? = null
        launcher = context.activity.activityResultRegistry.register("extensionFile", ActivityResultContracts.OpenDocument()) { file ->
            launcher?.unregister()
            file?.let(::install)
        }
        try {
            launcher.launch(arrayOf("*/*"))
        } catch (_: ActivityNotFoundException) {
            launcher.unregister()
            showProblem(context.getString(R.string.oa_no_app_on_this_device_can_open_the_file))
        }
    }

    private fun begin(): Run? = if (isBusy) null else Run().also { run = it }

    private fun end(ended: Run) {
        ended.isOver = true
        if (run === ended) run = null
    }

    private fun finish(run: Run, result: Result<Unit>) {
        end(run)
        // An engine that asked by itself gives no reason when the person said no.
        result.exceptionOrNull()?.message?.ifBlank { null }?.let(::showProblem)
    }

    private fun showProblem(reason: String) {
        Alert(
            context, context.getString(R.string.oa_extension_not_added), reason,
            actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
        ).show()
    }
}

/** What an extension can do, before it is added. Leaving the sheet any other way than with Add means no. */
private class ExtensionPromptScreen(context: Context, private val prompt: EngineExtensionPrompt) : ListScreen(context) {
    private var isAllowed = false

    override val title get() = context.getString(R.string.oa_add_extension)

    override val actions get() = listOf(
        BarAction(context.getString(R.string.oa_add), "checkmark", isProminent = true) {
            isAllowed = true
            dismiss()
        },
    )

    override fun ListBuilder.build() {
        section("header") { add(ListRow.Custom("header", isPlain = true, make = ::header)) }
        section("permissions", context.getString(R.string.oa_it_can)) {
            for (line in prompt.permissions) add(ListRow.Item(line, line, symbol = "checkmark.shield"))
            if (prompt.permissions.isEmpty()) {
                val text = context.getString(R.string.oa_run_without_access_to_your_data)
                add(ListRow.Item(text, text, symbol = "checkmark.shield"))
            }
        }
    }

    private fun header(context: Context): View = context.column {
        gravity = Gravity.CENTER_HORIZONTAL
        padding(dp(16), dp(8))
        addView(ImageView(context).apply {
            scaleType = ImageView.ScaleType.FIT_CENTER
            setImageDrawable(context.extensionIcon(prompt.icon, 52f))
        }, linear(dp(64), dp(64)))
        addView(context.text(TextStyle.TITLE2, prompt.name).centered(), linear().apply { topMargin = dp(12) })
        addView(context.text(TextStyle.SUBHEADLINE, context.getString(R.string.oa_chrome_web_store)) { it.secondaryLabel }.apply {
            gravity = Gravity.CENTER
        }, linear().apply { topMargin = dp(4) })
    }

    companion object {
        fun show(context: Context, prompt: EngineExtensionPrompt, answer: (Boolean) -> Unit) {
            val screen = ExtensionPromptScreen(context, prompt)
            Sheet.show(context, screen, detent = { 0.6f }) { answer(screen.isAllowed) }
        }
    }
}

/** Looks for newer versions, by itself about once a day. The engine keeps an extension's data and choices through one. */
internal class ExtensionUpdates(private val preferences: SharedPreferences) {
    val isDue: Boolean
        get() {
            val last = preferences.getLong(LAST_CHECK, 0).takeIf { it > 0 }?.let { it / 1000.0 }
            return coreWebExtensionUpdateIsDue(last, System.currentTimeMillis() / 1000.0, coreWebExtensionUpdateInterval())
        }

    fun check(extensions: EngineExtensions, completion: (updated: Int) -> Unit = {}) {
        preferences.edit { putLong(LAST_CHECK, System.currentTimeMillis()) }
        extensions.checkForUpdates(completion)
    }

    private companion object {
        const val LAST_CHECK = "browser.extensions.lastUpdateCheck"
    }
}
