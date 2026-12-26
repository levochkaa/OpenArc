package com.levochkaa.openarc.ui.search

import android.content.Context
import android.view.KeyEvent
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SearchPanelTest {
    private val field = AddressField(ApplicationProvider.getApplicationContext<Context>())

    private fun type(text: String) {
        field.text.append(text)
        field.setSelection(field.length())
    }

    @Test
    fun `the filled-in part is not in the text until it is kept`() {
        type("app")
        field.showCompletion("le.com")
        assertEquals("app", field.typedText)
        type("l")
        assertNull(field.completion)
        assertEquals("appl", field.typedText)
        field.showCompletion("e.com")
        field.keepCompletion()
        assertEquals("apple.com", field.typedText)
    }

    @Test
    fun `delete takes only the filled-in part`() {
        type("app")
        field.showCompletion("le.com")
        field.text.delete(2, 3)
        assertNull(field.completion)
        assertEquals("app", field.typedText)
        assertTrue(field.lastEditDeleted)
        field.text.delete(2, 3)
        assertEquals("ap", field.typedText)
    }

    @Test
    fun `a keyboard that types a letter anew does not read as delete`() {
        var edits = 0
        val keyboard = checkNotNull(field.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
        type("l")
        field.showCompletion("ocalhost")
        field.onEdit = { edits++ }
        keyboard.beginBatchEdit()
        keyboard.deleteSurroundingText(1, 0)
        keyboard.commitText("lo", 1)
        keyboard.endBatchEdit()
        assertEquals("lo", field.typedText)
        assertFalse(field.lastEditDeleted)
        assertEquals(1, edits)
        field.showCompletion("calhost")
        keyboard.beginBatchEdit()
        keyboard.deleteSurroundingText(1, 0)
        keyboard.endBatchEdit()
        assertEquals("lo", field.typedText)
        assertNull(field.completion)
        assertTrue(field.lastEditDeleted)
    }

    @Test
    fun `the same text sent again after delete is not typing`() {
        type("loc")
        field.text.delete(2, 3)
        assertTrue(field.lastEditDeleted)
        var edits = 0
        field.onEdit = { edits++ }
        field.text.replace(0, 2, "lo")
        assertTrue(field.lastEditDeleted)
        assertEquals(0, edits)
    }

    @Test
    fun `go and a moved caret keep the filled-in part`() {
        var went = ""
        field.onGo = { went = field.typedText }
        type("app")
        field.showCompletion("le.com")
        field.onEditorAction(android.view.inputmethod.EditorInfo.IME_ACTION_GO)
        assertEquals("apple.com", went)
        field.replaceText("git")
        field.showCompletion("hub.com")
        field.setSelection(1)
        assertEquals("github.com", field.typedText)
        assertEquals(1, field.selectionStart)
    }

    @Test
    fun `a paste of many lines is one line`() {
        field.text.append("two\r\nlines")
        assertEquals("two lines", field.typedText)
    }

    @Test
    fun `delete in an empty field is told`() {
        var count = 0
        field.onDeleteEmpty = { count++ }
        field.onKeyDown(KeyEvent.KEYCODE_DEL, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL))
        assertEquals(1, count)
    }

    @Test
    fun `the wheel rests on the nearest slot`() {
        // Rows of 100 under 60 of room: slot 1 rests at 110, slot 2 at 210.
        fun nearest(offset: Int) = SearchWheel.nearest(offset, top = 60, rowHeight = 100, count = 3)
        assertEquals(0, nearest(0))
        assertEquals(0, nearest(54))
        assertEquals(1, nearest(56))
        assertEquals(1, nearest(159))
        assertEquals(2, nearest(161))
        assertEquals(3, nearest(5000))
        assertEquals(0, SearchWheel.nearest(500, 60, 100, 0))
    }

    @Test
    fun `an address shows its site`() {
        assertEquals("example.com", PageCommands.displayAddress("https://www.example.com/a?b"))
        assertEquals("localhost:8080", PageCommands.displayAddress("http://localhost:8080/"))
        assertEquals("", PageCommands.displayAddress("about:blank"))
        assertEquals("OpenArc Chat", PageCommands.displayAddress("openarc://chat/1"))
        assertEquals("file:///a", PageCommands.displayAddress("file:///a"))
        val file = "content://com.levochkaa.openarc.files/6f2c1e0a-1111-4222-8333-444455556666/My%20page.html"
        assertEquals("My page.html", PageCommands.displayAddress(file))
    }

    @Test
    fun `zoom has steps and ends`() {
        assertEquals(1.15f, PageCommands.nextZoom(1f, isLarger = true))
        assertEquals(0.85f, PageCommands.nextZoom(1f, isLarger = false))
        assertNull(PageCommands.nextZoom(3f, isLarger = true))
        assertNull(PageCommands.nextZoom(0.5f, isLarger = false))
    }

    @Test
    fun `commands are found by the start of a word`() {
        val commands = listOf("Find on Page", "Page Zoom", "Copy Link", "Print…").map { PageCommands.Command(it, "") {} }
        assertEquals(listOf("Find on Page", "Page Zoom"), PageCommands.matching("page", commands).map { it.title })
        assertEquals(listOf("Print…"), PageCommands.matching("pri", commands).map { it.title })
        assertTrue(PageCommands.matching("pa", commands).isEmpty())
        assertFalse(PageCommands.matching("link", commands).isEmpty())
    }
}
