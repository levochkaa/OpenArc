package com.levochkaa.openarc.engine.chromium

import android.content.Context
import android.net.Uri
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import kotlin.concurrent.thread

/** Prints the PDF a tab shows as it is: Chromium would print the empty page behind its viewer. */
internal class PdfPrinting(private val context: Context, private val file: Uri, private val name: String) : PrintDocumentAdapter() {
    fun start() {
        context.getSystemService(PrintManager::class.java)?.print(name, this, null)
    }

    override fun onLayout(old: PrintAttributes?, new: PrintAttributes, signal: CancellationSignal, callback: LayoutResultCallback, extras: Bundle?) {
        if (signal.isCanceled) return callback.onLayoutCancelled()
        val info = PrintDocumentInfo.Builder(name).setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT).build()
        callback.onLayoutFinished(info, false)
    }

    override fun onWrite(pages: Array<out PageRange>, target: ParcelFileDescriptor, signal: CancellationSignal, callback: WriteResultCallback) {
        thread(name = "pdf-print") {
            val isWritten = runCatching {
                context.contentResolver.openInputStream(file)!!.use { from ->
                    ParcelFileDescriptor.AutoCloseOutputStream(target).use { from.copyTo(it) }
                }
            }.isSuccess
            when {
                signal.isCanceled -> callback.onWriteCancelled()
                isWritten -> callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES))
                else -> callback.onWriteFailed(null)
            }
        }
    }
}
