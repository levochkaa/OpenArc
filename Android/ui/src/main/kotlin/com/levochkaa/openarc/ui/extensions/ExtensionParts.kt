package com.levochkaa.openarc.ui.extensions

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Drawable
import androidx.core.graphics.drawable.toDrawable
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Symbols
import java.net.IDN
import java.net.URI
import java.net.URISyntaxException
import java.util.WeakHashMap
import uniffi.openarc_core.CoreWebExtensionSource
import uniffi.openarc_core.coreWebExtensionStoreItem

internal const val STORE_URL = "https://chromewebstore.google.com/"

/** The extension whose page in the Chrome Web Store [url] is. */
internal fun storeId(url: String?): String? =
    url?.let(::coreWebExtensionStoreItem)?.takeIf { it.source == CoreWebExtensionSource.CHROME_WEB_STORE }?.identifier

/** The host of what the person typed: an address or a bare domain. */
internal fun siteHost(text: String): String? {
    val typed = text.trim().lowercase()
    if (typed.isEmpty()) return null
    val authority = typed.substringAfter("://").substringBefore('/').substringBefore('?').substringBefore('#')
    return try {
        // Extensions match a site by its name on the wire.
        URI("https://" + IDN.toASCII(authority)).host?.trimEnd('.')?.removePrefix("www.")?.takeIf { '.' in it }
    } catch (_: IllegalArgumentException) {
        null
    } catch (_: URISyntaxException) {
        null
    }
}

/** Pictures by the bytes they came in: an engine hands out the same array until something changes. */
private val pictures = WeakHashMap<ByteArray, Bitmap>()

/** The extension's own icon, or a puzzle piece. */
internal fun Context.extensionIcon(data: ByteArray?, size: Float): Drawable {
    val picture = data?.let { bytes ->
        pictures[bytes] ?: BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.also { pictures[bytes] = it }
    }
    return picture?.toDrawable(resources)
        ?: Symbols.drawable(this, "puzzlepiece.extension", size).apply { setTint(Palette.of(this@extensionIcon).secondaryLabel) }
}
