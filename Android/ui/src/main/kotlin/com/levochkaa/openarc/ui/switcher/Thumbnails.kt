package com.levochkaa.openarc.ui.switcher

import android.app.ActivityManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.LruCache
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.Workspace
import java.io.File
import java.io.IOException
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
 * keeps JPEGs, so there are pictures after a relaunch. Main thread only; files are read and written off it.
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

    /** Pictures on their way to the disk: until they are there, memory may not lose them. */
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

    fun isLoading(tabId: String): Boolean = tabId in loading

    /** Keeps the picture. A private tab's must not reach the disk: [persists] is false. */
    fun store(tabId: String, bitmap: Bitmap, persists: Boolean) {
        val version = nextVersion(tabId)
        missing -= tabId
        // Uploads it to the graphics processor now, not in the first frame that shows it.
        bitmap.prepareToDraw()
        memory.put(tabId, bitmap)
        changed.tryEmit(tabId)
        if (!persists) return
        writing[tabId] = bitmap
        scope.launch {
            withContext(io) { write(tabId, bitmap, version) }
            if (writing[tabId] === bitmap) writing -= tabId
        }
    }

    fun remove(tabId: String) {
        nextVersion(tabId)
        memory.remove(tabId)
        writing -= tabId
        missing += tabId
        changed.tryEmit(tabId)
        scope.launch(io) { file(tabId).delete() }
    }

    /** Pictures the tab's page as it shows now, [width] pixels wide at most. */
    fun capture(tab: Tab, workspace: Workspace, width: Int) {
        val version = versions[tab.id]
        workspace.snapshot(tab.id, null, width.coerceIn(1, MAX_WIDTH)) { bitmap ->
            if (bitmap != null && versions[tab.id] == version) store(tab.id, bitmap, persists = !tab.isPrivate)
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
        scope.launch {
            val bitmap = withContext(io) { decode(file(tabId).path, width) }
            loading -= tabId
            if (!isCurrent(tabId, version)) return@launch
            if (bitmap == null) missing += tabId else memory.put(tabId, bitmap)
            changed.tryEmit(tabId)
        }
    }

    private fun decode(path: String, width: Int): Bitmap? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, options)
        options.inJustDecodeBounds = false
        if (options.outWidth > width) {
            options.inSampleSize = Integer.highestOneBit(options.outWidth / width)
            options.inScaled = true
            options.inDensity = options.outWidth / options.inSampleSize
            options.inTargetDensity = width
        }
        return BitmapFactory.decodeFile(path, options)?.apply {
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
            draft.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 70, it) }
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

    private fun file(tabId: String) = File(folder, Uri.encode(tabId) + ".jpg")

    private companion object {
        const val MAX_WIDTH = 1080

        /** Up to 96 MB, and a fortieth of a small device's memory. */
        fun memoryLimit(context: Context): Int {
            val info = ActivityManager.MemoryInfo()
            context.getSystemService(ActivityManager::class.java).getMemoryInfo(info)
            return (info.totalMem / 40).coerceIn(24L shl 20, 96L shl 20).toInt()
        }
    }
}
