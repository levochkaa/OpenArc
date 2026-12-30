package com.levochkaa.openarc.ui.system

import android.app.Application
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import androidx.core.graphics.createBitmap
import androidx.core.graphics.get
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class HomeIconTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()

    private fun icon(draw: Canvas.() -> Unit): Bitmap = createBitmap(192, 192).also { Canvas(it).draw() }

    @Test
    fun `an icon that fills its square goes on to the launcher's edge`() {
        val square = icon { drawColor(Color.BLUE) }
        assertEquals(Color.BLUE, HomeIcon.edgeColor(square))
        assertEquals(Color.BLUE, HomeIcon.app(context, square)[0, 0])
    }

    @Test
    fun `an icon with a shape of its own stands on white`() {
        val round = icon { drawCircle(96f, 96f, 96f, Paint().apply { color = Color.RED }) }
        assertNull(HomeIcon.edgeColor(round))
        val drawn = HomeIcon.app(context, round)
        assertEquals(Color.WHITE, drawn[0, 0])
        assertEquals(Color.RED, drawn[drawn.width / 2, drawn.height / 2])
    }

    @Test
    fun `the smallest picture is read too`() {
        assertEquals(Color.GREEN, HomeIcon.edgeColor(createBitmap(1, 1).apply { eraseColor(Color.GREEN) }))
    }
}
