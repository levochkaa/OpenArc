package com.levochkaa.openarc.data.downloads

import android.net.Uri
import android.webkit.MimeTypeMap
import kotlinx.serialization.Serializable
import uniffi.openarc_core.CoreMobileDownloadKind
import uniffi.openarc_core.coreMobileDownloadKind

/** One transfer or finished file, as the list and the notes above the bar show it. */
data class Download(
    val id: String,
    val fileName: String,
    val sourceUrl: String?,
    val status: Status,
    val receivedBytes: Long = 0,
    val totalBytes: Long? = null,
    val error: String? = null,
    /** The finished file in the public Downloads folder, to open or share. */
    val uri: Uri? = null,
    /** From a private page: the file stays, but nothing about it is written down or shown outside the app. */
    val isPrivate: Boolean = false,
    /** The page made the file itself, so [sourceUrl] is the page's. */
    val isGenerated: Boolean = false,
    /** An app, or a file the engine warns about: the question says so. */
    val isDangerous: Boolean = false,
) {
    enum class Status { DOWNLOADING, PAUSED, SAVING, COMPLETED, CANCELLED, FAILED }

    val isActive: Boolean get() = status == Status.DOWNLOADING || status == Status.SAVING

    /** 0 to 1, or null while the size is unknown. */
    val progress: Float?
        get() = totalBytes?.takeIf { it > 0 }?.let { (receivedBytes.toFloat() / it).coerceIn(0f, 1f) }

    val host: String? get() = sourceUrl?.let { Uri.parse(it).host }

    /** The file's own address, for Copy Link. */
    val linkUrl: String? get() = sourceUrl?.takeIf { !isGenerated && Uri.parse(it).scheme?.lowercase() in setOf("http", "https") }

    /** Anyone on the way can read the file and put another in its place. */
    val isUnencrypted: Boolean get() = sourceUrl?.startsWith("http:", ignoreCase = true) == true && host !in setOf("localhost", "127.0.0.1", "[::1]")

    /** What the list can be narrowed to. */
    val kind: CoreMobileDownloadKind get() = coreMobileDownloadKind(fileName)

    /** By the name's ending, which decides what opens the file. */
    val mimeType: String get() = mimeType(fileName, null)
}

/**
 * The type a file is saved and opened with. The name's ending comes first: the system adds a second ending to a file
 * whose type says something else.
 */
internal fun mimeType(fileName: String, declared: String?): String {
    val ending = fileName.substringAfterLast('.', "").lowercase()
    return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending)
        ?: declared?.takeIf { ending.isEmpty() && '/' in it }
        ?: "application/octet-stream"
}

/** A finished file as the list on disk keeps it. */
@Serializable
internal data class DownloadRecord(
    val id: String,
    val fileName: String,
    val sourceUrl: String?,
    val bytes: Long,
    val uri: String,
    val isGenerated: Boolean = false,
)
