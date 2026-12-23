package com.levochkaa.openarc.ui.ai

import android.app.Activity
import android.view.View
import android.view.View.MeasureSpec
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class HtmlPreviewViewTest {
    @Test
    fun `any number in a style still lays out`() {
        val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        for (number in listOf("9".repeat(60), "2147483648", "99999999", "-99999999", "1e99", "-50")) {
            val styles = listOf(
                "display:grid;grid-template-columns:repeat($number, 1fr);gap:${number}px", "display:flex;gap:${number}px",
                "width:${number}px;height:${number}px", "width:$number%;max-width:${number}rem", "flex:$number 1 0", "flex-grow:$number",
                "font-size:${number}px;font-weight:$number", "padding:${number}px;margin:${number}px;border-radius:${number}px",
                "border:${number}px solid rgba($number, $number, 0, $number)",
            )
            val html = styles.joinToString("") { "<div style='$it'><div style='$it'>one</div><p>two</p></div>" }
            val view = checkNotNull(HtmlPreview.view(activity, "<div style='display:flex'>$html</div>$html") {})
            view.measure(MeasureSpec.makeMeasureSpec(400, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
            view.layout(0, 0, view.measuredWidth, view.measuredHeight)
            assertEquals(number, 400, view.width)
            assertTrue(number, view.height in 1..View.MEASURED_SIZE_MASK)
        }
    }
}
