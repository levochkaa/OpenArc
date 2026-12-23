package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Outline
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import android.view.View
import android.view.ViewOutlineProvider
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import androidx.annotation.RequiresApi
import androidx.core.graphics.withSave
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.roundToInt

/** How a glass surface looks. Lengths are dp. */
data class GlassStyle(
    /** Laid over the blur; its alpha is what the glass hides. */
    val tint: Int,
    /** The tint at the bottom edge, when it thins out toward it. */
    val bottomTint: Int = tint,
    /** Stands in for the glass where nothing is blurred: opaque or nearly. */
    val solid: Int,
    val blur: Float = 24f,
    /** More than 1 keeps the colors behind lively under the tint. */
    val saturation: Float = 1.6f,
    /** Bends what is behind along the edge, as a thick pane does; 0 for a flat material. */
    val lens: Float = 0f,
    val edge: Int = Color.TRANSPARENT,
) {
    companion object {
        /** The bottom bar over a light and a dark page. */
        val barLight = GlassStyle(0x99F8F8F8.toInt(), 0x66F8F8F8, solid = 0xF2F6F6F6.toInt(), blur = 20f)
        val barDark = GlassStyle(0x99161616.toInt(), solid = 0xF21C1C1E.toInt(), blur = 20f)

        /** Search, the page menu and what else rises out of the bar: always dark. */
        val panel = GlassStyle(0x8C101012.toInt(), solid = 0xF51C1C1E.toInt(), blur = 32f)

        /** Floating controls. */
        val floatingLight =
            GlassStyle(0xB3FAFAFA.toInt(), solid = 0xFAF8F8F8.toInt(), blur = 24f, lens = 10f, edge = 0x59FFFFFF)
        val floatingDark =
            GlassStyle(0xA6262628.toInt(), solid = 0xFA2C2C2E.toInt(), blur = 24f, lens = 10f, edge = 0x2EFFFFFF)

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
        /** Null is [best]. */
        var override: GlassLevel? = null

        val current: GlassLevel get() = override ?: best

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
 * blurred. A page the window's compositor draws, outside the view tree, gives its picture through [pagePicture].
 */
class GlassBackdrop(context: Context) : FrameLayout(context) {
    /** Draws the page's part of the backdrop, scaled, into a canvas the size of this view; false when it cannot. */
    var pagePicture: ((Canvas) -> Boolean)? = null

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

    internal fun drawPicture(canvas: Canvas) {
        isDrawingPicture = true
        try {
            background?.draw(canvas)
            pagePicture?.invoke(canvas)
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
            effect = null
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

    /** Pixels, one for all corners or top left, top right, bottom right, bottom left. */
    var topRadius = 0f
        private set
    var bottomRadius = 0f
        private set

    /** What is behind, small and blurred, and the pane that bends it. */
    private val node = RenderNode("glass")
    private val lens = RenderNode("lens")
    private var effect: RenderEffect? = null
    private var effectSize = 0L
    private var effectHasLens = false
    private val tint = Paint()
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val shape = Path()
    private val rect = RectF()
    private val here = IntArray(2)
    private val there = IntArray(2)
    private var picture: Bitmap? = null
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
        effect = null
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
        if (paneAlpha <= 0f || width == 0 || height == 0) return
        val source = backdrop
        val level = level
        val blurred = source != null && source.isAttachedToWindow && when {
            level == GlassLevel.SOLID -> false
            level != GlassLevel.PICTURE && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && canvas.isHardwareAccelerated ->
                drawNode(canvas, source, level == GlassLevel.LENS)
            else -> drawPicture(canvas, source)
        }
        drawTint(canvas, if (blurred) style.tint else style.solid, if (blurred) style.bottomTint else style.solid)
        if (style.edge != Color.TRANSPARENT) {
            edge.strokeWidth = max(1f, dp(0.7f))
            edge.color = style.edge
            edge.alpha = (Color.alpha(style.edge) * paneAlpha).roundToInt()
            val inset = edge.strokeWidth / 2
            rect.set(inset, inset, width - inset, height - inset)
            canvas.drawRoundRect(rect, topRadius, topRadius, edge)
        }
    }

    private fun drawTint(canvas: Canvas, top: Int, bottom: Int) {
        tint.shader = if (top == bottom) null else {
            LinearGradient(0f, height - dp(76f), 0f, height.toFloat(), top, bottom, Shader.TileMode.CLAMP)
        }
        tint.color = if (top == bottom) top else Color.BLACK
        tint.alpha = ((if (top == bottom) Color.alpha(top) else 255) * paneAlpha).roundToInt()
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), tint)
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun drawNode(canvas: Canvas, source: GlassBackdrop, withLens: Boolean): Boolean {
        val bends = withLens && style.lens > 0f
        val size = width.toLong() shl 32 or height.toLong()
        if (effect == null || effectSize != size || effectHasLens != bends) {
            effect = makeBlur().also(node::setRenderEffect)
            effectSize = size
            effectHasLens = bends
            if (bends && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) lens.setRenderEffect(makeLens())
        }
        // Blurred at a quarter of the size: nothing sharp is left to lose, and most of the work goes.
        node.setPosition(0, 0, ceil(width / SHRINK).toInt(), ceil(height / SHRINK).toInt())
        getLocationInWindow(here)
        source.getLocationInWindow(there)
        val recording = node.beginRecording()
        val isDrawn = try {
            recording.drawColor(Palette.of(context).background)
            recording.scale(1 / SHRINK, 1 / SHRINK)
            recording.translate((there[0] - here[0]).toFloat(), (there[1] - here[1]).toFloat())
            source.drawNode(recording)
        } finally {
            node.endRecording()
        }
        if (!isDrawn) return false
        node.alpha = if (bends) 1f else paneAlpha
        if (bends) {
            lens.setPosition(0, 0, width, height)
            lens.alpha = paneAlpha
            lens.beginRecording().drawBlurred()
            lens.endRecording()
            canvas.drawRenderNode(lens)
        } else {
            canvas.drawBlurred()
        }
        return true
    }

    private fun Canvas.drawBlurred() = withSave {
        scale(SHRINK, SHRINK)
        drawRenderNode(node)
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun makeBlur(): RenderEffect {
        val radius = dp(style.blur) / SHRINK
        val matrix = android.graphics.ColorMatrix().apply { setSaturation(style.saturation) }
        val blur = RenderEffect.createBlurEffect(radius, radius, Shader.TileMode.MIRROR)
        return RenderEffect.createColorFilterEffect(android.graphics.ColorMatrixColorFilter(matrix), blur)
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun makeLens(): RenderEffect {
        val shader = RuntimeShader(LENS).apply {
            setFloatUniform("size", width.toFloat(), height.toFloat())
            setFloatUniform("radius", topRadius)
            setFloatUniform("depth", dp(style.lens))
        }
        return RenderEffect.createRuntimeShaderEffect(shader, "content")
    }

    /** For Android 11 and older, and for a picture of the window: an eighth of the size, blurred on the processor. */
    private fun drawPicture(canvas: Canvas, source: GlassBackdrop): Boolean {
        val w = max(1, width / PICTURE_SCALE)
        val h = max(1, height / PICTURE_SCALE)
        val bitmap = picture?.takeIf { it.width == w && it.height == h }
            ?: Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { picture = it }
        getLocationInWindow(here)
        source.getLocationInWindow(there)
        val small = Canvas(bitmap)
        small.drawColor(Palette.of(context).background)
        small.scale(w / width.toFloat(), h / height.toFloat())
        small.translate((there[0] - here[0]).toFloat(), (there[1] - here[1]).toFloat())
        source.drawPicture(small)
        blur(bitmap, max(1, (dp(style.blur) / PICTURE_SCALE).roundToInt()))
        paint.alpha = (255 * paneAlpha).roundToInt()
        rect.set(0f, 0f, width.toFloat(), height.toFloat())
        canvas.drawBitmap(bitmap, null, rect, paint)
        return true
    }

    private val paint = Paint(Paint.FILTER_BITMAP_FLAG).apply { blendMode = BlendMode.SRC_OVER }

    private companion object {
        const val PICTURE_SCALE = 8
        const val SHRINK = 4f

        /** Near the edge the pane samples from further in, more the closer to the rim. */
        const val LENS = """
            uniform shader content;
            uniform float2 size;
            uniform float radius;
            uniform float depth;

            half4 main(float2 at) {
                float2 middle = size * 0.5;
                float2 away = at - middle;
                float2 corner = abs(away) - middle + radius;
                float outside = length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
                float rim = clamp(1.0 + outside / depth, 0.0, 1.0);
                if (rim == 0.0) return content.eval(at);
                float2 normal = corner.x > 0.0 && corner.y > 0.0
                    ? normalize(corner)
                    : (corner.x > corner.y ? float2(1.0, 0.0) : float2(0.0, 1.0));
                normal *= sign(away);
                half4 color = content.eval(at - normal * rim * rim * depth * 1.6);
                color.rgb += half(0.10 * rim * rim * rim) * color.a;
                return color;
            }
        """
    }
}

/** Three box blurs in each direction, close to a Gaussian. Opaque pixels only. */
internal fun blur(bitmap: Bitmap, radius: Int) {
    val width = bitmap.width
    val height = bitmap.height
    var from = IntArray(width * height)
    var to = IntArray(width * height)
    bitmap.getPixels(from, 0, width, 0, 0, width, height)
    val pass = max(1, radius / 2)
    repeat(3) {
        boxBlur(from, to, width, height, pass)
        boxBlur(to, from, height, width, pass)
    }
    bitmap.setPixels(from, 0, width, 0, 0, width, height)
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
