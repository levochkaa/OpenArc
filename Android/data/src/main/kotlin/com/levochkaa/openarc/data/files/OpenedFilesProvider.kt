package com.levochkaa.openarc.data.files

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException

/**
 * Serves [OpenedFiles] to the engine, and to an app the person shares one with. It is exported because Chromium opens no
 * page from a provider that is not; its permission, which only this app can have, keeps the others out.
 */
class OpenedFilesProvider : ContentProvider() {
    override fun onCreate() = true

    private fun file(uri: Uri): File? {
        val id = OpenedFiles.id(uri) ?: return null
        return File(OpenedFiles.folder(context ?: return null), "$id/${uri.pathSegments[1]}").takeIf { it.isFile }
    }

    override fun getType(uri: Uri): String? = file(uri)?.let { OpenedFiles.type(it.name) }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val file = file(uri).takeIf { mode == "r" } ?: throw FileNotFoundException(uri.toString())
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(uri: Uri, columns: Array<String>?, selection: String?, arguments: Array<String>?, order: String?): Cursor {
        val shown = (columns ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE))
        val file = file(uri) ?: return MatrixCursor(shown)
        return MatrixCursor(shown, 1).apply {
            addRow(shown.map {
                when (it) {
                    OpenableColumns.DISPLAY_NAME -> file.name
                    OpenableColumns.SIZE -> file.length()
                    else -> null
                }
            })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun update(uri: Uri, values: ContentValues?, selection: String?, arguments: Array<String>?): Int = 0

    override fun delete(uri: Uri, selection: String?, arguments: Array<String>?): Int = 0
}
