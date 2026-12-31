package com.levochkaa.openarc.ui.shell

import android.graphics.Color
import com.levochkaa.openarc.ui.kit.GlassStyle

internal fun mix(from: Int, to: Int, share: Float): Int = when {
    share <= 0f -> from
    share >= 1f -> to
    else -> Color.argb(
        channel(Color.alpha(from), Color.alpha(to), share), channel(Color.red(from), Color.red(to), share),
        channel(Color.green(from), Color.green(to), share), channel(Color.blue(from), Color.blue(to), share),
    )
}

/** The fill turns to [other]'s. The rest stays: a changed blur makes the glass's effect again, and who draws a rim mixes it. */
internal fun GlassStyle.toward(other: GlassStyle, share: Float): GlassStyle = copy(
    tint = mix(tint, other.tint, share), bottomTint = mix(bottomTint, other.bottomTint, share), solid = mix(solid, other.solid, share),
)

private fun channel(from: Int, to: Int, share: Float) = (from + (to - from) * share + 0.5f).toInt()
