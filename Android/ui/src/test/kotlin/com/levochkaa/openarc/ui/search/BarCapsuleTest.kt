package com.levochkaa.openarc.ui.search

import android.content.Context
import android.graphics.RectF
import android.view.View
import android.widget.FrameLayout
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class BarCapsuleTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val capsule = BarCapsule(context).also { FrameLayout(context).addView(it) }

    private fun stand(width: Int) {
        val exactly = { size: Int -> View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY) }
        capsule.measure(exactly(width - 32), exactly(48))
        capsule.layout(16, 10, width - 16, 58)
    }

    @Test
    fun `a field opened on one width closes into the bar of the other`() {
        val wide = RectF(700f, 300f, 748f, 348f)
        val narrow = RectF(330f, 700f, 378f, 748f)
        stand(800)
        capsule.setCapsule(wide, isBarDark = false)
        capsule.setShare(1f, 0f)
        assertEquals(RectF(0f, 0f, 768f, 48f), capsule.frame)

        stand(400)
        capsule.moveCapsule(narrow)
        assertEquals(RectF(0f, 0f, 368f, 48f), capsule.frame)
        capsule.setShare(0f, 1f)
        assertEquals(RectF(314f, 690f, 362f, 738f), capsule.frame)
    }

    @Test
    fun `a turn while the field closes moves its end at once`() {
        stand(400)
        capsule.setCapsule(RectF(700f, 300f, 748f, 348f), isBarDark = false)
        capsule.setShare(0f, 1f)
        capsule.moveCapsule(RectF(330f, 700f, 378f, 748f))
        assertEquals(RectF(314f, 690f, 362f, 738f), capsule.frame)
    }
}
