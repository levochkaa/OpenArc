package com.levochkaa.openarc.engine.webview

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.net.Uri
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.annotation.AnyThread
import androidx.core.graphics.createBitmap
import com.levochkaa.openarc.engine.EngineExtension
import com.levochkaa.openarc.engine.EngineExtensionAction
import com.levochkaa.openarc.engine.EngineExtensionPopup
import com.levochkaa.openarc.engine.EngineExtensionPrompt
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.ExtensionSites
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/** Made-up extensions, for the screens that show them. They do nothing to pages. */
internal class FakeExtensions(private val context: Context) : EngineExtensions {
    override val installed = MutableStateFlow(
        listOf(
            EngineExtension(
                id = "fakenotesfakenotesfakenotesfaken", name = "Page Notes", version = "2.4.1",
                description = "Keeps a note for each page you visit.", isEnabled = true, isAllowedInPrivate = false,
                permissions = listOf("Read and change all your data on all websites", "Display notifications"),
                icon = icon("N", 0xFF3E7BFA.toInt()), hasOptions = true,
                sites = ExtensionSites(isLimited = false, hosts = emptyList()),
                areUserScriptsAllowed = false,
            ),
            EngineExtension(
                id = "fakerulerfakerulerfakerulerfaker", name = "Ruler", version = "0.9",
                description = "Measures what is on the page.", isEnabled = false, isAllowedInPrivate = false,
                permissions = emptyList(), icon = icon("R", 0xFFE8590C.toInt()), hasOptions = false,
            ),
        ),
    )

    override fun install(
        storeId: String,
        confirm: (EngineExtensionPrompt, (Boolean) -> Unit) -> Unit,
        completion: (Result<Unit>) -> Unit,
    ) {
        val name = "Extension ${storeId.take(6)}"
        val icon = icon("E", 0xFF2B8A3E.toInt())
        val permissions = listOf("Read your browsing history")
        confirm(EngineExtensionPrompt(name, icon, permissions)) { isAllowed ->
            if (!isAllowed) return@confirm completion(Result.failure(IllegalStateException("Cancelled")))
            add(EngineExtension(storeId, name, "1.0", "Made up from the store's id.", true, false, permissions, icon, false))
            completion(Result.success(Unit))
        }
    }

    override fun install(context: Context, file: Uri, completion: (Result<Unit>) -> Unit) {
        val name = file.lastPathSegment.orEmpty().substringAfterLast('/')
        add(EngineExtension(name, name, "1.0", "Made up from a file.", true, false, emptyList(), null, false))
        completion(Result.success(Unit))
    }

    private fun add(extension: EngineExtension) =
        installed.update { all -> all.filter { it.id != extension.id } + extension }

    override fun uninstall(id: String) = installed.update { all -> all.filter { it.id != id } }

    override fun setEnabled(id: String, isEnabled: Boolean) = change(id) { copy(isEnabled = isEnabled) }

    override fun setAllowedInPrivate(id: String, isAllowed: Boolean) = change(id) { copy(isAllowedInPrivate = isAllowed) }

    override fun setUserScriptsAllowed(id: String, isAllowed: Boolean) = change(id) { copy(areUserScriptsAllowed = isAllowed) }

    override fun setSitesLimited(id: String, isLimited: Boolean) =
        change(id) { copy(sites = ExtensionSites(isLimited, emptyList())) }

    override fun setSiteAllowed(id: String, host: String, isAllowed: Boolean) = change(id) {
        val hosts = sites?.hosts.orEmpty() - host
        copy(sites = ExtensionSites(isLimited = true, hosts = if (isAllowed) hosts + host else hosts))
    }

    private fun change(id: String, change: EngineExtension.() -> EngineExtension) =
        installed.update { all -> all.map { if (it.id == id) it.change() else it } }

    override fun checkForUpdates(completion: (updated: Int) -> Unit) = completion(0)

    override val actionsRevision = MutableStateFlow(0)

    override fun actions(pageId: String) = installed.value.filter { it.isEnabled }.map {
        val hasNotes = it.hasOptions
        EngineExtensionAction(it.id, it.name, it.icon, if (hasNotes) "3" else null, if (hasNotes) Color.RED else null, true)
    }

    override fun perform(extensionId: String, pageId: String, showPopup: (EngineExtensionPopup) -> Unit) {
        val extension = installed.value.firstOrNull { it.id == extensionId } ?: return
        // Only the one with options has a popup; the others act on the page at once.
        if (extension.hasOptions) showPopup(Popup(context, extension.name))
    }

    override fun optionsUrl(id: String): String? =
        if (installed.value.any { it.id == id && it.hasOptions }) "about:blank#$id" else null

    @SuppressLint("SetTextI18n")
    private class Popup(context: Context, name: String) : EngineExtensionPopup {
        override var onClosed: (() -> Unit)? = null

        override val view: View = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.WHITE)
            val padding = (16 * resources.displayMetrics.density).toInt()
            setPadding(padding, padding, padding, padding)
            minimumWidth = (280 * resources.displayMetrics.density).toInt()
            addView(TextView(context).apply { text = name; textSize = 20f; setTextColor(Color.BLACK) })
            val note = TextView(context).apply { text = "A note"; setTextColor(Color.DKGRAY) }
            addView(note)
            addView(Button(context).apply { text = "Grow"; setOnClickListener { note.append("\nAnother line") } })
            addView(Button(context).apply { text = "Close"; setOnClickListener { close() } })
        }

        override fun close() {
            onClosed?.invoke()
            onClosed = null
        }
    }

    /** Small enough to pack on the main thread. */
    @AnyThread
    @SuppressLint("ThreadConstraint", "WrongThread")
    private fun icon(letter: String, color: Int): ByteArray {
        val bitmap = createBitmap(96, 96)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.color = color
        Canvas(bitmap).run {
            drawRoundRect(4f, 4f, 92f, 92f, 20f, 20f, paint)
            paint.color = Color.WHITE
            paint.textSize = 60f
            paint.textAlign = Paint.Align.CENTER
            drawText(letter, 48f, 69f, paint)
        }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }
}
