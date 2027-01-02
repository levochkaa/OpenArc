package com.levochkaa.openarc.ui.kit

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import android.view.View
import android.view.ViewTreeObserver
import androidx.annotation.RequiresApi

/**
 * A blur of [backdrop] whose strength changes along its height: up to three [steps] that fade into each other, the
 * weakest first, with [strength] of it showing and a [wash] of color over it.
 *
 * It is drawn again with every frame of a page that scrolls, and what it costs the phone's graphics the page loses in
 * frames. So from Android 13 on a shader blurs one small picture, each row by what the steps come to there. Before that
 * every step is a blur of its own, which a layer of full size fades.
 */
@SuppressLint("ViewConstructor")
internal open class GradedBlur(
    context: Context,
    private val backdrop: GlassBackdrop,
    private val steps: List<Step>,
    wash: Wash = Wash(Color.TRANSPARENT, 0f, 1f),
    private val strength: Float = 1f,
) : View(context) {
    /** [blur] in dp. It is gone at [from] and whole at [to], in parts of the height. */
    class Step(val blur: Float, val from: Float, val to: Float)

    /** A color that is gone at [from] and whole at [to]. */
    data class Wash(val color: Int, val from: Float, val to: Float)

    var wash = wash
        set(value) {
            if (field == value) return
            field = value
            shade()
        }

    private val place = PlaceOver(this, backdrop)
    private val shaded = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) SmallPicture() else null

    // Before Android 13, and in a picture of the window.
    private val blurred = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && shaded == null) steps.map { SmallPicture() } else null
    private val pictures = steps.map { BlurredPicture() }
    private val fades = steps.map { Paint().apply { blendMode = BlendMode.DST_IN } }
    private val washing = Paint()

    private val redraw = ViewTreeObserver.OnPreDrawListener {
        if (backdrop.isDirty || place.isOld()) invalidate()
        true
    }

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        backdrop.add(this)
        viewTreeObserver.addOnPreDrawListener(redraw)
    }

    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnPreDrawListener(redraw)
        backdrop.remove(this)
        pictures.forEach(BlurredPicture::forget)
        super.onDetachedFromWindow()
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        for ((step, fade) in steps.zip(fades)) fade.shader = gradient(Color.BLACK, step.from, step.to)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            blurred?.zip(steps) { small, step ->
                small.setBlur(dp(step.blur)) { RenderEffect.createBlurEffect(it, it, Shader.TileMode.MIRROR) }
            }
        }
        shade()
    }

    private fun gradient(color: Int, from: Float, to: Float) =
        LinearGradient(0f, height * from, 0f, height * to, color and 0xFFFFFF, color, Shader.TileMode.CLAMP)

    private fun shade() {
        if (width == 0 || height == 0) return
        washing.shader = gradient(wash.color, wash.from, wash.to)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) shaded?.let(::setShader)
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        if (width == 0 || height == 0) return
        place.update()
        if (!place.isInWindow) return
        val level = GlassLevel.current
        if (level != GlassLevel.SOLID && backdrop.isAttachedToWindow) {
            val isByGraphics = level != GlassLevel.PICTURE && canvas.isHardwareAccelerated
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && isByGraphics && shaded != null) {
                if (shaded.record(width, height, place::drawBehind)) return shaded.draw(canvas)
            } else {
                for (index in steps.indices) drawStep(canvas, index, isByGraphics)
            }
        }
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), washing)
    }

    private fun drawStep(canvas: Canvas, index: Int, isByGraphics: Boolean) {
        val layer = canvas.saveLayerAlpha(0f, 0f, width.toFloat(), height.toFloat(), (strength * 255).toInt())
        val small = blurred?.get(index)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && isByGraphics && small != null) {
            if (small.record(width, height, place::drawBehind)) small.draw(canvas)
        } else {
            pictures[index].draw(canvas, place, dp(steps[index].blur))
        }
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), fades[index])
        canvas.restoreToCount(layer)
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun setShader(small: SmallPicture) {
        val deviations = steps.map { SmallPicture.deviation(dp(it.blur)) }
        var shrink = 1
        while (deviations.max() / shrink > WIDEST) shrink *= 2
        val shader = shader.apply { setUniforms(shrink, deviations) }
        // An effect keeps the values it was made with.
        fun blur(x: Float, y: Float) = RenderEffect.createRuntimeShaderEffect(shader.apply { setFloatUniform("along", x, y) }, "content")
        small.setEffect(shrink, RenderEffect.createChainEffect(blur(0f, 1f), blur(1f, 0f)))
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun RuntimeShader.setUniforms(shrink: Int, deviations: List<Float>) {
        // A step there is none of begins below the view.
        fun setSteps(name: String, none: Float, value: (Int) -> Float) {
            val (first, second, third) = List(3) { if (it < steps.size) value(it) else none }
            setFloatUniform(name, first, second, third)
        }
        setFloatUniform("size", ((width + shrink - 1) / shrink).toFloat(), ((height + shrink - 1) / shrink).toFloat())
        setFloatUniform("height", height / shrink.toFloat())
        setSteps("from", 2f) { steps[it].from }
        setSteps("to", 3f) { steps[it].to }
        setSteps("variances", 0f) { deviations[it] * deviations[it] / (shrink * shrink) }
        setFloatUniform("strength", strength)
        val alpha = Color.alpha(wash.color) / 255f
        fun part(value: Int) = value / 255f * alpha
        setFloatUniform("wash", part(Color.red(wash.color)), part(Color.green(wash.color)), part(Color.blue(wash.color)), alpha)
        setFloatUniform("washed", wash.from, wash.to)
    }

    private companion object {
        /** The widest blur, as a deviation in pixels of the small picture, that the shader's samples reach across. */
        const val WIDEST = 7.5f

        /** One for all: the bar's wash changes in every frame as it turns dark, and each new shader is compiled. */
        @get:RequiresApi(Build.VERSION_CODES.TIRAMISU)
        val shader by lazy { RuntimeShader(SHADER) }

        /** Blurs [along] one direction. Downward, which comes second, it also fades. */
        const val SHADER = """
            uniform shader content;
            uniform float2 size;
            uniform float height;
            uniform float2 along;
            uniform float3 from;
            uniform float3 to;
            uniform float3 variances;
            uniform float strength;
            uniform float4 wash;
            uniform float2 washed;

            // Mirrored past the edges, where there is nothing.
            half4 at(float2 p) {
                return content.eval(clamp(size - abs(size - abs(p)), float2(0.5), size - 0.5));
            }

            half4 main(float2 p) {
                float y = p.y / height;
                float3 whole = clamp((y - from) / (to - from), 0.0, 1.0);
                // What each step shows under those over it.
                float3 share = whole * float3((1.0 - whole.y) * (1.0 - whole.z), 1.0 - whole.z, 1.0);
                float all = share.x + share.y + share.z;
                float variance = max(dot(share, variances) / max(all, 0.001), 0.05);
                half4 color = at(p);
                float total = 1.0;
                // The system reads the nearest pixel, so steps that are not whole would leave stripes.
                // Past this a sample weighs a twentieth, as the widest blur's last one does.
                float reach = 2.4 * sqrt(variance);
                for (int i = 1; i <= 18; i++) {
                    float off = float(i);
                    if (off >= reach + 1.0) break;
                    float weight = exp(-off * off / (2.0 * variance));
                    color += half4(at(p + along * off) + at(p - along * off)) * half(weight);
                    total += 2.0 * weight;
                }
                color /= half(total);
                if (along.x > 0.0) return color;
                color *= half(all * strength);
                half4 over = half4(wash * clamp((y - washed.x) / (washed.y - washed.x), 0.0, 1.0));
                return over + color * (1.0 - over.a);
            }
        """
    }
}
