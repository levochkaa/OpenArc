package com.levochkaa.openarc.ui.kit

import android.graphics.RectF
import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.os.Build
import androidx.annotation.RequiresApi
import kotlin.math.min

/**
 * The bend of a flat pane with a rounded rim. Over the flat middle one looks straight through; over the rim the surface
 * leans more and more, a ray into it turns by Snell's law, and what shows there lies further toward the middle.
 */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
internal object GlassLens {
    /** How far a ray goes on after a pane's surface, counted in widths of the rim. */
    const val DEEP = 4.5f

    /** The same for glass that lies right on what it shows, so words under it stay words. */
    const val CLOSE = 0.9f

    /** The rim takes no more of a small pane than this share of its shorter side. */
    private const val WIDEST_RIM = 0.22f

    /**
     * The pane is [box] with corners of [radius], and its rim is [rim] wide, all in pixels. [light] brightens the rim
     * where it faces up or down. Nothing is drawn outside.
     */
    fun effect(box: RectF, radius: Float, rim: Float, reach: Float = DEEP, light: Float = 0f): RenderEffect {
        val width = min(rim, min(box.width(), box.height()) * WIDEST_RIM).coerceAtLeast(1f)
        val shader = shader.apply {
            setFloatUniform("box", box.left, box.top, box.right, box.bottom)
            setFloatUniform("radius", min(radius, min(box.width(), box.height()) / 2))
            setFloatUniform("rim", width)
            setFloatUniform("reach", width * reach)
            setFloatUniform("light", light)
        }
        return RenderEffect.createRuntimeShaderEffect(shader, "content")
    }

    /** An effect keeps the values it was made with. Another shader would be compiled again, in every frame a pane changes its size. */
    private val shader by lazy { RuntimeShader(SHADER) }

    private const val SHADER = """
        uniform shader content;
        uniform float4 box;
        uniform float radius;
        uniform float rim;
        uniform float reach;
        uniform float light;

        const float GLASS = 1.5;

        half4 main(float2 at) {
            float2 away = at - (box.xy + box.zw) * 0.5;
            float2 corner = abs(away) - (box.zw - box.xy) * 0.5 + radius;
            float depth = radius - length(max(corner, 0.0)) - min(max(corner.x, corner.y), 0.0);
            if (depth < -1.0) return half4(0.0);
            // The sine of the surface's lean: none where the rim starts, upright at the very edge.
            float lean = clamp(1.0 - depth / rim, 0.0, 1.0);
            if (lean == 0.0) return content.eval(at);
            float2 out_ = corner.x > 0.0 && corner.y > 0.0
                ? normalize(corner)
                : (corner.x > corner.y ? float2(1.0, 0.0) : float2(0.0, 1.0));
            out_ *= sign(away);
            float turn = tan(asin(lean) - asin(lean / GLASS));
            float2 from = clamp(at - out_ * turn * reach, box.xy + 0.5, box.zw - 0.5);
            half4 color = content.eval(from);
            color.rgb += half(light * lean * lean * lean * out_.y * out_.y) * color.a;
            return color;
        }
    """
}
