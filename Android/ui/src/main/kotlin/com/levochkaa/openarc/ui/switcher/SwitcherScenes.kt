package com.levochkaa.openarc.ui.switcher

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Path
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.Shader
import android.os.Build
import androidx.core.graphics.createBitmap
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.Rehearsal
import com.levochkaa.openarc.ui.kit.SmallPicture

/** Every kind of drawing the tab switcher does on its way in and out, for a [Rehearsal]. */
internal class SwitcherScenes(context: Context) {
    private val density = context.resources.displayMetrics.density
    private val backdrop = AppBackdrop().apply { setBounds(0, 0, Rehearsal.WIDTH, Rehearsal.HEIGHT) }
    private val picture = createBitmap(270, 540).apply { eraseColor(Color.GRAY) }
    private val icon = createBitmap(48, 48).apply { eraseColor(Color.GRAY) }
    private val card = TabCard(TabEntry("", "OpenArc", "", isPrivate = true, isChat = false, isPinned = true), 0)
    private val painter = CardPainter(context).apply {
        pageWidth = Rehearsal.WIDTH.toFloat()
        pageHeight = Rehearsal.HEIGHT.toFloat()
        restingWidth = pageWidth / 2
    }

    private fun pose(change: Pose.() -> Unit = {}) = Pose().apply {
        x = Rehearsal.WIDTH / 2f
        y = Rehearsal.HEIGHT / 2f
        width = Rehearsal.WIDTH * 0.6f
        height = Rehearsal.HEIGHT * 0.6f
        radius = TabRow.RADIUS * density
        change()
    }

    /** The page's card down to the bar, no longer a round rectangle. */
    private val hole = Path().apply {
        val page = pose()
        addRoundRect(page.left, page.top, page.right, page.bottom, page.radius, page.radius, Path.Direction.CW)
        op(Path().apply { addRect(0f, 0f, pose().right, pose().y, Path.Direction.CW) }, Path.Op.INTERSECT)
    }

    private fun Canvas.card(pose: Pose) = painter.draw(this, card, pose, picture, icon)

    val all: List<(Canvas) -> Unit> = buildList {
        add { canvas ->
            backdrop.draw(canvas)
            canvas.card(pose())
        }
        add { canvas -> canvas.card(pose { dim = 0.2f; tile = 1f; cross = 1f }) }
        // Between the row and the bar's stack cards turn and fade, and the page's card is cut out of the older ones: each of
        // these together with the others is a kind of its own.
        for (isCut in listOf(false, true)) for (isFading in listOf(false, true)) add { canvas ->
            if (isCut) canvas.clipOutPath(hole)
            for (turn in floatArrayOf(0f, -19f)) canvas.card(pose {
                width *= 1.4f
                angle = turn
                alpha = if (isFading) 0.5f else 1f
                scale = 0.7f
                dim = 0.1f
                caption = 0.5f
            })
        }
        // One whose picture is not there.
        add { canvas -> painter.draw(canvas, card, pose { angle = 5f }, null, icon) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && GlassLevel.current <= GlassLevel.BLUR) {
            val base = RenderNode("tabs").apply { setPosition(0, 0, Rehearsal.WIDTH, Rehearsal.HEIGHT) }
            for (share in floatArrayOf(0.1f, 0.58f)) add { canvas ->
                base.beginRecording().card(pose())
                base.endRecording()
                val blurred = SmallPicture().apply {
                    setBlur(24 * density * share) { RenderEffect.createBlurEffect(it, it, Shader.TileMode.CLAMP) }
                    alpha = 0.9f
                }
                if (blurred.record(Rehearsal.WIDTH, Rehearsal.HEIGHT) { it.drawRenderNode(base).let { true } }) blurred.draw(canvas)
                canvas.drawColor(0x40000000)
            }
        }
    }
}
