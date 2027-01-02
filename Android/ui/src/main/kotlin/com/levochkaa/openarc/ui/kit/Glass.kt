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
import androidx.core.graphics.withTranslation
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
    /** Nothing of what is behind shows. */
    val isOpaque: Boolean get() = tone == null && Color.alpha(tint) == 255 && Color.alpha(bottomTint) == 255

    /** The same surface without the glass. */
    fun opaque(): GlassStyle = copy(tint = solid, bottomTint = solid)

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
 * blurred.
 */
class GlassBackdrop(context: Context) : FrameLayout(context) {
    private val node = RenderNode("backdrop")
    private val surfaces = mutableSetOf<View>()
    private var isDrawingPicture = false

    internal fun add(surface: View) {
        if (surfaces.add(surface)) invalidate()
    }

    internal fun remove(surface: View) {
        if (surfaces.remove(surface)) invalidate()
    }

    /** What is behind changed without a view of this tree knowing. */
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

/** Where [view] lies over [backdrop], and so what of it is behind. */
internal class PlaceOver(private val view: View, private val backdrop: GlassBackdrop) {
    private val here = IntArray(2)
    private val there = IntArray(2)

    fun update() {
        view.getLocationInWindow(here)
        backdrop.getLocationInWindow(there)
    }

    /** It moved since [update]. */
    fun isOld(): Boolean {
        val x = here[0]
        val y = here[1]
        view.getLocationInWindow(here)
        return x != here[0] || y != here[1]
    }

    /** The system makes the pictures for a blur even where nothing of it shows, such as of a bar that scrolling took away. */
    val isInWindow: Boolean
        get() {
            val window = view.rootView
            return here[0] < window.width && here[0] + view.width * view.scaleX > 0 &&
                here[1] < window.height && here[1] + view.height * view.scaleY > 0
        }

    /** From the view's top to the window's lower edge. */
    val roomBelow: Int get() = view.rootView.height - here[1]

    /** What is behind, in the view's pixels; false when there is nothing yet. */
    fun drawBehind(canvas: Canvas): Boolean {
        canvas.drawColor(Palette.of(view.context).background)
        canvas.translate((there[0] - here[0]).toFloat(), (there[1] - here[1]).toFloat())
        return backdrop.drawNode(canvas)
    }

    /** The same by the processor, into a picture of [width] by [height]. */
    fun drawBehind(canvas: Canvas, width: Int, height: Int) {
        canvas.drawColor(Palette.of(view.context).background)
        canvas.scale(width / view.width.toFloat(), height / view.height.toFloat())
        canvas.translate((there[0] - here[0]).toFloat(), (there[1] - here[1]).toFloat())
        backdrop.drawPicture(canvas)
    }

    val width get() = view.width
    val height get() = view.height
}

/**
 * One blurred picture of what is behind [row], for the bent panes that stand in it. A picture for each of them takes the
 * phone's graphics several more passes in every frame of a page that scrolls under them.
 */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
internal class GlassRow(private val row: View, backdrop: GlassBackdrop) {
    private val place = PlaceOver(row, backdrop)
    private val small = SmallPicture()
    private var blur = 0f
    private var saturation = 0f
    private var drawnAt = -1L
    private var isDrawn = false
    private var height = 0

    /** Draws what is behind [pane]; false where the row's picture does not have it. */
    fun draw(canvas: Canvas, pane: GlassView): Boolean {
        if (row.drawingTime != drawnAt || blur != pane.style.lensBlur || saturation != pane.style.saturation) record(pane)
        val isInside = pane.parent === row && pane.style.tone == null &&
            pane.left >= 0 && pane.top >= 0 && pane.right <= row.width && pane.bottom <= height
        if (!isDrawn || !isInside) return false
        canvas.withTranslation(-pane.left.toFloat(), -pane.top.toFloat(), small::draw)
        return true
    }

    private fun record(pane: GlassView) {
        val style = pane.style
        if (blur != style.lensBlur || saturation != style.saturation) {
            blur = style.lensBlur
            saturation = style.saturation
            small.setBlur(row.dp(blur), pane::makeBlur)
        }
        drawnAt = row.drawingTime
        place.update()
        // Below the window there is nothing, which would show as a shade along the lower edge of a pane near it.
        height = min(row.height, place.roomBelow)
        isDrawn = height > 0 && small.record(row.width, height, place::drawBehind)
    }
}

/** For Android 11 and older, and for a picture of the window: an eighth of the size, blurred on the processor. */
internal class BlurredPicture {
    private var picture: GlassPicture? = null
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG).apply { blendMode = BlendMode.SRC_OVER }
    private val rect = RectF()

    fun forget() {
        picture = null
    }

    fun draw(canvas: Canvas, place: PlaceOver, blur: Float, alpha: Float = 1f, tone: GlassTone? = null) {
        val w = max(1, place.width / SCALE)
        val h = max(1, place.height / SCALE)
        val small = picture?.takeIf { it.width == w && it.height == h } ?: GlassPicture(w, h).also { picture = it }
        val saved = small.canvas.save()
        place.drawBehind(small.canvas, w, h)
        small.canvas.restoreToCount(saved)
        small.blur(max(1, (blur / SCALE).roundToInt()))
        paint.alpha = (255 * alpha).roundToInt()
        paint.colorFilter = tone?.let { android.graphics.ColorMatrixColorFilter(it.matrix()) }
        rect.set(0f, 0f, place.width.toFloat(), place.height.toFloat())
        canvas.drawBitmap(small.bitmap, null, rect, paint)
    }

    private companion object {
        const val SCALE = 8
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
            place = value?.let { PlaceOver(this, it) }
            if (isAttachedToWindow) value?.add(this)
            invalidate()
        }

    /** The parent's picture of what is behind, for a pane that has others beside it. */
    internal var row: GlassRow? = null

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
    private var place: PlaceOver? = null
    private val picture = BlurredPicture()
    private val level get() = GlassLevel.current

    /** The backdrop's children redraw without a word to this view, so it draws again with every frame that changes. */
    private val redraw = ViewTreeObserver.OnPreDrawListener {
        if (backdrop?.isDirty == true || place?.isOld() == true) invalidate()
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
        picture.forget()
        super.onDetachedFromWindow()
    }

    override fun onDraw(canvas: Canvas) {
        if (paneAlpha <= 0f || clarity >= 1f || width == 0 || height == 0) return
        val place = place?.takeIf { backdrop?.isAttachedToWindow == true }
        place?.update()
        if (place?.isInWindow == false) return
        val level = level
        // A blur the processor made stays as rough as it is, and a solid color hides: those can only fade, and late.
        val late = min((1 - clarity) / FADE, 1f)
        var isClear = false
        val blurred = place != null && when {
            level == GlassLevel.SOLID || style.isOpaque -> false
            level != GlassLevel.PICTURE && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && canvas.isHardwareAccelerated ->
                drawNode(canvas, place, level == GlassLevel.LENS).also { isClear = it }
            else -> true.also { picture.draw(canvas, place, dp(style.blur), paneAlpha * late, style.tone) }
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
    private fun drawNode(canvas: Canvas, place: PlaceOver, withLens: Boolean): Boolean {
        val small = small ?: return false
        val bends = withLens && style.lens > 0f
        val size = width.toLong() shl 32 or height.toLong()
        if (!hasEffect || effectSize != size || effectHasLens != bends) {
            hasEffect = true
            effectSize = size
            effectHasLens = bends
            small.alpha = 1f
            small.setBlur(dp(if (bends) style.lensBlur else style.blur * (1 - clarity)), ::makeBlur)
            if (bends && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                rect.set(0f, 0f, width.toFloat(), height.toFloat())
                lens.setRenderEffect(GlassLens.effect(rect, topRadius, dp(style.lens), light = 0.12f))
            }
        }
        if (!bends) {
            if (!small.record(width, height, place::drawBehind)) return false
            small.alpha = paneAlpha
            small.draw(canvas)
            return true
        }
        lens.setPosition(0, 0, width, height)
        lens.alpha = paneAlpha
        val recording = lens.beginRecording()
        val isDrawn = try {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && row?.draw(recording, this) == true ||
                small.record(width, height, place::drawBehind).also { if (it) small.draw(recording) }
        } finally {
            lens.endRecording()
        }
        if (isDrawn) canvas.drawRenderNode(lens)
        return isDrawn
    }

    @RequiresApi(Build.VERSION_CODES.S)
    internal fun makeBlur(radius: Float): RenderEffect {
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

    private companion object {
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
