package com.levochkaa.openarc.engine.chromium

import java.io.File
import java.io.IOException
import java.util.zip.ZipInputStream

/** Unpacks an extension's .zip into a new [folder] and returns the one its manifest is in. A failure leaves nothing. */
internal fun unpackExtension(
    archive: File, folder: File, open: (File) -> ZipInputStream = { ZipInputStream(it.inputStream().buffered()) },
): File {
    try {
        open(archive).use { unzip(it, folder) }
        return folder.walkTopDown().filter { it.name == "manifest.json" }.minByOrNull { it.path.count('/'::equals) }?.parentFile
            ?: throw IOException("The archive has no manifest.json")
    } catch (error: IOException) {
        folder.deleteRecursively()
        throw error
    }
}

private fun unzip(zip: ZipInputStream, folder: File) {
    val root = folder.canonicalPath + File.separator
    while (true) {
        val entry = try {
            zip.nextEntry ?: break
        } catch (error: IllegalArgumentException) {
            // A name that is not in UTF-8, on Android.
            throw IOException("The archive is damaged", error)
        }
        val file = folder.resolve(entry.name)
        // A name may climb out of the folder.
        if (!file.canonicalPath.startsWith(root)) throw IOException("The archive is damaged")
        if (entry.isDirectory) {
            file.mkdirs()
        } else {
            file.parentFile?.mkdirs()
            file.outputStream().use(zip::copyTo)
        }
    }
}
