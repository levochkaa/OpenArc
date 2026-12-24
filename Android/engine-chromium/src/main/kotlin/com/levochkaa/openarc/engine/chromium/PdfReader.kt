package com.levochkaa.openarc.engine.chromium

import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.pdf.PdfRenderer
import android.os.Binder
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Parcel
import android.os.ParcelFileDescriptor
import java.util.UUID
import java.util.concurrent.Executors

private const val OPEN = IBinder.FIRST_CALL_TRANSACTION
private const val RENDER = IBinder.FIRST_CALL_TRANSACTION + 1

/** What part of a page to draw: [scale] pixels to a point, from the page's pixel at [left] and [top]. */
internal data class PdfArea(val page: Int, val scale: Float, val left: Int, val top: Int, val width: Int, val height: Int)

/** The size of a page in points. */
internal data class PdfPageSize(val width: Int, val height: Int)

/**
 * Draws the pages of one PDF file with the system's own reader, in a process that can do nothing else: the file comes
 * from the web, and on an old system nobody mends the reader's bugs.
 */
class PdfReaderService : Service() {
    override fun onBind(intent: Intent): IBinder = Reader()

    private class Reader : Binder() {
        private var file: PdfRenderer? = null

        @Synchronized
        override fun onTransact(code: Int, data: Parcel, reply: Parcel?, flags: Int): Boolean {
            when (code) {
                OPEN -> open(data, reply!!)
                RENDER -> render(data, reply!!)
                else -> return super.onTransact(code, data, reply, flags)
            }
            return true
        }

        private fun open(data: Parcel, reply: Parcel) {
            // It takes the descriptor over, and fails on a file with a password or one that is no PDF.
            val file = runCatching { PdfRenderer(data.readFileDescriptor()) }.getOrNull()
            this.file = file
            reply.writeInt(file?.pageCount ?: 0)
        }

        private fun render(data: Parcel, reply: Parcel) {
            val area = PdfArea(data.readInt(), data.readFloat(), data.readInt(), data.readInt(), data.readInt(), data.readInt())
            val page = runCatching { file!!.openPage(area.page) }.getOrNull() ?: return reply.writeInt(0)
            page.use {
                reply.writeInt(1)
                reply.writeInt(page.width)
                reply.writeInt(page.height)
                if (area.width <= 0 || area.height <= 0) return
                val picture = Bitmap.createBitmap(area.width, area.height, Bitmap.Config.ARGB_8888)
                picture.eraseColor(Color.WHITE)
                val place = Matrix().apply {
                    setScale(area.scale, area.scale)
                    postTranslate(-area.left.toFloat(), -area.top.toFloat())
                }
                page.render(picture, null, place, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                picture.writeToParcel(reply, 0)
                picture.recycle()
            }
        }
    }
}

/** One open file and its [PdfReaderService], which runs until [close]. Answers come on the main thread. */
internal class PdfReader(private val context: Context) : ServiceConnection {
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "pdf-reader") }
    private var file: ParcelFileDescriptor? = null
    private var onOpen: ((pages: Int) -> Unit)? = null
    private var isClosed = false
    @Volatile private var service: IBinder? = null

    /** [onOpen] gets the number of pages, or 0 when the system cannot read the file, also later when its reader crashes. */
    fun open(file: ParcelFileDescriptor, onOpen: (pages: Int) -> Unit) {
        this.file = file
        this.onOpen = onOpen
        val intent = Intent(context, PdfReaderService::class.java)
        // A process for each file, so one can neither read nor stop another.
        val isBound = runCatching {
            context.bindIsolatedService(intent, Context.BIND_AUTO_CREATE, "pdf" + UUID.randomUUID().toString().filter { it != '-' }, context.mainExecutor, this)
        }.getOrDefault(false)
        if (!isBound) fail()
    }

    override fun onServiceConnected(name: ComponentName, service: IBinder) {
        val file = file ?: return fail()
        this.file = null
        this.service = service
        worker.execute {
            val pages = file.use { ask(OPEN, { writeFileDescriptor(file.fileDescriptor) }) { readInt() } } ?: 0
            main.post { if (!isClosed) onOpen?.invoke(pages) }
        }
    }

    override fun onServiceDisconnected(name: ComponentName) = fail()

    override fun onBindingDied(name: ComponentName) = fail()

    private fun fail() {
        if (!isClosed) onOpen?.invoke(0)
    }

    /** With an empty [area] only the size comes: null when nobody [isWanted] it any more, [NO_PAGE] when it cannot be drawn. */
    fun render(area: PdfArea, isWanted: () -> Boolean, onDone: (PdfPageSize?, Bitmap?) -> Unit) {
        if (isClosed) return
        worker.execute {
            var size: PdfPageSize? = null
            val picture = if (!isWanted()) null else ask(RENDER, {
                size = NO_PAGE
                writeInt(area.page)
                writeFloat(area.scale)
                writeInt(area.left)
                writeInt(area.top)
                writeInt(area.width)
                writeInt(area.height)
            }) {
                if (readInt() != 1) return@ask null
                size = PdfPageSize(readInt(), readInt())
                if (area.width > 0 && area.height > 0) Bitmap.CREATOR.createFromParcel(this) else null
            }
            main.post { if (!isClosed) onDone(size, picture) }
        }
    }

    private fun <Answer> ask(code: Int, write: Parcel.() -> Unit, read: Parcel.() -> Answer?): Answer? {
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        return try {
            data.write()
            if (service?.transact(code, data, reply, 0) == true) reply.read() else null
        } catch (_: Exception) {
            // The reader's process ended, or a page takes more memory than there is.
            null
        } finally {
            data.recycle()
            reply.recycle()
        }
    }

    fun close() {
        if (isClosed) return
        isClosed = true
        onOpen = null
        file?.close()
        file = null
        runCatching { context.unbindService(this) }
        worker.shutdownNow()
    }

    companion object {
        val NO_PAGE = PdfPageSize(0, 0)
    }
}
