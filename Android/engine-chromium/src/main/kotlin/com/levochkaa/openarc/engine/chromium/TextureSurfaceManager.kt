package com.levochkaa.openarc.engine.chromium

import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.graphics.SurfaceTexture
import android.graphics.drawable.Drawable
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import org.chromium.chrome.browser.compositor.CompositorSurfaceManager

/**
 * Draws the pages into a [TextureView] in place of Chromium's surface views: a surface lies outside the window's own
 * picture, so the glass bars could not blur it, and it would lag behind them while they slide.
 */
internal class TextureSurfaceManager(parent: ViewGroup, private val client: CompositorSurfaceManager.SurfaceManagerCallbackTarget) :
    CompositorSurfaceManager, TextureView.SurfaceTextureListener {
    private val view = TextureView(parent.context).apply { surfaceTextureListener = this@TextureSurfaceManager }
    private var surface: Surface? = null

    /** Chromium wants a surface; it may ask before there is one. */
    private var isRequested = false
    private var isOwned = false
    private var width = 0
    private var height = 0

    init {
        parent.addView(view, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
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
            val parent = view.parent as? ViewGroup ?: return@post
            parent.removeView(view)
            parent.addView(view, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        }
    }

    override fun getFormatOfOwnedSurface() = if (isOwned) FORMAT else PixelFormat.UNKNOWN

    /** There is one surface, so none is ever left over. */
    override fun doneWithUnownedSurface() = Unit

    override fun shutDown() {
        disown(isGone = true)
        isRequested = false
        view.surfaceTextureListener = null
        (view.parent as? ViewGroup)?.removeView(view)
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

    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit

    companion object {
        private const val FORMAT = PixelFormat.OPAQUE

        /** What the pages in [parent] last drew, or null before the first frame. */
        fun snapshot(parent: ViewGroup, width: Int, height: Int): Bitmap? =
            find(parent)?.takeIf { it.isAvailable }?.getBitmap(width, height)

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
