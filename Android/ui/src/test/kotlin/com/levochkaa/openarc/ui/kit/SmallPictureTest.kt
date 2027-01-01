package com.levochkaa.openarc.ui.kit

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.HardwareRenderer
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.Shader
import android.hardware.HardwareBuffer
import android.media.ImageReader
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** What the system makes of [draw], effects included. */
internal fun drawnByTheSystem(size: Int, draw: (Canvas) -> Unit): Bitmap {
    val reader = ImageReader.newInstance(
        size, size, PixelFormat.RGBA_8888, 1, HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE or HardwareBuffer.USAGE_GPU_COLOR_OUTPUT,
    )
    val renderer = HardwareRenderer()
    val root = RenderNode("root").apply { setPosition(0, 0, size, size) }
    draw(root.beginRecording())
    root.endRecording()
    renderer.setSurface(reader.surface)
    renderer.setContentRoot(root)
    renderer.createRenderRequest().setWaitForPresent(true).syncAndDraw()
    val image = reader.acquireNextImage()
    val plane = image.planes[0]
    val bitmap = Bitmap.createBitmap(plane.rowStride / plane.pixelStride, size, Bitmap.Config.ARGB_8888)
    bitmap.copyPixelsFromBuffer(plane.buffer)
    image.close()
    renderer.destroy()
    return bitmap
}

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SmallPictureTest {
    @Test
    fun `lines behind a blur do not flicker as it moves over them`() {
        // A page is a picture by the time glass sees it. Its lines are as far apart as a coarse step reads it: such a step
        // would see all of them or none.
        val page = Bitmap.createBitmap(512, 560, Bitmap.Config.ARGB_8888)
        page.eraseColor(Color.BLACK)
        for (y in 0 until 560 step 16) Canvas(page).drawRect(0f, y.toFloat(), 512f, y + 2f, Paint().apply { color = Color.WHITE })
        val filter = Paint(Paint.FILTER_BITMAP_FLAG)
        val greens = (0 until 16).map { shift ->
            val small = SmallPicture()
            small.setBlur(110f) { RenderEffect.createBlurEffect(it, it, Shader.TileMode.MIRROR) }
            small.record(512, 512) { canvas -> canvas.drawBitmap(page, 0f, -shift.toFloat(), filter).let { true } }
            Color.green(drawnByTheSystem(512) { small.draw(it) }.getPixel(256, 256))
        }
        assertEquals("$greens", 32f, greens.average().toFloat(), 3f)
        assertTrue("$greens", greens.max() - greens.min() <= 2)
    }

    @Test
    fun `the system finds nothing left to make smaller and the blur stays as wide`() {
        for (radius in 1..300) {
            val shrink = SmallPicture.shrinkUnder(radius.toFloat())
            val small = SmallPicture.deviation(SmallPicture.radiusIn(radius.toFloat(), shrink))
            assertTrue("$radius", small <= 4.001f && (shrink == 1 || small > 2f))
            assertEquals("$radius", SmallPicture.deviation(radius.toFloat()), small * shrink, 0.01f)
        }
    }
}
