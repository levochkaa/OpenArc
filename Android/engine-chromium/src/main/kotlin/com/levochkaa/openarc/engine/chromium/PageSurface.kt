package com.levochkaa.openarc.engine.chromium

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.view.PixelCopy
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.widget.FrameLayout
import androidx.core.graphics.createBitmap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import org.chromium.chrome.browser.compositor.CompositorSurfaceManager

/**
 * Gives Chromium a [PageSurface] in place of its own two surface views. SurfaceControl stays off: it would put the page
 * in layers of its own, which nothing can take a picture of.
 */
internal class PageSurfaceManager(parent: ViewGroup, private val client: CompositorSurfaceManager.SurfaceManagerCallbackTarget) :
    CompositorSurfaceManager, SurfaceHolder.Callback2 {
    private val view = PageSurface(parent.context)
    private val hole = PageHole(view)
    private var surface: Surface? = null

    /** Chromium wants a surface; it may ask before there is one. */
    private var isRequested = false
    private var isOwned = false
    private var width = 0
    private var height = 0

    init {
        view.holder.setFormat(FORMAT)
        view.holder.addCallback(this)
        parent.addView(hole, MATCH_PARENT, MATCH_PARENT)
    }

    override fun requestSurface(format: Int) {
        // A page has no transparency, whatever format is asked for.
        if (isOwned) disown(isGone = false)
        isRequested = true
        own()
    }

    private fun own() {
        val surface = surface ?: return
        if (!isRequested || isOwned) return
        isOwned = true
        client.surfaceCreated(surface)
        if (width > 0) client.surfaceChanged(surface, FORMAT, width, height)
    }

    private fun disown(isGone: Boolean) {
        val surface = surface ?: return
        if (!isOwned) return
        isOwned = false
        client.surfaceDestroyed(surface, isGone)
    }

    /** The graphics process is gone, and its side of the surface with it: a view attached again makes a new one. */
    override fun recreateSurface() {
        view.post {
            if (hole.parent == null) return@post
            hole.removeView(view)
            view.forget()
            hole.addView(view, MATCH_PARENT, MATCH_PARENT)
        }
    }

    override fun getFormatOfOwnedSurface() = if (isOwned) FORMAT else PixelFormat.UNKNOWN

    /** There is one surface, so none is ever left over. */
    override fun doneWithUnownedSurface() = Unit

    override fun shutDown() {
        disown(isGone = true)
        isRequested = false
        view.holder.removeCallback(this)
        (hole.parent as? ViewGroup)?.removeView(hole)
        surface = null
    }

    override fun setBackgroundDrawable(background: Drawable?) = Unit

    override fun setWillNotDraw(willNotDraw: Boolean) = Unit

    override fun setVisibility(visibility: Int) {
        view.visibility = visibility
    }

    override fun getActiveSurfaceView(): View = view

    override fun hasSurfaceControl() = false

    override fun wantsFrames() = true

    override fun onFrame() = view.drawn()

    override fun surfaceCreated(holder: SurfaceHolder) {
        surface = holder.surface
        width = 0
        own()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        this.width = width
        this.height = height
        surface?.takeIf { isOwned }?.let { client.surfaceChanged(it, FORMAT, width, height) }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        disown(isGone = true)
        surface = null
    }

    override fun surfaceRedrawNeeded(holder: SurfaceHolder) = Unit

    /** The window waits with its own picture, so the page does not come after it. */
    override fun surfaceRedrawNeededAsync(holder: SurfaceHolder, drawingFinished: Runnable) =
        if (isOwned) client.surfaceRedrawNeededAsync(drawingFinished) else drawingFinished.run()

    private companion object {
        const val FORMAT = PixelFormat.OPAQUE
    }
}

/**
 * Where the page is in the window: the hole its layer shows through. The system's own hole also cuts through every glass
 * that draws it again, while this plain one only leaves that glass empty there, for the page's picture. The layer's view
 * is not drawn with it, only by [place]; see [com.levochkaa.openarc.engine.PageLayer.place].
 */
@SuppressLint("ViewConstructor")
internal class PageHole(private val surface: PageSurface) : FrameLayout(surface.context) {
    init {
        // A layer off the screen is to go there as well: a child outside the clip would not be drawn.
        clipChildren = false
        addView(surface, MATCH_PARENT, MATCH_PARENT)
        surface.onOpen = ::invalidate
    }

    override fun dispatchDraw(canvas: Canvas) {
        if (surface.visibility == VISIBLE) surface.cut(canvas)
    }

    /** Its own place in the hole is the corner. */
    fun place(canvas: Canvas) {
        if (surface.visibility == VISIBLE) drawChild(canvas, surface, drawingTime)
    }
}

/** The page in a layer under the window. */
@SuppressLint("ViewConstructor")
internal class PageSurface(context: Context) : SurfaceView(context) {
    private val hole = Paint().apply { blendMode = BlendMode.CLEAR }
    private val whole = Paint(Paint.FILTER_BITMAP_FLAG)
    private val pictures = PagePictures(::copy) { onPicture() }

    /** What is under the clock, by itself: one picture down to the bar would be of the whole page, and so a coarse one. */
    private val topPictures = PagePictures(::copy, isPartOnly = true) { onPicture() }
    private val place = Rect()
    private val refresh = Runnable {
        isRefreshing = false
        pictures.takeWhole()
    }
    private var isRefreshing = false

    /** The hole opens. */
    var onOpen: () -> Unit = {}

    /** Glass has a new picture to show. */
    var onPicture: () -> Unit = {}

    /** There is something under the hole. It stays true while the app is away: the window comes back with the page. */
    private var isOpen = false
    private var changedAt = 0L
    private var drawnAt = 0L
    private var frames = 0
    private var onFrame: (() -> Unit)? = null

    /** Not the system's drawing, which cuts its own hole. The system moves the layer with a view that draws. */
    @SuppressLint("MissingSuperCall")
    override fun draw(canvas: Canvas) = canvas.drawColor(Color.TRANSPARENT)

    override fun dispatchDraw(canvas: Canvas) = canvas.drawColor(Color.TRANSPARENT)

    /** For [PageHole]. */
    fun cut(canvas: Canvas) = when {
        // Glass before Android 12 blurs a picture the processor makes.
        !canvas.isHardwareAccelerated -> drawPicture(canvas, whole)
        isOpen -> canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), hole)
        else -> Unit
    }

    /** Another page is to show: until it draws, the surface holds the last one. */
    fun changePage() {
        changedAt = SystemClock.uptimeMillis()
        frames = 0
    }

    fun drawn() {
        drawnAt = SystemClock.uptimeMillis()
        frames++
        if (!isOpen) {
            isOpen = true
            onOpen()
        }
        onFrame?.let { postOnAnimation(it) }
        onFrame = null
        pictures.pageDrawn()
        topPictures.pageDrawn()
        if (!isRefreshing) isRefreshing = postDelayed(refresh, WHOLE_TIME)
    }

    /** The page is scrolled this far now; the glass over it follows before its next picture. */
    fun scrolled(offset: Int) {
        val step = offset - pictures.scroll
        if (step == 0) return
        for (part in listOf(pictures, topPictures)) {
            part.scroll = offset
            part.ahead = if (abs(step) < height / 4) step else 0
        }
        removeCallbacks(rest)
        postDelayed(rest, REST_TIME)
        if (pictures.part != null || topPictures.part != null) onPicture()
    }

    /** The scrolling is over, so the glass stops where the page is. */
    private val rest = Runnable {
        pictures.ahead = 0
        topPictures.ahead = 0
        onPicture()
    }

    /** Runs [action] once the page's next frame is on the screen. What is heard of may be the one before it. */
    fun afterNextFrame(action: () -> Unit) {
        onFrame = action
    }

    /** The surface is a new one. */
    fun forget() {
        isOpen = false
        frames = 0
        pictures.forget()
        topPictures.forget()
    }

    fun want(area: Rect) {
        place.set(0, 0, width, height)
        (if (area.bottom < height / TOP) topPictures else pictures).want(area, place)
    }

    fun drawPicture(canvas: Canvas, paint: Paint) {
        val isUnder = paint.blendMode == BlendMode.DST_OVER
        if (isUnder) topPictures.draw(canvas, paint, isUnder = true)
        pictures.draw(canvas, paint, isUnder)
        if (!isUnder) topPictures.draw(canvas, paint, isUnder = false)
    }

    /**
     * Whether the page chosen last is there. The first frame may have been on its way before the page changed; the only one
     * after a while is the new page's.
     */
    val showsPage: Boolean
        get() = frames > 1 || frames == 1 && (drawnAt - changedAt > ONE_FRAME || SystemClock.uptimeMillis() - changedAt > SETTLED)

    /** What the page last drew, or null before its first frame. */
    fun snapshot(width: Int, height: Int): Bitmap? {
        if (!showsPage) return null
        val bitmap = createBitmap(width, height)
        val end = CountDownLatch(1)
        var isCopied = false
        val surface = holder.surface?.takeIf { it.isValid } ?: return null
        // Whoever asks may show another page the moment this returns.
        PixelCopy.request(surface, null, bitmap, {
            isCopied = it == PixelCopy.SUCCESS
            end.countDown()
        }, worker)
        return bitmap.takeIf { end.await(COPY_TIME, TimeUnit.MILLISECONDS) && isCopied }
    }

    /**
     * The same without waiting: [compose] makes a picture of what the page last drew, on a thread of its own, and [completion]
     * gets it on the main one.
     */
    fun picture(width: Int, height: Int, compose: (Bitmap) -> Bitmap, completion: (Bitmap?) -> Unit) {
        if (!showsPage) return completion(null)
        val surface = holder.surface
        worker.post {
            val bitmap = createBitmap(width, height)
            val end = { isCopied: Boolean ->
                val picture = if (isCopied) compose(bitmap) else null
                main.post { completion(picture) }
                Unit
            }
            runCatching { PixelCopy.request(surface, null, bitmap, { end(it == PixelCopy.SUCCESS) }, worker) }.onFailure { end(false) }
        }
    }

    /** On a thread of its own: before Android 14 the one that asks waits. */
    private fun copy(area: Rect, bitmap: Bitmap, completion: (Boolean) -> Unit) {
        val surface = holder.surface
        worker.post {
            val end = { isCopied: Boolean -> main.post { completion(isCopied) } }
            // The surface may be gone by now.
            runCatching { PixelCopy.request(surface, area, bitmap, { end(it == PixelCopy.SUCCESS) }, worker) }.onFailure { end(false) }
        }
    }

    companion object {
        /** The share of the page's height within which the status bar ends. */
        private const val TOP = 8

        private const val ONE_FRAME = 50
        private const val SETTLED = 400
        private const val COPY_TIME = 300L

        /** No page that scrolls leaves out so many frames. */
        private const val REST_TIME = 40L

        /** How old the picture of the whole page may get. */
        private const val WHOLE_TIME = 300L

        private val main = Handler(Looper.getMainLooper())
        private val worker by lazy { Handler(HandlerThread("page pictures").apply { start() }.looper) }
    }
}
