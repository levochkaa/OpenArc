package com.levochkaa.openarc.ui.switcher

import android.app.ActivityManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.LruCache
import androidx.core.content.edit
import androidx.core.graphics.get
import androidx.core.graphics.scale
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.Workspace
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import kotlin.math.roundToInt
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

/**
 * The last pictures of tabs for the switcher and the bar's tab stack. Memory holds the recent ones; the cache folder
 * keeps JPEGs, so there are pictures after a relaunch, and memory keeps those of private tabs. Main thread only; files
 * are read and written off it.
 */
class Thumbnails(
    context: Context,
    private val scope: CoroutineScope = MainScope(),
    private val io: CoroutineDispatcher = Dispatchers.IO.limitedParallelism(2),
    private val diskLimit: Long = 64L shl 20,
) {
    private val folder = File(context.cacheDir, "TabThumbnails")
    private val memoryLimit = memoryLimit(context)
    private val memory = object : LruCache<String, Bitmap>(memoryLimit) {
        override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
    }

    /** Raised by each change of a tab's picture, so a slower read does not bring back an older one. */
    private val versions = HashMap<String, Int>()
    private val loading = HashSet<String>()
    private val missing = HashSet<String>()

    /** Pictures that must not reach the disk, as JPEGs. */
    private val unsaved = HashMap<String, ByteArray>()
    private var isPruned = false

    /** Whether the bar was dark over each tab's page. A picture does not tell: a photo may have been under the bar. */
    private val barTones = context.getSharedPreferences("BarTones", Context.MODE_PRIVATE)
    private val unsavedTones = HashMap<String, Boolean>()

    /** Pictures on their way to the disk or to [unsaved]: until they are there, memory may not lose them. */
    private val writing = HashMap<String, Bitmap>()

    /** How wide the pictures from the disk have to be. */
    private var width = MAX_WIDTH
    private val changed = MutableSharedFlow<String>(extraBufferCapacity = 64, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** The id of a tab whose picture came, changed or went. */
    val changes: SharedFlow<String> = changed.asSharedFlow()

    /** The picture in memory. Without one it is read from disk, and [changes] tells when it is here. */
    fun image(tabId: String): Bitmap? {
        (memory[tabId] ?: writing[tabId])?.let { return it }
        if (tabId !in missing && loading.add(tabId)) read(tabId)
        return null
    }

    /**
     * The switcher shows up to [count] cards at once, [width] by [height] pixels each. They all have to fit in memory, or
     * they would push each other out and be read again and again.
     */
    fun fit(count: Int, width: Int, height: Int) {
        this.width = width.coerceIn(1, MAX_WIDTH)
        val needed = count.toLong() * width * height * 4 * 5 / 4
        memory.resize(needed.coerceIn(memoryLimit.toLong(), 4L * memoryLimit).toInt())
    }

    /** Whether the bar was dark over the tab's page when it last showed. */
    fun wasBarDark(tabId: String): Boolean? =
        unsavedTones[tabId] ?: if (barTones.contains(tabId)) barTones.getBoolean(tabId, false) else null

    /** As [store], a private tab does not reach the disk. */
    fun keepBarTone(tabId: String, isDark: Boolean, persists: Boolean) {
        if (wasBarDark(tabId) == isDark) return
        if (persists) barTones.edit { putBoolean(tabId, isDark) } else unsavedTones[tabId] = isDark
    }

    private fun dropBarTones(tabIds: Collection<String>) {
        unsavedTones -= tabIds.toSet()
        val saved = tabIds.filter(barTones::contains)
        if (saved.isNotEmpty()) barTones.edit { saved.forEach(::remove) }
    }

    fun isLoading(tabId: String): Boolean = tabId in loading

    /** Keeps the picture. A private tab's must not reach the disk: [persists] is false. */
    fun store(tabId: String, bitmap: Bitmap, persists: Boolean) {
        val version = nextVersion(tabId)
        missing -= tabId
        // Uploads it to the graphics processor now, not in the first frame that shows it.
        bitmap.prepareToDraw()
        memory.put(tabId, bitmap)
        changed.tryEmit(tabId)
        unsaved -= tabId
        writing[tabId] = bitmap
        scope.launch {
            if (persists) {
                withContext(io) { write(tabId, bitmap, version) }
            } else {
                val bytes = withContext(io) { ByteArrayOutputStream().also { bitmap.writeJpeg(it) }.toByteArray() }
                if (isCurrent(tabId, version)) unsaved[tabId] = bytes
            }
            if (writing[tabId] === bitmap) writing -= tabId
        }
    }

    /** Keeps [picture], a whole one just taken, made [width] pixels wide off the main thread. */
    fun keep(tabId: String, picture: Bitmap, width: Int, persists: Boolean) {
        val version = nextVersion(tabId)
        scope.launch {
            val small = withContext(io) { picture.scale(width, (picture.height.toFloat() * width / picture.width).roundToInt()) }
            if (isCurrent(tabId, version)) store(tabId, small, persists)
        }
    }

    /** Files the picture under another id: a closed tab's under its archive entry, and back when the tab opens again. */
    fun move(fromId: String, toId: String, persists: Boolean) {
        val picture = memory[fromId] ?: writing[fromId]
        if (picture != null) {
            remove(fromId)
            return store(toId, picture, persists)
        }
        val bytes = unsaved.remove(fromId)
        nextVersion(fromId)
        val version = nextVersion(toId)
        missing += fromId
        missing -= toId
        if (bytes != null) {
            if (!persists) unsaved[toId] = bytes
            changed.tryEmit(toId)
            return
        }
        loading += toId
        scope.launch {
            withContext(io) { file(fromId).renameTo(file(toId)) }
            loading -= toId
            if (isCurrent(toId, version)) changed.tryEmit(toId)
        }
    }

    fun remove(tabId: String) {
        nextVersion(tabId)
        memory.remove(tabId)
        writing -= tabId
        unsaved -= tabId
        missing += tabId
        dropBarTones(listOf(tabId))
        changed.tryEmit(tabId)
        scope.launch(io) { file(tabId).delete() }
    }

    /** The tabs are gone. A picture filed under an archive's entry meanwhile stays there. */
    fun forget(tabIds: Collection<String>) = tabIds.filter { it !in missing }.forEach(::remove)

    /** Drops the files of tabs that are no more, once a launch: what closed while no window looked left them. */
    fun keepOnly(tabIds: Set<String>) {
        if (isPruned) return
        isPruned = true
        dropBarTones(barTones.all.keys - tabIds)
        val kept = tabIds.mapTo(HashSet()) { file(it).name }
        scope.launch(io) { folder.listFiles()?.filter { it.name !in kept }?.forEach(File::delete) }
    }

    /** With the browsing history. */
    fun clear() {
        val known = synchronized(versions) { versions.keys.toSet() } + memory.snapshot().keys
        known.forEach { nextVersion(it) }
        memory.evictAll()
        writing.clear()
        unsaved.clear()
        missing.clear()
        dropBarTones(barTones.all.keys + unsavedTones.keys)
        scope.launch {
            withContext(io) { folder.deleteRecursively() }
            known.forEach(changed::tryEmit)
        }
    }

    /** No window is on screen. */
    fun trimMemory(isAlmostOut: Boolean) = memory.trimToSize(if (isAlmostOut) 0 else memoryLimit / 4)

    /** Pictures the tab's page as it shows now, [width] pixels wide at most. */
    fun capture(tab: Tab, workspace: Workspace, width: Int) {
        val version = versions[tab.id]
        workspace.snapshot(tab.id, null, width.coerceIn(1, MAX_WIDTH)) { bitmap ->
            if (bitmap != null && versions[tab.id] == version && !bitmap.isBlank()) store(tab.id, bitmap, persists = !tab.isPrivate)
        }
    }

    private fun nextVersion(tabId: String): Int = synchronized(versions) {
        val version = (versions[tabId] ?: 0) + 1
        versions[tabId] = version
        version
    }

    private fun isCurrent(tabId: String, version: Int?) = synchronized(versions) { versions[tabId] == version }

    private fun read(tabId: String) {
        val version = versions[tabId]
        val width = width
        val bytes = unsaved[tabId]
        scope.launch {
            val bitmap = withContext(io) { decode(width) { bytes?.inputStream() ?: file(tabId).takeIf(File::exists)?.inputStream() } }
            loading -= tabId
            if (!isCurrent(tabId, version)) return@launch
            if (bitmap == null) missing += tabId else memory.put(tabId, bitmap)
            changed.tryEmit(tabId)
        }
    }

    private fun decode(width: Int, open: () -> InputStream?): Bitmap? {
        fun read(options: BitmapFactory.Options) = try {
            open()?.use { BitmapFactory.decodeStream(it, null, options) }
        } catch (_: IOException) {
            null
        }
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        read(options)
        options.inJustDecodeBounds = false
        if (options.outWidth > width) {
            options.inSampleSize = Integer.highestOneBit(options.outWidth / width)
            options.inScaled = true
            options.inDensity = options.outWidth / options.inSampleSize
            options.inTargetDensity = width
        }
        return read(options)?.apply {
            density = Bitmap.DENSITY_NONE
            prepareToDraw()
        }
    }

    private fun write(tabId: String, bitmap: Bitmap, version: Int) {
        if (!isCurrent(tabId, version)) return
        folder.mkdirs()
        val file = file(tabId)
        val draft = File(folder, "${file.name}.$version")
        try {
            draft.outputStream().use { bitmap.writeJpeg(it) }
            draft.renameTo(file)
            // The tab may have closed meanwhile.
            if (!isCurrent(tabId, version)) file.delete()
        } catch (_: IOException) {
            // A full disk only costs the picture.
        } finally {
            draft.delete()
        }
        trim()
    }

    private fun trim() {
        val files = folder.listFiles() ?: return
        var size = files.sumOf(File::length)
        if (size <= diskLimit) return
        // The other thread changes the files meanwhile, so their times are read once.
        for ((file, _) in files.map { it to it.lastModified() }.sortedBy { it.second }) {
            if (size <= diskLimit) return
            size -= file.length()
            file.delete()
        }
    }

    private fun Bitmap.writeJpeg(output: OutputStream) = compress(Bitmap.CompressFormat.JPEG, 70, output)

    private fun file(tabId: String) = File(folder, Uri.encode(tabId) + ".jpg")

    /** One color all over: the page has not drawn yet, and a card with its icon says more. */
    private fun Bitmap.isBlank(): Boolean {
        if (config == Bitmap.Config.HARDWARE || width < SAMPLES || height < SAMPLES) return false
        val first = this[width / 2, height / 2]
        for (row in 0 until SAMPLES * 2) for (column in 0 until SAMPLES) {
            // Below the status bar and above the bar, which the page does not fill itself.
            val y = height / 10 + row * (height * 8 / 10) / (SAMPLES * 2)
            if (this[column * width / SAMPLES + width / SAMPLES / 2, y] != first) return false
        }
        return true
    }

    private companion object {
        const val SAMPLES = 24
        const val MAX_WIDTH = 1080

        /** Up to 96 MB, and a fortieth of a small device's memory. */
        fun memoryLimit(context: Context): Int {
            val info = ActivityManager.MemoryInfo()
            context.getSystemService(ActivityManager::class.java).getMemoryInfo(info)
            return (info.totalMem / 40).coerceIn(24L shl 20, 96L shl 20).toInt()
        }
    }
}
