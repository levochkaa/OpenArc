package com.levochkaa.openarc.ui.shell

import com.levochkaa.openarc.engine.PageState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PageLookTest {
    private val dark = 0xFF1F2125.toInt()
    private val light = 0xFFFFFFFF.toInt()

    @Test
    fun `a dark section keeps the bar dark whatever photo its last picture shows there`() {
        assertEquals(true, PageState(bottomColor = dark, backgroundColor = light).isBarDark { false })
        assertEquals(false, PageState(bottomColor = light, backgroundColor = dark).isBarDark { true })
        assertEquals("over a dark footer", true, PageState(pinnedBottomColor = dark, bottomColor = light).isBarDark())
    }

    @Test
    fun `a page that has not told its section goes by its picture and then its background`() {
        assertEquals(true, PageState(backgroundColor = light).isBarDark { true })
        assertEquals(false, PageState(backgroundColor = light).isBarDark())
        assertNull(PageState().isBarDark())
    }
}
