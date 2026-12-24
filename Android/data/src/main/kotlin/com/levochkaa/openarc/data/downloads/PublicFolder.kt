package com.levochkaa.openarc.data.downloads

import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteException
import android.net.Uri
import android.provider.MediaStore
import java.io.File
import java.io.IOException

/** Where finished files go, for the person and other apps to find. Not for the main thread. */
interface PublicFolder {
    class Saved(val uri: Uri, val fileName: String, val bytes: Long)

    /** Copies [file]; the name changes when the folder has one like it. Throws [IOException]. */
    fun save(file: File, fileName: String, mimeType: String): Saved

    /** True as well when the system cannot tell. */
    fun exists(uri: Uri): Boolean

    /** False when the system refuses or the volume is away. */
    fun delete(uri: Uri): Boolean

    /** Removes copies a killed process left half written. Throws [IOException] while the volume is away. */
    fun removeUnfinished()
}

/** The system's Downloads folder. An app needs no permission for its own files there. */
class SystemDownloadsFolder(context: Context) : PublicFolder {
    private val resolver: ContentResolver = context.contentResolver
    private val collection: Uri = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)

    override fun save(file: File, fileName: String, mimeType: String): PublicFolder.Saved {
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.MIME_TYPE, mimeType)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = try {
            // Android 10 returns null for a name it will not give.
            named(fileName) { name ->
                resolver.insert(collection, values.apply { put(MediaStore.MediaColumns.DISPLAY_NAME, name) })
            }
        } catch (error: RuntimeException) {
            // The provider reports a full or missing volume as IllegalStateException or IllegalArgumentException.
            throw IOException(error)
        } ?: throw IOException("the system took no file")
        try {
            val output = resolver.openOutputStream(uri) ?: throw IOException("the system opened no file")
            val bytes = output.use { file.inputStream().use { input -> input.copyTo(it) } }
            publish(uri, fileName)
            return PublicFolder.Saved(uri, name(uri) ?: fileName, bytes)
        } catch (error: Exception) {
            delete(uri)
            throw error as? IOException ?: IOException(error)
        }
    }

    /** Shows the file to other apps under its name. */
    private fun publish(uri: Uri, fileName: String) {
        named(fileName) { name ->
            val values = ContentValues().apply {
                put(MediaStore.MediaColumns.IS_PENDING, 0)
                if (name != fileName) put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            }
            resolver.update(uri, values, null, null)
        }
    }

    /**
     * Runs [action] with [fileName], then with a number in it for as long as that fails. The system numbers a name another
     * file has, but refuses one it still lists for a file that was deleted behind its back.
     */
    private fun <T : Any> named(fileName: String, action: (String) -> T?): T? {
        val dot = fileName.lastIndexOf('.').takeIf { it > 0 } ?: fileName.length
        var refusal: RuntimeException? = null
        for (number in 0..MAX_NUMBER) {
            val name = if (number == 0) fileName else "${fileName.take(dot)} ($number)${fileName.drop(dot)}"
            try {
                return action(name) ?: continue
            } catch (error: RuntimeException) {
                refusal = error
            }
        }
        refusal?.let { throw it }
        return null
    }

    private fun name(uri: Uri): String? =
        resolver.query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }

    /** The system can list a file that is gone, so this opens it. */
    override fun exists(uri: Uri): Boolean = try {
        resolver.openFileDescriptor(uri, "r")?.close() != null
    } catch (_: SQLiteException) {
        // Android 10 cannot read its own list of files on a full disk.
        true
    } catch (_: IOException) {
        false
    } catch (_: SecurityException) {
        false
    } catch (_: IllegalStateException) {
        false
    } catch (_: IllegalArgumentException) {
        false
    }

    override fun delete(uri: Uri): Boolean = try {
        resolver.delete(uri, null, null)
        true
    } catch (_: SQLiteException) {
        false
    } catch (_: SecurityException) {
        false
    } catch (_: IllegalStateException) {
        false
    } catch (_: IllegalArgumentException) {
        false
    }

    @Suppress("DEPRECATION") // Its replacement needs Android 11.
    override fun removeUnfinished() {
        val pending = MediaStore.setIncludePending(collection)
        val ids = try {
            resolver.query(
                pending, arrayOf(MediaStore.MediaColumns._ID), "${MediaStore.MediaColumns.IS_PENDING} = 1", null, null,
            )?.use { rows -> buildList { while (rows.moveToNext()) add(rows.getLong(0)) } }.orEmpty()
        } catch (error: SQLiteException) {
            throw IOException(error)
        } catch (error: IllegalStateException) {
            throw IOException(error)
        } catch (error: IllegalArgumentException) {
            throw IOException(error)
        }
        for (id in ids) delete(android.content.ContentUris.withAppendedId(collection, id))
    }

    private companion object {
        const val MAX_NUMBER = 20
    }
}
