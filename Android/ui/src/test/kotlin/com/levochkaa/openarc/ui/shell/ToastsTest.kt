package com.levochkaa.openarc.ui.shell

import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w411dp-h914dp")
class ToastsTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val window = WindowView(activity, emptyFlow()).also(activity::setContentView)

    @Test
    fun `a toast goes up with what opens under it and never comes down`() {
        val toast = ToastView(activity, "Copied URL", null, null)
        window.addView(toast, FrameLayout.LayoutParams(-2, -2).apply { bottomMargin = 100 })
        fun bottom() = (toast.layoutParams as ViewGroup.MarginLayoutParams).bottomMargin
        toast.rise(700)
        assertEquals(700, bottom())
        // It starts from where it was and glides to its new place.
        assertTrue("${toast.translationY}", toast.translationY >= 600)
        toast.rise(100)
        assertEquals(700, bottom())
        toast.hide()
        toast.rise(900)
        assertEquals("one on its way out stays there", 700, bottom())
    }

    @Test
    fun `a download's toast is one card with its two lines together`() {
        val toasts = DownloadToasts(activity, {}, {})
        window.addView(toasts, FrameLayout.LayoutParams(-2, -2))
        toasts.show(listOf(Download("1", "report.pdf", "https://example.com/report.pdf", status = Download.Status.COMPLETED)))
        toasts.measure(exactly(activity.dp(411)), View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED))
        toasts.layout(0, 0, toasts.measuredWidth, toasts.measuredHeight)
        assertEquals(1, toasts.count)
        val (title, subtitle) = texts(toasts)
        assertEquals("report.pdf", title.text.toString())
        assertEquals(title.bottom, subtitle.top)
        assertTrue(!title.includeFontPadding && !subtitle.includeFontPadding)
    }

    private fun exactly(size: Int) = View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY)

    private fun texts(view: View): List<TextView> = when (view) {
        is TextView -> listOf(view)
        is ViewGroup -> List(view.childCount) { texts(view.getChildAt(it)) }.flatten()
        else -> emptyList()
    }
}
