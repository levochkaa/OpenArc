package com.levochkaa.openarc.gallery

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.graphics.createBitmap
import com.levochkaa.openarc.engine.EngineExtension
import com.levochkaa.openarc.engine.EngineExtensionAction
import com.levochkaa.openarc.engine.EngineExtensionPopup
import com.levochkaa.openarc.engine.EngineExtensionPrompt
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.ExtensionSites
import java.io.ByteArrayOutputStream
import java.io.IOException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/** Made-up extensions in every state a screen shows. A download takes [delay] ms. */
class FakeExtensions(private val context: Context) : EngineExtensions {
    private val handler = Handler(Looper.getMainLooper())

    /** The engine asks by itself, as Chromium does, and never calls `confirm`. */
    var asksItself = false

    /** The next install fails with this text. */
    var nextError: String? = null
    var delay = 1500L

    override val installed = MutableStateFlow(
        listOf(
            EngineExtension(
                "notes", "Page Notes", "2.4.1", "Keeps a note for each page you visit.", isEnabled = true, isAllowedInPrivate = false,
                permissions = listOf("Read and change all your data on all websites", "Display notifications"),
                icon = icon("N", 0xFF3E7BFA.toInt()), hasOptions = true, sites = ExtensionSites(isLimited = false, hosts = emptyList()),
                areUserScriptsAllowed = false,
            ),
            EngineExtension(
                "ruler", "Ruler", "0.9", "Measures what is on the page.", isEnabled = false, isAllowedInPrivate = false,
                permissions = emptyList(), icon = icon("R", 0xFFE8590C.toInt()), hasOptions = false,
            ),
            EngineExtension(
                "colors", "Colors and Contrast for Every Website You Read", "12.0.3318", "", isEnabled = true, isAllowedInPrivate = true,
                permissions = emptyList(), icon = null, hasOptions = false, sites = ExtensionSites(isLimited = true, hosts = listOf("wikipedia.org")),
            ),
            EngineExtension(
                "broken", "Broken", "1.0", "Never loads.", isEnabled = false, isAllowedInPrivate = false, permissions = emptyList(),
                icon = icon("B", 0xFF868E96.toInt()), hasOptions = false, error = "Manifest is not valid JSON. Line: 3, column: 1.",
            ),
        ),
    )

    override fun install(
        storeId: String, confirm: (EngineExtensionPrompt, (Boolean) -> Unit) -> Unit, completion: (Result<Unit>) -> Unit,
    ) {
        val permissions = listOf(
            "Block content on any page", "Read and change all your data on all websites", "Read your browsing history", "Change your privacy-related settings",
        )
        val icon = icon("U", 0xFF9C36B5.toInt())
        val add = {
            add(EngineExtension(storeId, "Quiet Pages", "1.62.0", "Fewer distractions.", true, false, permissions, icon, false))
            completion(Result.success(Unit))
        }
        handler.postDelayed({
            val error = nextError
            nextError = null
            when {
                error != null -> completion(Result.failure(IOException(error)))
                asksItself -> add()
                else -> confirm(EngineExtensionPrompt("Quiet Pages", icon, permissions)) { isAllowed ->
                    if (isAllowed) add() else completion(Result.failure(IOException("")))
                }
            }
        }, delay)
    }

    override fun install(context: Context, file: Uri, completion: (Result<Unit>) -> Unit) =
        completion(Result.failure(IOException("The archive has no manifest.json")))

    private fun add(extension: EngineExtension) = installed.update { all -> all.filter { it.id != extension.id } + extension }

    override fun uninstall(id: String) = installed.update { all -> all.filter { it.id != id } }

    override fun setEnabled(id: String, isEnabled: Boolean) = change(id) { copy(isEnabled = isEnabled) }

    override fun setAllowedInPrivate(id: String, isAllowed: Boolean) = change(id) { copy(isAllowedInPrivate = isAllowed) }

    override fun setUserScriptsAllowed(id: String, isAllowed: Boolean) = change(id) { copy(areUserScriptsAllowed = isAllowed) }

    override fun setSitesLimited(id: String, isLimited: Boolean) = change(id) { copy(sites = ExtensionSites(isLimited, emptyList())) }

    override fun setSiteAllowed(id: String, host: String, isAllowed: Boolean) = change(id) {
        val hosts = sites?.hosts.orEmpty() - host
        copy(sites = ExtensionSites(isLimited = true, hosts = if (isAllowed) hosts + host else hosts))
    }

    private fun change(id: String, change: EngineExtension.() -> EngineExtension) =
        installed.update { all -> all.map { if (it.id == id) it.change() else it } }

    /** How often anyone looked for updates. */
    var checks = 0
        private set

    override fun checkForUpdates(completion: (updated: Int) -> Unit) {
        checks++
        handler.postDelayed({ completion(if (checks % 2 == 0) 2 else 0) }, delay)
    }

    override val actionsRevision = MutableStateFlow(0)

    override fun actions(pageId: String) = installed.value.filter { it.isEnabled }.map {
        EngineExtensionAction(it.id, it.name, it.icon, "3".takeIf { _ -> it.hasOptions }, null, isEnabled = it.id != "colors")
    }

    override fun perform(extensionId: String, pageId: String, showPopup: (EngineExtensionPopup) -> Unit) {
        if (extensionId == "notes") showPopup(Popup(context))
    }

    override fun optionsUrl(id: String): String? = "chrome-extension://$id/options.html".takeIf { installed.value.any { it.id == id && it.hasOptions } }

    /** Asks for its size through its layout parameters, as Chromium's does. */
    @SuppressLint("SetTextI18n")
    private class Popup(context: Context) : EngineExtensionPopup {
        override var onClosed: (() -> Unit)? = null
        private var lines = 1

        override val view: View = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.WHITE)
            val density = resources.displayMetrics.density
            val padding = (16 * density).toInt()
            setPadding(padding, padding, padding, padding)
            addView(TextView(context).apply { text = "Page Notes"; textSize = 20f; setTextColor(Color.BLACK) })
            val note = TextView(context).apply { text = "A note"; setTextColor(Color.DKGRAY) }
            addView(note)
            addView(Button(context).apply {
                text = "Grow"
                setOnClickListener {
                    note.append("\nAnother line")
                    size(++lines, density)
                }
            })
            addView(Button(context).apply { text = "Close"; setOnClickListener { close() } })
        }

        init {
            view.post { size(lines, view.resources.displayMetrics.density) }
        }

        private fun size(lines: Int, density: Float) {
            view.layoutParams = view.layoutParams?.apply {
                width = (320 * density).toInt()
                height = ((190 + 60 * lines) * density).toInt()
            }
        }

        override fun close() {
            onClosed.also { onClosed = null }?.invoke()
        }
    }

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
