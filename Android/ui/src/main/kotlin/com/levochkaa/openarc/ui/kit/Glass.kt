package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Outline
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.Shader
import android.os.Build
import android.view.View
import android.view.ViewOutlineProvider
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import androidx.annotation.RequiresApi
import androidx.core.graphics.withClip
import androidx.core.graphics.withMatrix
import com.levochkaa.openarc.engine.PageLayer
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** How a glass surface looks. Lengths are dp. */
data class GlassStyle(
    /** Laid over the blur; its alpha is what the glass hides. */
    val tint: Int,
    /** The tint at the bottom edge, when it thins out toward it. */
    val bottomTint: Int = tint,
    /** Stands in for the glass where nothing is blurred: opaque, or texts behind show as ghosts. */
    val solid: Int,
    val blur: Float = 24f,
    /** The blur under [lens]: weak, for a bent edge only shows with shapes left to bend. */
    val lensBlur: Float = 7f,
    /** More than 1 keeps the colors behind lively under the tint. */
    val saturation: Float = 1.6f,
    /** The width of the rounded rim, which bends what is behind it ([GlassLens]); 0 for a flat material. */
    val lens: Float = 0f,
    /** The light on the edge where it faces up. It is dim along the sides and weaker again at the bottom. */
    val edge: Int = Color.TRANSPARENT,
    /** The thin line all around, outside [edge]: it parts the glass from a page of its own color. */
    val outline: Int = Color.TRANSPARENT,
    /** In place of the tint and [saturation], for a flat pane. */
    val tone: GlassTone? = null,
) {
    companion object {
        /** The bottom bar over a light and a dark page. */
        val barLight = GlassStyle(0x99F8F8F8.toInt(), 0x66F8F8F8, solid = 0xFFF6F6F6.toInt(), blur = 20f)
        val barDark = GlassStyle(0x99161616.toInt(), solid = 0xFF1C1C1E.toInt(), blur = 20f)

        /** Search in the system's dark look. It is measured off iOS's panel, whose colors behind keep half their strength. */
        val panel = GlassStyle(0x7F3C3D41, solid = 0xFF1C1C1E.toInt(), blur = 39f, saturation = 1f)

        /** Search in the light look, as thin as the light page menu. */
        val panelLight = GlassStyle(0xB3F8F8F8.toInt(), solid = 0xFFF6F6F6.toInt(), blur = 39f, saturation = 1f)

        /** Behind a long text to read, so little of the page shows. */
        val reading = GlassStyle(
            Color.TRANSPARENT, solid = 0xFF1C1C1E.toInt(), blur = 39f,
            // Fitted to iOS's chrome material over two dozen colors, two levels of 255 off at most.
            tone = GlassTone(0.0683f, 0.9285f, -1.2653f, 0.6104f, chroma = 0.5f),
        )

        /** The page menu keeps the bar's color, as thin as lets its titles read over a picture of the opposite brightness. */
        val menuLight = GlassStyle(0xB3F8F8F8.toInt(), solid = 0xFFF6F6F6.toInt(), blur = 24f)
        val menuDark = GlassStyle(0x99161616.toInt(), solid = 0xFF1C1C1E.toInt(), blur = 24f)

        /** Floating controls. */
        val floatingLight = GlassStyle(
            0xB8F4F4F6.toInt(), solid = 0xFFF4F4F6.toInt(), saturation = 2.4f, lens = 12f,
            edge = 0xE6FFFFFF.toInt(), outline = 0x26000000,
        )
        val floatingDark = GlassStyle(
            0xB8262628.toInt(), solid = 0xFF2C2C2E.toInt(), saturation = 2.4f, lens = 12f,
            edge = 0x29FFFFFF, outline = 0x40000000,
        )

        fun floating(isDark: Boolean) = if (isDark) floatingDark else floatingLight

        /** Menus and alerts: their gray text has to read over a page of the opposite brightness, so less shows through. */
        fun menu(isDark: Boolean) =
            (if (isDark) 0xE0262628 else 0xE0FAFAFA).toInt().let { floating(isDark).copy(tint = it, bottomTint = it) }
    }
}

/** What the device can draw, from its Android version and state. No check of a model or maker. */
enum class GlassLevel {
    /** Blur and the bent edge (Android 13). */
    LENS,

    /** Blur alone (Android 12). */
    BLUR,

    /** A small blurred picture of what is behind, taken again when it changes. */
    PICTURE,

    /** The style's solid color. */
    SOLID;

    companion object {
        /** Null is [best], or without [hasEffects] the blur alone. */
        var override: GlassLevel? = null

        /** Whether glass bends what is behind it and catches light on its edge. It blurs either way. */
        var hasEffects = true

        val current: GlassLevel get() = override ?: if (hasEffects) best else maxOf(best, BLUR)

        /** The most this Android version can draw. */
        val best: GlassLevel = when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> LENS
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> BLUR
            else -> PICTURE
        }
    }
}

/**
 * Holds what glass surfaces above it show through: it keeps its children's drawing in a node the surfaces draw again,
 * blurred. A page in a [layer] of its own leaves a hole in that node, which its picture fills for the glass.
 */
class GlassBackdrop(context: Context) : FrameLayout(context) {
    internal var layer: PageLayer? = null
    private val node = RenderNode("backdrop")
    private val surfaces = mutableSetOf<GlassView>()
    private var isDrawingPicture = false

    internal fun add(surface: GlassView) {
        if (surfaces.add(surface)) invalidate()
    }

    internal fun remove(surface: GlassView) {
        if (surfaces.remove(surface)) invalidate()
    }

    /** What is behind changed without a view of this tree knowing, such as a new picture of the page. */
    fun invalidateGlass() = surfaces.forEach { it.invalidate() }

    override fun dispatchDraw(canvas: Canvas) {
        if (surfaces.isEmpty() || isDrawingPicture || !canvas.isHardwareAccelerated) {
            super.dispatchDraw(canvas)
            return
        }
        node.setPosition(0, 0, width, height)
        val recording = node.beginRecording(width, height)
        try {
            background?.draw(recording)
            super.dispatchDraw(recording)
        } finally {
            node.endRecording()
        }
        canvas.drawRenderNode(node)
    }

    internal fun drawNode(canvas: Canvas): Boolean {
        if (!node.hasDisplayList()) return false
        canvas.drawRenderNode(node)
        return true
    }

    /** From the page's pixels to this view's; null while no page shows in the layer. */
    private fun pagePlace(layer: PageLayer): Matrix? {
        if (!layer.view.isShown) return null
        val place = Matrix()
        var view = layer.view
        while (view !== this) {
            place.postConcat(view.matrix)
            place.postTranslate(view.left.toFloat(), view.top.toFloat())
            view = view.parent as? View ?: return null
        }
        return place
    }

    /** Glass over [area] of this view needs the page under it. */
    internal fun wantPage(area: RectF) {
        val layer = layer ?: return
        val back = Matrix()
        if (pagePlace(layer)?.invert(back) != true) return
        val part = RectF()
        back.mapRect(part, area)
        layer.want(Rect().apply(part::roundOut))
    }

    /** Puts the page, and [color] where there is none, under what [drawNode] drew. */
    internal fun fillHole(canvas: Canvas, color: Int) {
        val layer = layer ?: return
        pagePlace(layer)?.let { place -> canvas.withMatrix(place) { layer.draw(this, under) } }
        canvas.drawColor(color, BlendMode.DST_OVER)
    }

    private val under = Paint(Paint.FILTER_BITMAP_FLAG).apply { blendMode = BlendMode.DST_OVER }

    /**
     * The system puts the page's layer where the page was last drawn. Glass draws it again, in a menu that opens or closes
     * at a part of the size, so after all the glass this goes over it once more without drawing any of it.
     */
    internal fun settleLayer(canvas: Canvas) {
        if (layer != null && canvas.isHardwareAccelerated) canvas.withClip(0, 0, 0, 0) { drawRenderNode(node) }
    }

    internal fun drawPicture(canvas: Canvas) {
        isDrawingPicture = true
        try {
            background?.draw(canvas)
            super.dispatchDraw(canvas)
        } finally {
            isDrawingPicture = false
        }
    }
}

/**
 * A translucent surface: a pane of [style] over [backdrop], with its children on top. Everything see-through in the app
 * is one of these, so how glass is drawn is decided here alone. The surface must not be inside its own backdrop.
 */
class GlassView(context: Context) : FrameLayout(context) {
    var style = GlassStyle.panel
        set(value) {
            if (field == value) return
            field = value
            hasEffect = false
            invalidate()
        }

    var backdrop: GlassBackdrop? = null
        set(value) {
            if (field === value) return
            if (isAttachedToWindow) field?.remove(this)
            field = value
            if (isAttachedToWindow) value?.add(this)
            invalidate()
        }

    /** 0 to 1; the pane fades and what stands on it stays. */
    var paneAlpha = 1f
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    /**
     * 0 to 1: the pane loses its tint and its blur until what is behind shows as if there were no pane. Fading the pane
     * instead lays sharp texts over their blurred copies. Not for a pane with a rim.
     */
    var clarity = 0f
        set(value) {
            if (field == value) return
            field = value
            hasEffect = false
            invalidate()
        }

    /** Pixels, one for all corners or top left, top right, bottom right, bottom left. */
    var topRadius = 0f
        private set
    var bottomRadius = 0f
        private set

    /** What is behind, small and blurred, and the pane that bends it. */
    private val small = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) SmallPicture() else null
    private val lens = RenderNode("lens")
    private var hasEffect = false
    private var effectSize = 0L
    private var effectHasLens = false
    private val tint = Paint()

    /** The tint that thins out toward the bottom, and what it was made for. */
    private var tintLight: Shader? = null
    private var tintStart = 0f
    private var tintEnd = 0f
    private var tintTop = 0
    private var tintBottom = 0
    private val rim = GlassRim(resources.displayMetrics.density)
    private val shape = Path()
    private val rect = RectF()
    private val here = IntArray(2)
    private val there = IntArray(2)
    private var picture: GlassPicture? = null
    private val level get() = GlassLevel.current

    /** The backdrop's children redraw without a word to this view, so it draws again with every frame that changes. */
    private val redraw = ViewTreeObserver.OnPreDrawListener {
        if (backdrop?.isDirty == true || moved()) invalidate()
        true
    }

    init {
        setWillNotDraw(false)
        clipToOutline = true
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                shape.rewind()
                rect.set(0f, 0f, view.width.toFloat(), view.height.toFloat())
                if (topRadius == bottomRadius) {
                    outline.setRoundRect(0, 0, view.width, view.height, topRadius)
                } else {
                    // Outlines clip only to one radius, so the taller corners win and the others hang below the edge.
                    val extra = if (bottomRadius == 0f) ceil(topRadius).toInt() else 0
                    outline.setRoundRect(0, 0, view.width, view.height + extra, topRadius)
                }
            }
        }
    }

    fun setCorners(radius: Float) = setCorners(radius, radius)

    fun setCorners(top: Float, bottom: Float) {
        if (top == topRadius && bottom == bottomRadius) return
        topRadius = top
        bottomRadius = bottom
        hasEffect = false
        invalidateOutline()
        invalidate()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        backdrop?.add(this)
        viewTreeObserver.addOnPreDrawListener(redraw)
    }

    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnPreDrawListener(redraw)
        backdrop?.remove(this)
        picture = null
        super.onDetachedFromWindow()
    }

    private fun moved(): Boolean {
        val x = here[0]
        val y = here[1]
        getLocationInWindow(here)
        return x != here[0] || y != here[1]
    }

    override fun onDraw(canvas: Canvas) {
        if (paneAlpha <= 0f || clarity >= 1f || width == 0 || height == 0) return
        val source = backdrop
        val level = level
        // A blur the processor made stays as rough as it is, and a solid color hides: those can only fade, and late.
        val late = min((1 - clarity) / FADE, 1f)
        var isClear = false
        val blurred = source != null && source.isAttachedToWindow && when {
            level == GlassLevel.SOLID -> false
            level != GlassLevel.PICTURE && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && canvas.isHardwareAccelerated ->
                drawNode(canvas, source, level == GlassLevel.LENS).also { isClear = it }
            else -> drawPicture(canvas, source, paneAlpha * late)
        }
        val tintAlpha = paneAlpha * if (isClear) 1 - clarity else late
        drawTint(
            canvas, if (blurred) style.tint else style.solid, if (blurred) style.bottomTint else style.solid, tintAlpha,
        )
        if (style.edge != Color.TRANSPARENT) {
            rect.set(0f, 0f, width.toFloat(), height.toFloat())
            rim.draw(canvas, rect, topRadius, style.edge, style.outline, paneAlpha)
        }
    }

    private fun drawTint(canvas: Canvas, top: Int, bottom: Int, alpha: Float) {
        tint.shader = if (top == bottom) null else tintLight(height - dp(76f), height.toFloat(), top, bottom)
        tint.color = if (top == bottom) top else Color.BLACK
        tint.alpha = ((if (top == bottom) Color.alpha(top) else 255) * alpha).roundToInt()
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), tint)
    }

    private fun tintLight(start: Float, end: Float, top: Int, bottom: Int): Shader {
        tintLight?.let { if (tintStart == start && tintEnd == end && tintTop == top && tintBottom == bottom) return it }
        tintStart = start
        tintEnd = end
        tintTop = top
        tintBottom = bottom
        return LinearGradient(0f, start, 0f, end, top, bottom, Shader.TileMode.CLAMP).also { tintLight = it }
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun drawNode(canvas: Canvas, source: GlassBackdrop, withLens: Boolean): Boolean {
        val small = small ?: return false
        val bends = withLens && style.lens > 0f
        val size = width.toLong() shl 32 or height.toLong()
        if (!hasEffect || effectSize != size || effectHasLens != bends) {
            hasEffect = true
            effectSize = size
            effectHasLens = bends
            small.setBlur(dp(if (bends) style.lensBlur else style.blur * (1 - clarity)), ::makeBlur)
            if (bends && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                rect.set(0f, 0f, width.toFloat(), height.toFloat())
                lens.setRenderEffect(GlassLens.effect(rect, topRadius, dp(style.lens), light = 0.12f))
            }
        }
        getLocationInWindow(here)
        source.getLocationInWindow(there)
        wantPage(source)
        val isDrawn = small.record(width, height) { recording ->
            val color = Palette.of(context).background
            if (source.layer == null) recording.drawColor(color)
            recording.translate((there[0] - here[0]).toFloat(), (there[1] - here[1]).toFloat())
            source.drawNode(recording).also { if (it) source.fillHole(recording, color) }
        }
        if (!isDrawn) return false
        small.alpha = if (bends) 1f else paneAlpha
        if (bends) {
            lens.setPosition(0, 0, width, height)
            lens.alpha = paneAlpha
            small.draw(lens.beginRecording())
            lens.endRecording()
            canvas.drawRenderNode(lens)
        } else {
            small.draw(canvas)
        }
        return true
    }

    /** What the blur takes in from around the pane does not show: its edges mirror the pane itself. */
    private fun wantPage(source: GlassBackdrop) {
        rect.set(0f, 0f, width.toFloat(), height.toFloat())
        rect.offset((here[0] - there[0]).toFloat(), (here[1] - there[1]).toFloat())
        source.wantPage(rect)
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun makeBlur(radius: Float): RenderEffect {
        val tone = style.tone
        if (tone != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val effect = tone.effect(clarity)
            if (radius < 0.1f) return effect
            return RenderEffect.createChainEffect(
                effect, RenderEffect.createBlurEffect(radius, radius, Shader.TileMode.MIRROR),
            )
        }
        val matrix = tone?.matrix(clarity)
            ?: android.graphics.ColorMatrix().apply { setSaturation(lerp(style.saturation, 1f, clarity)) }
        val colors = android.graphics.ColorMatrixColorFilter(matrix)
        if (radius < 0.1f) return RenderEffect.createColorFilterEffect(colors)
        val blur = RenderEffect.createBlurEffect(radius, radius, Shader.TileMode.MIRROR)
        return RenderEffect.createColorFilterEffect(colors, blur)
    }

    /** For Android 11 and older, and for a picture of the window: an eighth of the size, blurred on the processor. */
    private fun drawPicture(canvas: Canvas, source: GlassBackdrop, alpha: Float): Boolean {
        val w = max(1, width / PICTURE_SCALE)
        val h = max(1, height / PICTURE_SCALE)
        val small = this.picture?.takeIf { it.width == w && it.height == h } ?: GlassPicture(w, h).also { this.picture = it }
        getLocationInWindow(here)
        source.getLocationInWindow(there)
        wantPage(source)
        val picture = small.canvas
        val saved = picture.save()
        picture.drawColor(Palette.of(context).background)
        picture.scale(w / width.toFloat(), h / height.toFloat())
        picture.translate((there[0] - here[0]).toFloat(), (there[1] - here[1]).toFloat())
        source.drawPicture(picture)
        picture.restoreToCount(saved)
        small.blur(max(1, (dp(style.blur) / PICTURE_SCALE).roundToInt()))
        paint.alpha = (255 * alpha).roundToInt()
        paint.colorFilter = style.tone?.let { android.graphics.ColorMatrixColorFilter(it.matrix()) }
        rect.set(0f, 0f, width.toFloat(), height.toFloat())
        canvas.drawBitmap(small.bitmap, null, rect, paint)
        return true
    }

    private val paint = Paint(Paint.FILTER_BITMAP_FLAG).apply { blendMode = BlendMode.SRC_OVER }

    private companion object {
        const val PICTURE_SCALE = 8

        /** The last part of [clarity], on which a pane that cannot clear fades. */
        const val FADE = 0.125f
    }
}

/** The edge of a glass pane: a thin line around it and the light inside that line. */
internal class GlassRim(density: Float) {
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = max(1f, 0.5f * density)
    }
    private val light = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = max(1f, 0.7f * density)
    }
    private val rect = RectF()
    private var lightHeight = -1f
    private var lightColor = 0

    fun draw(canvas: Canvas, bounds: RectF, radius: Float, edge: Int, outline: Int, alpha: Float) {
        if (GlassLevel.hasEffects) {
            if (lightHeight != bounds.height() || lightColor != edge) {
                lightHeight = bounds.height()
                lightColor = edge
                light.shader = edgeLight(lightHeight, edge)
            }
            light.shader.setLocalMatrix(matrix.apply { setTranslate(0f, bounds.top) })
            light.alpha = (255 * alpha).roundToInt()
            stroke(canvas, bounds, radius, line.strokeWidth + light.strokeWidth / 2, light)
        }
        line.color = outline
        line.alpha = (Color.alpha(outline) * alpha).roundToInt()
        stroke(canvas, bounds, radius, line.strokeWidth / 2, line)
    }

    private fun stroke(canvas: Canvas, bounds: RectF, radius: Float, inset: Float, paint: Paint) {
        rect.set(bounds)
        rect.inset(inset, inset)
        canvas.drawRoundRect(rect, radius - inset, radius - inset, paint)
    }

    private val matrix = Matrix()
}

/** Light from above on the edge of a pane [height] pixels high. */
internal fun edgeLight(height: Float, color: Int): LinearGradient {
    val weaker = { share: Float -> color and 0xFFFFFF or ((Color.alpha(color) * share).roundToInt() shl 24) }
    return LinearGradient(
        0f, 0f, 0f, height, intArrayOf(color, weaker(0.2f), weaker(0.2f), weaker(0.55f)), floatArrayOf(0f, 0.35f, 0.65f, 1f),
        Shader.TileMode.CLAMP,
    )
}

/** A small picture and what blurring it takes, kept from frame to frame. */
internal class GlassPicture(val width: Int, val height: Int) {
    val bitmap: Bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    private val pixels = IntArray(width * height)
    private val turned = IntArray(width * height)

    /** Three box blurs in each direction, close to a Gaussian. Opaque pixels only. */
    fun blur(radius: Int) {
        bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
        val pass = max(1, radius / 2)
        repeat(3) {
            boxBlur(pixels, turned, width, height, pass)
            boxBlur(turned, pixels, height, width, pass)
        }
        bitmap.setPixels(pixels, 0, width, 0, 0, width, height)
    }
}

/** Blurs along the rows and writes the result turned, so the second call blurs the columns. */
private fun boxBlur(from: IntArray, to: IntArray, width: Int, height: Int, radius: Int) {
    val count = radius * 2 + 1
    for (y in 0 until height) {
        val row = y * width
        var red = 0
        var green = 0
        var blue = 0
        for (x in -radius..radius) {
            val color = from[row + x.coerceIn(0, width - 1)]
            red += color shr 16 and 0xFF
            green += color shr 8 and 0xFF
            blue += color and 0xFF
        }
        for (x in 0 until width) {
            to[x * height + y] = 0xFF shl 24 or (red / count shl 16) or (green / count shl 8) or blue / count
            val leaving = from[row + (x - radius).coerceAtLeast(0)]
            val entering = from[row + (x + radius + 1).coerceAtMost(width - 1)]
            red += (entering shr 16 and 0xFF) - (leaving shr 16 and 0xFF)
            green += (entering shr 8 and 0xFF) - (leaving shr 8 and 0xFF)
            blue += (entering and 0xFF) - (leaving and 0xFF)
        }
    }
}
