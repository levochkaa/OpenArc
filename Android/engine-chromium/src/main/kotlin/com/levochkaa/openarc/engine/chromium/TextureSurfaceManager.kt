package com.levochkaa.openarc.engine.chromium

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.view.PixelCopy
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.widget.FrameLayout
import androidx.core.graphics.createBitmap
import org.chromium.chrome.browser.compositor.CompositorSurfaceManager

/**
 * Draws the pages into a [TextureView] in place of Chromium's surface views: a surface lies outside the window's own
 * picture, so the glass bars could not blur it, and it would lag behind them while they slide.
 */
internal class TextureSurfaceManager(parent: ViewGroup, private val client: CompositorSurfaceManager.SurfaceManagerCallbackTarget) :
    CompositorSurfaceManager, TextureView.SurfaceTextureListener {
    private val view = TextureView(parent.context).apply { surfaceTextureListener = this@TextureSurfaceManager }
    private val frame = PageFrame(parent.context).apply { addView(view, MATCH_PARENT, MATCH_PARENT) }
    private var surface: Surface? = null

    /** Chromium wants a surface; it may ask before there is one. */
    private var isRequested = false
    private var isOwned = false
    private var width = 0
    private var height = 0

    init {
        parent.addView(frame, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }

    override fun requestSurface(format: Int) {
        // A page has no holes and no transparency, whatever format is asked for.
        if (isOwned) disown(isGone = false)
        isRequested = true
        own()
    }

    private fun own() {
        val surface = surface ?: return
        if (!isRequested || isOwned) return
        isOwned = true
        client.surfaceCreated(surface)
        client.surfaceChanged(surface, FORMAT, width, height)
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
            if (frame.parent == null) return@post
            frame.removeView(view)
            frame.addView(view, MATCH_PARENT, MATCH_PARENT)
        }
    }

    override fun getFormatOfOwnedSurface() = if (isOwned) FORMAT else PixelFormat.UNKNOWN

    /** There is one surface, so none is ever left over. */
    override fun doneWithUnownedSurface() = Unit

    override fun shutDown() {
        disown(isGone = true)
        isRequested = false
        view.surfaceTextureListener = null
        (frame.parent as? ViewGroup)?.removeView(frame)
        surface?.release()
        surface = null
    }

    override fun setBackgroundDrawable(background: Drawable?) = Unit

    override fun setWillNotDraw(willNotDraw: Boolean) = Unit

    override fun setVisibility(visibility: Int) {
        view.visibility = visibility
    }

    override fun getActiveSurfaceView(): View = view

    override fun hasSurfaceControl() = false

    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
        this.width = width
        this.height = height
        surface = Surface(texture)
        own()
    }

    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) {
        this.width = width
        this.height = height
        surface?.takeIf { isOwned }?.let { client.surfaceChanged(it, FORMAT, width, height) }
    }

    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
        disown(isGone = true)
        surface?.release()
        surface = null
        return true
    }

    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {
        frame.drawn()
    }

    /**
     * A texture view draws nothing into a picture the processor makes, and the glass before Android 12 blurs such a
     * picture. This frame puts the page there, small, read back at most once for each frame of the page.
     */
    private class PageFrame(context: Context) : FrameLayout(context) {
        var isPictureOld = true
        private var picture: Bitmap? = null
        private val paint = Paint(Paint.FILTER_BITMAP_FLAG)
        private val rect = Rect()
        private var changedAt = 0L
        private var drawnAt = 0L
        private var frames = 0

        var onFrame: (() -> Unit)? = null

        /** Another page is to show: until it draws, the texture holds the last one. */
        fun changePage() {
            changedAt = SystemClock.uptimeMillis()
            frames = 0
        }

        fun drawn() {
            isPictureOld = true
            drawnAt = SystemClock.uptimeMillis()
            frames++
            onFrame?.invoke()
            onFrame = null
        }

        /** The first frame may have been on its way before the page changed; the only one after a while is the new page's. */
        val showsPage: Boolean
            get() = frames > 1 || frames == 1 && (drawnAt - changedAt > ONE_FRAME || SystemClock.uptimeMillis() - changedAt > SETTLED)

        override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
            if (canvas.isHardwareAccelerated) return super.drawChild(canvas, child, drawingTime)
            if (child !is TextureView || !child.isAvailable || width < PICTURE_SCALE || height < PICTURE_SCALE) return false
            val w = width / PICTURE_SCALE
            val h = height / PICTURE_SCALE
            val small = picture?.takeIf { it.width == w && it.height == h }
                ?: Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also {
                    picture = it
                    isPictureOld = true
                }
            if (isPictureOld) {
                child.getBitmap(small)
                isPictureOld = false
            }
            rect.set(0, 0, width, height)
            canvas.drawBitmap(small, null, rect, paint)
            return false
        }

        override fun onDetachedFromWindow() {
            super.onDetachedFromWindow()
            picture = null
        }
    }

    companion object {
        private const val FORMAT = PixelFormat.OPAQUE
        private const val PICTURE_SCALE = 8

        private const val ONE_FRAME = 50
        private const val SETTLED = 400

        /** What the page in [parent] last drew, or null before its first frame. */
        fun snapshot(parent: ViewGroup, width: Int, height: Int): Bitmap? =
            find(parent)?.takeIf { it.isAvailable && hasDrawn(parent) }?.getBitmap(width, height)

        /**
         * The same without waiting for the graphics processor: [compose] makes a picture of what the page last drew, on a
         * thread of its own, and [completion] gets it on the main one.
         */
        fun picture(parent: ViewGroup, width: Int, height: Int, compose: (Bitmap) -> Bitmap, completion: (Bitmap?) -> Unit) {
            val view = find(parent)?.takeIf { it.isAvailable && hasDrawn(parent) } ?: return completion(null)
            val surface = view.surfaceTexture?.let(::Surface) ?: return completion(null)
            val end = { picture: Bitmap? ->
                main.post {
                    surface.release()
                    completion(picture)
                }
                Unit
            }
            worker.post {
                val bitmap = createBitmap(width, height)
                // The surface may be gone by now.
                runCatching {
                    PixelCopy.request(surface, null, bitmap, { end(if (it == PixelCopy.SUCCESS) compose(bitmap) else null) }, worker)
                }.onFailure { end(null) }
            }
        }

        private val main = Handler(Looper.getMainLooper())
        private val worker by lazy { Handler(HandlerThread("page pictures").apply { start() }.looper) }

        /** Whether what [parent] shows is the page chosen last. */
        fun hasDrawn(parent: ViewGroup): Boolean = (find(parent)?.parent as? PageFrame)?.showsPage == true

        /** Runs [action] once the page in [parent] draws again. */
        fun afterNextFrame(parent: ViewGroup, action: () -> Unit) {
            (find(parent)?.parent as? PageFrame)?.onFrame = action
        }

        /** Another page is to show in [parent]. */
        fun changePage(parent: ViewGroup) {
            (find(parent)?.parent as? PageFrame)?.changePage()
        }

        fun find(parent: ViewGroup): TextureView? {
            for (index in 0 until parent.childCount) {
                val child = parent.getChildAt(index)
                if (child is TextureView) return child
                (child as? ViewGroup)?.let(::find)?.let { return it }
            }
            return null
        }
    }
}
