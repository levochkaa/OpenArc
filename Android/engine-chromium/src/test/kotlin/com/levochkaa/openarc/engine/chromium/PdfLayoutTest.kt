package com.levochkaa.openarc.engine.chromium

import org.junit.Assert.assertEquals
import org.junit.Test

class PdfLayoutTest {
    private val layout = PdfLayout(3, gap = 10f).apply {
        setWidth(100)
        setSize(0, PdfPageSize(200, 400))
    }

    @Test
    fun `a page of unknown size takes the shape of a known one`() {
        assertEquals(0f, layout.top(0))
        assertEquals(200f, layout.bottom(0))
        assertEquals(210f, layout.top(1))
        assertEquals(410f, layout.bottom(1))
        assertEquals(630f, layout.height)
    }

    @Test
    fun `finds the page at a height and the one above a gap`() {
        assertEquals(0, layout.page(0f))
        assertEquals(0, layout.page(199f))
        assertEquals(0, layout.page(205f))
        assertEquals(1, layout.page(210f))
        assertEquals(2, layout.page(9_999f))
        assertEquals(0, layout.page(-5f))
    }

    @Test
    fun `the same line stays in place when a page above gets its size`() {
        val anchor = layout.anchor(310f)
        layout.setSize(0, PdfPageSize(200, 100))
        assertEquals(50f, layout.bottom(0))
        // Page 1 has no size of its own and follows the first one's.
        assertEquals(1, anchor.first)
        assertEquals(layout.top(1) + (layout.bottom(1) - layout.top(1)) / 2, layout.position(anchor))
    }

    @Test
    fun `a file with one page`() {
        val single = PdfLayout(1, gap = 10f).apply { setWidth(100) }
        assertEquals(0, single.page(50f))
        assertEquals(100f * 297 / 210 + 10, single.height)
    }
}
