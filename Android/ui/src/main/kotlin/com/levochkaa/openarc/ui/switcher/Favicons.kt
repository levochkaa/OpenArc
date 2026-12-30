package com.levochkaa.openarc.ui.switcher

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.net.Uri
import android.util.LruCache
import com.levochkaa.openarc.data.WorkspaceState
import com.levochkaa.openarc.engine.PageEngine
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.util.concurrent.TimeUnit
import kotlin.math.max
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import uniffi.openarc_core.coreFaviconIsBlank
import uniffi.openarc_core.coreFaviconIsTooDark
import uniffi.openarc_core.coreFaviconRankedUrls

/** Site icons for the browser's own screens, kept per host in memory and in the cache folder. Main thread only. */
class Favicons(
    context: Context,
    private val client: OkHttpClient = OkHttpClient.Builder().callTimeout(15, TimeUnit.SECONDS).build(),
    private val scope: CoroutineScope = MainScope(),
    private val io: CoroutineDispatcher = Dispatchers.IO.limitedParallelism(4),
) {
    private class Icon(val plain: Bitmap, val onDark: Bitmap)

    private val folder = File(context.cacheDir, "Favicons")
    private val icons = LruCache<String, Icon>(256)
    private val loading = HashSet<String>()

    /** Raised by [clear], so what was on its way does not come back. */
    @Volatile private var round = 0

    /** Hosts with no icon on disk. */
    private val missing = HashSet<String>()

    /** What to do when the disk turns out to have no icon of a host. */
    private val afterMiss = HashMap<String, () -> Unit>()

    /** Hosts whose page listed its icons and none worked. */
    private val attempted = HashSet<String>()

    /** Hosts where only the guessed `/favicon.ico` was tried; a loaded page may still list a better one. */
    private val guessed = HashSet<String>()
    private val changed = MutableSharedFlow<String>(extraBufferCapacity = 64, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** The host whose icon came. */
    val changes: SharedFlow<String> = changed.asSharedFlow()

    /** The icon in memory. Without one it is read from disk, and [changes] tells when it is here. */
    fun icon(url: String?): Bitmap? = host(url)?.let(::find)?.plain

    /** The icon for a dark background: a mark too dark to see there sits on a light plate. */
    fun iconOnDark(url: String?): Bitmap? = host(url)?.let(::find)?.onDark

    /**
     * Asks for the icons the window's tabs lack. The selected page lists its own once it has loaded; the other tabs,
     * which may have no page yet, get the site's `/favicon.ico`. A private tab's site is never asked for one.
     */
    fun request(state: WorkspaceState, engine: PageEngine) {
        for (tab in state.tabs) {
            val fromPage = tab.id == state.selectedTabId
            if (tab.isPrivate || fromPage && (tab.page.isLoading || tab.page.progress < 1)) continue
            val host = host(tab.url) ?: continue
            if (find(host) != null || host in attempted || !fromPage && host in guessed) continue
            val load = { urls: List<String> -> load(host, urls.ifEmpty { coreFaviconRankedUrls(emptyList(), tab.url) }, fromPage) }
            val ask = {
                if (loading.add(host)) {
                    if (fromPage) engine.iconUrls(tab.pageId, load) else load(emptyList())
                }
            }
            if (host in missing) ask() else afterMiss[host] = ask
        }
    }

    /** With the browsing history: the hosts are its trace. Open tabs ask for theirs again. */
    fun clear() {
        round++
        icons.evictAll()
        for (hosts in listOf(missing, attempted, guessed, loading)) hosts.clear()
        afterMiss.clear()
        scope.launch(io) { folder.deleteRecursively() }
    }

    private fun find(host: String): Icon? {
        icons[host]?.let { return it }
        if (host !in missing && loading.add(host)) {
            val round = round
            scope.launch {
                val icon = withContext(io) { decode(file(host).takeIf(File::exists)?.readBytes()) }
                if (round != this@Favicons.round) return@launch
                loading -= host
                val ask = afterMiss.remove(host)
                if (icon == null) {
                    missing += host
                    ask?.invoke()
                } else {
                    icons.put(host, icon)
                    changed.tryEmit(host)
                }
            }
        }
        return null
    }

    /** The picture at [url], [side] to twice [side] pixels large unless it is smaller. Nothing here keeps it. */
    suspend fun picture(url: String, side: Int): Bitmap? = withContext(io) {
        val data = download(url) ?: return@withContext null
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, options)
        options.inJustDecodeBounds = false
        options.inSampleSize = Integer.highestOneBit(max(1, max(options.outWidth, options.outHeight) / side))
        BitmapFactory.decodeByteArray(data, 0, data.size, options)
    }

    /** Tries [urls] in order and keeps the first picture that decodes. */
    private fun load(host: String, urls: List<String>, fromPage: Boolean) {
        val round = round
        scope.launch {
            val icon = withContext(io) {
                urls.firstNotNullOfOrNull { decode(download(it)) }?.also { if (round == this@Favicons.round) save(host, it.plain) }
            }
            if (round != this@Favicons.round) return@launch
            loading -= host
            (if (fromPage) attempted else guessed) += host
            if (icon == null) return@launch
            missing -= host
            icons.put(host, icon)
            changed.tryEmit(host)
        }
    }

    private fun download(url: String): ByteArray? = try {
        client.newCall(Request.Builder().url(url).header("User-Agent", USER_AGENT).build()).execute().use { response ->
            val source = response.body.source()
            // Longer than any icon: a page or a film sent in its place.
            if (!response.isSuccessful || source.request(MAX_BYTES)) null else source.readByteArray()
        }
    } catch (_: IOException) {
        null
    } catch (_: IllegalArgumentException) {
        null
    }

    private fun save(host: String, icon: Bitmap) {
        folder.mkdirs()
        try {
            file(host).outputStream().use { icon.compress(Bitmap.CompressFormat.PNG, 100, it) }
        } catch (_: IOException) {
            // It is downloaded again next time.
        }
    }

    private fun file(host: String) = File(folder, Uri.encode(host) + ".png")

    companion object {
        const val PIXELS = 96
        /** The browser's own form, whose version sites do not check: some, such as Wikimedia, refuse the library's. */
        const val USER_AGENT =
            "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/160.0.0.0 Mobile Safari/537.36"

        private const val MAX_BYTES = 2L shl 20

        /** The host an icon belongs to: `www.` is the same site. */
        fun host(url: String?): String? {
            if (url == null || !url.startsWith("http", ignoreCase = true)) return null
            val uri = Uri.parse(url)
            if (!uri.scheme.equals("http", ignoreCase = true) && !uri.scheme.equals("https", ignoreCase = true)) return null
            return uri.host?.lowercase()?.removePrefix("www.")?.ifEmpty { null }
        }

        private fun decode(data: ByteArray?): Icon? {
            if (data == null) return null
            val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(data, 0, data.size, options)
            val side = max(options.outWidth, options.outHeight)
            if (side <= 0) return null
            options.inJustDecodeBounds = false
            options.inSampleSize = Integer.highestOneBit(max(1, side / PIXELS))
            val large = BitmapFactory.decodeByteArray(data, 0, data.size, options) ?: return null
            val scale = PIXELS.toFloat() / max(large.width, large.height)
            val icon = if (scale >= 1) large else {
                Bitmap.createScaledBitmap(large, max(1, (large.width * scale).toInt()), max(1, (large.height * scale).toInt()), true)
            }
            val pixels = samplePixels(icon)
            if (coreFaviconIsBlank(pixels)) return null
            return Icon(icon, if (coreFaviconIsTooDark(pixels)) plated(icon) else icon)
        }

        /** The icon drawn at 16 by 16, premultiplied RGBA: the bytes of an ARGB_8888 bitmap. */
        private fun samplePixels(icon: Bitmap): ByteArray {
            val small = Bitmap.createBitmap(16, 16, Bitmap.Config.ARGB_8888)
            Canvas(small).drawBitmap(icon, null, RectF(0f, 0f, 16f, 16f), Paint(Paint.FILTER_BITMAP_FLAG))
            return ByteArray(16 * 16 * 4).also { small.copyPixelsToBuffer(ByteBuffer.wrap(it)) }
        }

        private fun plated(icon: Bitmap): Bitmap {
            val plate = Bitmap.createBitmap(PIXELS, PIXELS, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(plate)
            val side = PIXELS.toFloat()
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG).apply { color = Color.rgb(235, 235, 235) }
            canvas.drawRoundRect(0f, 0f, side, side, side * 0.22f, side * 0.22f, paint)
            canvas.drawBitmap(icon, null, RectF(side * 0.14f, side * 0.14f, side * 0.86f, side * 0.86f), paint)
            return plate
        }
    }
}
