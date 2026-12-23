package com.levochkaa.openarc.ui.system

import android.content.Context
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.Icon
import androidx.core.graphics.createBitmap
import com.levochkaa.openarc.data.workspace.AppLink
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.settings.AppIcons

/**
 * What holding the app's icon offers: Search, Voice Search and Change App Icon. They are not in the manifest, because
 * Android closes the browser's window before it opens a shortcut from there.
 */
object Shortcuts {
    private class Shortcut(val link: AppLink, val title: Int, val symbol: String)

    private val all = listOf(
        Shortcut(AppLink.SEARCH, R.string.oa_search_2, "magnifyingglass"),
        Shortcut(AppLink.VOICE_SEARCH, R.string.oa_voice_search, "mic.fill"),
        Shortcut(AppLink.APP_ICON, R.string.oa_change_app_icon, "app.badge.fill"),
    )

    /**
     * Call it when a window opens and after the icon changes: a shortcut belongs to one launcher entry, and goes, from
     * the Home Screen too, when that entry is switched off.
     */
    fun publish(context: Context) {
        val manager = context.getSystemService(ShortcutManager::class.java) ?: return
        val entry = AppIcons(context).current?.name ?: return
        try {
            val known = manager.dynamicShortcuts.associateBy { it.id }
            val isCurrent = all.all { shortcut ->
                known[shortcut.link.id]?.let { it.activity == entry && it.shortLabel == context.getString(shortcut.title) } == true
            }
            if (isCurrent) return
            manager.dynamicShortcuts = all.mapIndexed { rank, shortcut ->
                ShortcutInfo.Builder(context, shortcut.link.id)
                    .setActivity(entry)
                    .setShortLabel(context.getString(shortcut.title))
                    .setIcon(icon(context, shortcut.symbol))
                    .setIntent(shortcut.link.intent(context))
                    .setRank(rank)
                    .build()
            }
        } catch (_: IllegalStateException) {
            // The phone is still locked after a restart, or this build's icons are not launcher entries.
        }
    }

    /** The launcher shows the middle 72 of 108 dp. */
    private fun icon(context: Context, symbol: String): Icon {
        val side = context.dp(108)
        val bitmap = createBitmap(side, side)
        val glyph = Symbols.drawable(context, symbol, 32f, SymbolWeight.SEMIBOLD).mutate()
        glyph.setTint(TINT)
        val inset = (side - glyph.intrinsicWidth) / 2
        glyph.setBounds(inset, inset, side - inset, side - inset)
        Canvas(bitmap).run {
            drawColor(Color.WHITE)
            glyph.draw(this)
        }
        return Icon.createWithAdaptiveBitmap(bitmap)
    }

    /** The blue of the logo. */
    private const val TINT = 0xFF3B49D3.toInt()
}
