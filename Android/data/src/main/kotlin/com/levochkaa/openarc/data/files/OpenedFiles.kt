package com.levochkaa.openarc.data.files

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.core.net.toUri
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.CharBuffer
import java.nio.charset.CodingErrorAction
import java.util.UUID
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.openarc_core.coreMobileDownloadSafeFilename

/**
 * The phone's files that tabs show: downloads and what other apps hand over. Each is a copy of the app's own, as the
 * right to read another app's file ends with the window it was given to and the tab has to come back after a launch. A tab
 * has [OpenedFilesProvider]'s address of the copy, which ends in the file's name. A copy stays while a tab or the archive
 * has its address.
 */
class OpenedFiles internal constructor(
    private val context: Context, private val folder: File, private val disk: CoroutineDispatcher,
) {
    constructor(context: Context) : this(context.applicationContext, folder(context), Dispatchers.IO)

    /** Copies the file at [source] and returns the address for a tab. Throws [IOException], also for a type no tab shows. */
    suspend fun take(source: Uri, type: String?, name: String? = null): String = withContext(disk) {
        val folder = File(folder, UUID.randomUUID().toString())
        try {
            // Another app must not have the browser open one of its own private files.
            if (isOwn(source)) throw IOException("a file of the browser's own")
            val declared = (type ?: context.contentResolver.getType(source))?.substringBefore(';')?.trim()?.lowercase()
            val file = File(folder, named(name ?: name(source) ?: source.lastPathSegment.orEmpty(), declared))
            if (!folder.mkdirs()) throw IOException("no folder for the file")
            copy(source, file)
            if (type(file.name).startsWith("text/") && lacksMark(file)) mark(file)
            Uri.Builder().scheme(SCHEME).authority(authority(context)).appendPath(folder.name).appendPath(file.name).build().toString()
        } catch (error: Exception) {
            folder.deleteRecursively()
            // The other app's provider may throw anything.
            throw error as? IOException ?: if (error is RuntimeException) IOException(error) else throw error
        }
    }

    /** Deletes the copies from earlier launches but for those with these [ids]. */
    internal suspend fun keepOnly(ids: Set<String>) = withContext(disk) {
        folder.listFiles().orEmpty().filter { it.name !in ids && it.lastModified() < launched }.forEach { it.deleteRecursively() }
    }

    private fun isOwn(source: Uri): Boolean {
        val authority = source.authority?.substringAfterLast('@') ?: return true
        return source.scheme != SCHEME || context.packageManager.resolveContentProvider(authority, 0)?.packageName == context.packageName
    }

    private fun name(source: Uri): String? =
        context.contentResolver.query(source, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }

    private fun copy(source: Uri, file: File) {
        val input = context.contentResolver.openInputStream(source) ?: throw IOException("the app gave no file")
        input.use { from -> file.outputStream().use { from.copyTo(it) } }
    }

    /** UTF-8 beyond ASCII without a byte order mark: Chromium would guess the encoding, and never guesses this one. */
    private fun lacksMark(file: File): Boolean = file.inputStream().buffered().use { input ->
        input.mark(MARK.size)
        val start = ByteArray(MARK.size)
        if (input.read(start) == MARK.size && start.contentEquals(MARK)) return false
        input.reset()
        isUtf8BeyondAscii(input)
    }

    private fun isUtf8BeyondAscii(input: InputStream): Boolean {
        val decoder = Charsets.UTF_8.newDecoder().onMalformedInput(CodingErrorAction.REPORT).onUnmappableCharacter(CodingErrorAction.REPORT)
        val bytes = ByteBuffer.allocate(CHUNK)
        val characters = CharBuffer.allocate(CHUNK)
        var isBeyond = false
        while (true) {
            val count = input.read(bytes.array(), bytes.position(), bytes.remaining())
            if (count > 0) {
                for (index in bytes.position() until bytes.position() + count) if (bytes.array()[index] < 0) isBeyond = true
                bytes.position(bytes.position() + count)
            }
            bytes.flip()
            if (decoder.decode(bytes, characters, count < 0).isError) return false
            if (count < 0) return isBeyond
            bytes.compact()
            characters.clear()
        }
    }

    private fun mark(file: File) {
        val marked = File(file.parentFile, "$MARKED${file.name.takeLast(1)}")
        marked.outputStream().use { output ->
            output.write(MARK)
            file.inputStream().use { it.copyTo(output) }
        }
        if (!marked.renameTo(file)) throw IOException("the file could not be replaced")
    }

    companion object {
        private const val SCHEME = "content"
        private const val CHUNK = 64 * 1024
        private const val MARKED = "marked"
        private const val TEXT = "text/plain"
        private val MARK = byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte())

        /** The start of every address, for a search in the archive. */
        internal const val PREFIX = "content://com.levochkaa.openarc"

        /** Copies made since are of this launch, whatever the profile says. */
        private val launched = System.currentTimeMillis() - 2_000

        /** What a tab shows, by the name's ending. The manifest's filter has the same types. */
        private val types = mapOf(
            "html" to "text/html", "htm" to "text/html", "xhtml" to "application/xhtml+xml", "xht" to "application/xhtml+xml",
            "txt" to TEXT, "pdf" to "application/pdf", "png" to "image/png", "jpg" to "image/jpeg", "jpeg" to "image/jpeg",
            "gif" to "image/gif", "webp" to "image/webp", "avif" to "image/avif", "bmp" to "image/bmp", "svg" to "image/svg+xml",
            "ico" to "image/x-icon",
        )

        internal fun folder(context: Context) = File(context.noBackupFilesDir, "opened-files")

        internal fun authority(context: Context) = context.packageName + ".files"

        /** Whether a tab can show a file of this name. */
        fun canOpen(fileName: String): Boolean = ending(fileName) in types

        internal fun type(fileName: String): String = types[ending(fileName)] ?: TEXT

        private fun ending(fileName: String) = fileName.substringAfterLast('.', "").lowercase()

        /** The name says the type later, so a file of another ending gets one. A text keeps its own. */
        internal fun named(fileName: String, declared: String?): String {
            if (canOpen(fileName)) return coreMobileDownloadSafeFilename(fileName)
            if (declared == TEXT) return coreMobileDownloadSafeFilename(fileName)
            val ending = types.entries.firstOrNull { it.value == declared }?.key ?: throw IOException("no tab shows $declared")
            return coreMobileDownloadSafeFilename("$fileName.$ending")
        }

        fun isFile(url: String): Boolean = id(url) != null

        /** The file's name, which a tab shows for its address. */
        fun name(url: String): String? = if (isFile(url)) url.toUri().lastPathSegment else null

        internal fun id(url: String): String? {
            if (!url.startsWith(PREFIX)) return null
            val uri = url.toUri()
            return if (uri.authority?.endsWith(".files") == true) id(uri) else null
        }

        internal fun id(uri: Uri): String? = uri.pathSegments.takeIf { it.size == 2 && '/' !in it[1] && it[1] != ".." }?.first()
            ?.takeIf { it.length == 36 && runCatching { UUID.fromString(it) }.isSuccess }
    }
}
