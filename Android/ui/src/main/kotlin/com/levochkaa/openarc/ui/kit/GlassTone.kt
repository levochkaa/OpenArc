package com.levochkaa.openarc.ui.kit

import android.graphics.ColorMatrix
import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.os.Build
import androidx.annotation.RequiresApi

/**
 * Glass that takes the brightness behind it down along a curve and the color by [chroma] alone, as iOS's thick materials
 * do. A tint dulls both alike: under one dark enough to read on, a red page is as gray as a white one.
 *
 * The brightness that comes out for y, both 0 to 1, is c0 + c1 y + c2 y² + c3 y³.
 */
data class GlassTone(val c0: Float, val c1: Float, val c2: Float, val c3: Float, val chroma: Float) {
    fun brightness(y: Float): Float = c0 + y * (c1 + y * (c2 + y * c3))

    /** [clarity] is [GlassView.clarity]. */
    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    internal fun effect(clarity: Float): RenderEffect {
        val shader = RuntimeShader(SHADER).apply {
            setFloatUniform("curve", c0, c1, c2, c3)
            setFloatUniform("chroma", chroma)
            setFloatUniform("clarity", clarity)
        }
        return RenderEffect.createRuntimeShaderEffect(shader, "content")
    }

    /** Where there are no shaders: a line that meets the curve on a dark page and on a white one. Middle grays are darker. */
    internal fun matrix(clarity: Float = 0f): ColorMatrix {
        val slope = (brightness(1f) - brightness(DARK_PAGE)) / (1 - DARK_PAGE)
        val offset = lerp(brightness(1f) - slope, 0f, clarity) * 255
        val gray = lerp(slope - chroma, 0f, clarity)
        val own = lerp(chroma, 1f, clarity)
        val r = RED * gray
        val g = GREEN * gray
        val b = BLUE * gray
        return ColorMatrix(
            floatArrayOf(
                r + own, g, b, 0f, offset,
                r, g + own, b, 0f, offset,
                r, g, b + own, 0f, offset,
                0f, 0f, 0f, 1f, 0f,
            ),
        )
    }

    private companion object {
        const val DARK_PAGE = 0.125f
        const val RED = 0.2126f
        const val GREEN = 0.7152f
        const val BLUE = 0.0722f

        const val SHADER = """
            uniform shader content;
            uniform float4 curve;
            uniform float chroma;
            uniform float clarity;

            half4 main(float2 at) {
                float4 color = content.eval(at);
                float y = dot(color.rgb, float3($RED, $GREEN, $BLUE));
                float tone = curve.x + y * (curve.y + y * (curve.z + y * curve.w));
                float3 toned = clamp(tone + chroma * (color.rgb - y), 0.0, 1.0);
                return half4(half3(mix(toned, color.rgb, clarity)), 1.0);
            }
        """
    }
}
