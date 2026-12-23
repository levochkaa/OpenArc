package com.levochkaa.openarc.data.profile

import android.util.AtomicFile
import android.util.Base64
import android.util.LruCache
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/**
 * Each tab's session history as its engine saved it, one file a tab. A file that is missing or belongs to another
 * address only costs the history: the tab opens by its address. Main thread only; files are written on [dispatcher].
 */
internal class PageStates(
    private val directory: File,
    private val scope: CoroutineScope,
    private val dispatcher: CoroutineDispatcher,
) {
    private class Saved(val url: String, val state: ByteArray)

    private val cache = object : LruCache<String, Saved>(CACHE_BYTES) {
        override fun sizeOf(key: String, value: Saved) = value.state.size + value.url.length
    }
    private var lastWrite: Job? = null

    /** Reads what a launch is likely to show first, so selecting such a tab reads no file. */
    suspend fun preload(tabIds: List<String>) {
        val read = withContext(dispatcher) { tabIds.mapNotNull { id -> readFile(id)?.let { id to it } } }
        for ((id, saved) in read) if (cache[id] == null) cache.put(id, saved)
    }

    fun read(tabId: String, url: String): ByteArray? {
        val saved = cache[tabId] ?: readFile(tabId)?.also { cache.put(tabId, it) }
        return saved?.takeIf { it.url == url }?.state
    }

    fun save(tabId: String, url: String, state: ByteArray) {
        val saved = Saved(url, state)
        cache.put(tabId, saved)
        write { writeFile(tabId, saved) }
    }

    fun delete(tabId: String) {
        cache.remove(tabId)
        write { file(tabId).delete() }
    }

    /** A closed tab's history waits under its archive entry's id for Undo, and a reopened one takes it to its new id. */
    fun move(from: String, to: String) {
        val saved = cache.remove(from) ?: readFile(from) ?: return
        cache.put(to, saved)
        write {
            file(from).delete()
            writeFile(to, saved)
        }
    }

    /** Every tab opens by its address from now on. */
    fun clear() {
        cache.evictAll()
        write { directory.listFiles()?.forEach(File::delete) }
    }

    /** Drops the files of tabs that are gone. */
    fun prune(keeping: Set<String>) {
        val names = keeping.mapTo(HashSet()) { file(it).name }
        write { directory.listFiles()?.forEach { if (it.name !in names) it.delete() } }
    }

    suspend fun flush() {
        lastWrite?.join()
    }

    private fun write(body: () -> Unit) {
        lastWrite = scope.launch(dispatcher) { body() }
    }

    private fun file(id: String) =
        File(directory, Base64.encodeToString(id.toByteArray(), Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING))

    private fun readFile(id: String): Saved? = try {
        AtomicFile(file(id)).openRead().buffered().use { input ->
            val bytes = input.readBytes()
            val end = bytes.indexOf('\n'.code.toByte())
            if (end < 0) null else Saved(bytes.decodeToString(0, end), bytes.copyOfRange(end + 1, bytes.size))
        }
    } catch (_: IOException) {
        null
    }

    private fun writeFile(id: String, saved: Saved) {
        val file = AtomicFile(file(id))
        try {
            directory.mkdirs()
            val output = file.startWrite()
            try {
                output.write((saved.url + "\n").toByteArray())
                output.write(saved.state)
                file.finishWrite(output)
            } catch (_: IOException) {
                file.failWrite(output)
            }
        } catch (_: IOException) {
            // A full disk loses the history of this page, not the tab.
        }
    }

    private companion object {
        const val CACHE_BYTES = 8 * 1024 * 1024
    }
}
