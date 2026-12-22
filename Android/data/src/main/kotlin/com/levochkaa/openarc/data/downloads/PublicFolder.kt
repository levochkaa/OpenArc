package com.levochkaa.openarc.data.downloads

import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.provider.MediaStore
import java.io.File
import java.io.IOException

/** Where finished files go, for the person and other apps to find. Not for the main thread. */
interface PublicFolder {
    class Saved(val uri: Uri, val fileName: String, val bytes: Long)

    /** Copies [file]; the name changes when the folder has one like it. Throws [IOException]. */
    fun save(file: File, fileName: String, mimeType: String): Saved

    fun exists(uri: Uri): Boolean

    /** False when the system refuses. */
    fun delete(uri: Uri): Boolean

    /** Removes copies a killed process left half written. */
    fun removeUnfinished()
}

/** The system's Downloads folder. An app needs no permission for its own files there. */
class SystemDownloadsFolder(context: Context) : PublicFolder {
    private val resolver: ContentResolver = context.contentResolver
    private val collection: Uri = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)

    override fun save(file: File, fileName: String, mimeType: String): PublicFolder.Saved {
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, fileName)
            put(MediaStore.MediaColumns.MIME_TYPE, mimeType)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = try {
            resolver.insert(collection, values)
        } catch (error: RuntimeException) {
            // The provider reports a full or missing volume as IllegalStateException or IllegalArgumentException.
            throw IOException(error)
        } ?: throw IOException("the system took no file")
        try {
            val output = resolver.openOutputStream(uri) ?: throw IOException("the system opened no file")
            val bytes = output.use { file.inputStream().use { input -> input.copyTo(it) } }
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
            return PublicFolder.Saved(uri, name(uri) ?: fileName, bytes)
        } catch (error: Exception) {
            delete(uri)
            throw error as? IOException ?: IOException(error)
        }
    }

    private fun name(uri: Uri): String? =
        resolver.query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }

    override fun exists(uri: Uri): Boolean = try {
        name(uri) != null
    } catch (_: SecurityException) {
        false
    }

    override fun delete(uri: Uri): Boolean = try {
        resolver.delete(uri, null, null)
        true
    } catch (_: SecurityException) {
        false
    }

    @Suppress("DEPRECATION") // Its replacement needs Android 11.
    override fun removeUnfinished() {
        val pending = MediaStore.setIncludePending(collection)
        val ids = resolver.query(
            pending, arrayOf(MediaStore.MediaColumns._ID), "${MediaStore.MediaColumns.IS_PENDING} = 1", null, null,
        )?.use { rows -> buildList { while (rows.moveToNext()) add(rows.getLong(0)) } }.orEmpty()
        for (id in ids) delete(android.content.ContentUris.withAppendedId(collection, id))
    }
}
