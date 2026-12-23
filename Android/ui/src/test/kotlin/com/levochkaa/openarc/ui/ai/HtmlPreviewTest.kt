package com.levochkaa.openarc.ui.ai

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class HtmlPreviewTest {
    private fun HtmlTag.text(): String = children.joinToString("") { if (it is HtmlTag) it.text() else it as String }

    @Test
    fun scriptsAndStyleSheetsAreLeftOut() {
        val root = checkNotNull(HtmlPreview.parse("<style>p{}</style><p>a &lt;b&gt;</p><script>if (1 < 2) x('</p>')</script><p>c</p>"))
        assertEquals("a <b>c", root.text())
    }

    @Test
    fun brokenMarkupStillReads() {
        val root = checkNotNull(HtmlPreview.parse("<ul><li>one<li>two</ul></div></p>tail 1 < 2 <div style='color:red"))
        assertEquals("onetwotail 1 < 2 ", root.text())
        assertEquals(2, (root.children.first() as HtmlTag).children.size)
        assertNull(HtmlPreview.parse("<div><img src=x></div>"))
        assertNotNull(HtmlPreview.parse("<div>".repeat(500) + "deep"))
        assertNull(HtmlPreview.parse("<b>x</b>".repeat(5000)))
    }

    @Test
    fun onlyWebLinksStay() {
        val root = checkNotNull(HtmlPreview.parse("<a href=\"javascript:x()\">a</a><a href='https://a.example/?a=1&amp;b=2'>b</a>"))
        assertEquals(listOf(null, "https://a.example/?a=1&b=2"), root.children.map { (it as HtmlTag).link })
    }

    @Test
    fun stylesRead() {
        val root = checkNotNull(HtmlPreview.parse("""<p style="color: #FFF; background:url(x);margin:4px auto !important">x</p>"""))
        assertEquals("4px auto", (root.children.single() as HtmlTag).style["margin"])
        assertEquals(0xFFFFFFFF.toInt(), HtmlPreview.color("#fff"))
        assertEquals(0x80102030.toInt(), HtmlPreview.color("rgba(16, 32, 48, .5)"))
        assertEquals(0xFFDDDDDD.toInt(), HtmlPreview.color("1px solid #ddd"))
        assertEquals(0xFF112233.toInt(), HtmlPreview.color("linear-gradient(90deg, #112233, #fff)"))
        assertNull(HtmlPreview.color("inherit"))
        assertEquals(24f, HtmlPreview.length("1.5rem"))
        assertNull(HtmlPreview.length("50%"))
        assertEquals(3, HtmlPreview.columns("repeat(3, 1fr)"))
        assertEquals(2, HtmlPreview.columns("1fr 2fr"))
    }

    @Test
    fun hugeNumbersAreBounded() {
        val huge = "9".repeat(60)
        assertEquals(12, HtmlPreview.columns("repeat($huge, 1fr)"))
        assertEquals(12, HtmlPreview.columns("repeat(2147483648, 1fr)"))
        assertNull(HtmlPreview.length("${huge}px"))
        assertEquals(10_000f, HtmlPreview.length("99999999px"))
        assertEquals(-10_000f, HtmlPreview.length("-99999999em"))
        assertNull(HtmlPreview.number("1e99"))
        assertNull(HtmlPreview.color("rgb($huge, 0, 0)"))
    }
}
