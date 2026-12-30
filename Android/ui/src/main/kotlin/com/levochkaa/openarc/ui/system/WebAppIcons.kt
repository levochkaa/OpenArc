package com.levochkaa.openarc.ui.system

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.core.content.pm.ShortcutManagerCompat
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The icons of the installed apps, for their own windows: Android gives a shortcut's picture to nobody but the launcher. */
class WebAppIcons(private val context: Context) {
    private val folder = File(context.filesDir, "WebApps")

    private fun file(id: String) = File(folder, "$id.png")

    suspend fun save(id: String, icon: Bitmap?) = withContext(Dispatchers.IO) {
        folder.mkdirs()
        try {
            if (icon == null) file(id).delete() else file(id).outputStream().use { icon.compress(Bitmap.CompressFormat.PNG, 100, it) }
        } catch (_: IOException) {
            // The window goes without.
        }
    }

    fun read(id: String): Bitmap? = file(id).takeIf { ID.matches(id) && it.exists() }?.let { BitmapFactory.decodeFile(it.path) }

    /** Drops those of apps the person took off the Home Screen. A new one is there before the launcher has asked. */
    suspend fun clean() = withContext(Dispatchers.IO) {
        val files = folder.listFiles().orEmpty()
        if (files.isEmpty()) return@withContext
        val kept = try {
            ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_PINNED).mapTo(HashSet()) { it.id }
        } catch (_: IllegalStateException) {
            // The phone is still locked after a restart.
            return@withContext
        }
        val old = System.currentTimeMillis() - TimeUnit.DAYS.toMillis(1)
        for (file in files) if (SHORTCUT + file.nameWithoutExtension !in kept && file.lastModified() < old) file.delete()
    }

    companion object {
        /** Before an app's id in its shortcut's. */
        const val SHORTCUT = "app:"

        /** As the core makes them: a file's name comes from an intent. */
        private val ID = Regex("app-[0-9a-f]{16}")
    }
}
