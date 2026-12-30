package com.levochkaa.openarc.ui.system

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import androidx.activity.ComponentActivity
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.createBitmap
import androidx.core.graphics.drawable.IconCompat
import androidx.core.graphics.get
import androidx.core.net.toUri
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.webapp.WebApp
import com.levochkaa.openarc.data.webapp.WebAppOffer
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.search.PageCommands
import kotlin.math.max
import kotlinx.coroutines.launch

/**
 * Puts a page on the Home Screen. A site whose manifest asks for a window of its own opens in one
 * ([WebApp]); any other page opens in a tab.
 */
class HomeScreen internal constructor(private val activity: ComponentActivity, private val services: Services) {
    internal fun add(engine: PageEngine, page: Tab) {
        engine.webApp(page.pageId) { payload ->
            activity.lifecycleScope.launch {
                val offer = WebAppOffer.from(payload, page.url, page.title)
                if (offer == null) pinPage(page) else pinApp(offer, page)
            }
        }
    }

    private fun pinPage(page: Tab) = pin(
        id = "page:${page.url}",
        title = page.title.ifBlank { PageCommands.displayAddress(page.url) },
        icon = HomeIcon.page(activity, services.favicons.icon(page.url)),
        intent = Intent(Intent.ACTION_VIEW, page.url.toUri()).setPackage(activity.packageName),
    )

    private suspend fun pinApp(offer: WebAppOffer, page: Tab) {
        val app = offer.app
        val picture = offer.iconUrl?.let { services.favicons.picture(it, activity.dp(108)) }
        // The app's window shows it while it opens, and the list of recent apps beside its name.
        WebAppIcons(activity).save(app.id, picture ?: services.favicons.icon(page.url))
        val icon = picture?.let { HomeIcon.app(activity, it) } ?: HomeIcon.page(activity, services.favicons.icon(page.url))
        pin(WebAppIcons.SHORTCUT + app.id, app.name, icon, app.intent(activity))
    }

    private fun pin(id: String, title: String, icon: Bitmap, intent: Intent) {
        val shortcut = ShortcutInfoCompat.Builder(activity, id)
            .setShortLabel(title)
            .setIcon(IconCompat.createWithAdaptiveBitmap(icon))
            .setIntent(intent)
            .build()
        // One that is there already follows the site's new name and icon.
        ShortcutManagerCompat.updateShortcuts(activity, listOf(shortcut))
        ShortcutManagerCompat.requestPinShortcut(activity, shortcut, null)
    }

    companion object {
        /** The app on the Home Screen that [url] is a page of; of two, the one with the narrower scope. */
        fun app(context: Context, url: String): WebApp? = apps(context).filter { it.contains(url) }.maxByOrNull { it.scopeUrl.length }

        /** The launcher's shortcuts are the only list of them. */
        private fun apps(context: Context): List<WebApp> = try {
            ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_PINNED)
                .filter { it.id.startsWith(WebAppIcons.SHORTCUT) }.mapNotNull { WebApp.from(it.intent) }
        } catch (_: IllegalStateException) {
            // The phone is still locked after a restart.
            emptyList()
        }
    }
}

/** Draws on the launcher's 108 dp square, whose outer sixth the launcher cuts. */
internal object HomeIcon {
    /** A site's small icon, or a globe, in the middle. */
    fun page(context: Context, icon: Bitmap?): Bitmap = square(context, Color.WHITE) { canvas, side ->
        if (icon != null) return@square canvas.drawIn(icon, side, 0.38f)
        val from = (side * 0.31f).toInt()
        Symbols.drawable(context, "globe", 44f, SymbolWeight.REGULAR).mutate().apply {
            setTint(0xFF3C3C43.toInt())
            setBounds(from, from, side - from, side - from)
            draw(canvas)
        }
    }

    /**
     * An app's own icon. One that fills its square keeps all but its margin, 84 dp large, and its color goes on around it;
     * one with a shape of its own stands on white.
     */
    fun app(context: Context, icon: Bitmap): Bitmap {
        val edge = edgeColor(icon)
        return square(context, edge ?: Color.WHITE) { canvas, side -> canvas.drawIn(icon, side, if (edge == null) 0.48f else 0.78f) }
    }

    /** The color at the corners; null when one of them shows what is behind. */
    internal fun edgeColor(icon: Bitmap): Int? {
        val x = max(icon.width / 50, 0)
        val y = max(icon.height / 50, 0)
        val corners = listOf(icon[x, y], icon[icon.width - 1 - x, y], icon[x, icon.height - 1 - y], icon[icon.width - 1 - x, icon.height - 1 - y])
        return corners.first().takeIf { corners.all { Color.alpha(it) == 255 } }
    }

    private fun square(context: Context, color: Int, draw: (Canvas, Int) -> Unit): Bitmap {
        val side = context.dp(108)
        return createBitmap(side, side).also { Canvas(it).apply { drawColor(color) }.let { canvas -> draw(canvas, side) } }
    }

    /** In the middle, its longer edge [share] of the square's. */
    private fun Canvas.drawIn(icon: Bitmap, side: Int, share: Float) {
        val scale = side * share / max(icon.width, icon.height)
        val x = icon.width * scale / 2
        val y = icon.height * scale / 2
        val middle = side / 2f
        val area = RectF(middle - x, middle - y, middle + x, middle + y)
        drawBitmap(icon, null, area, Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG))
    }
}
