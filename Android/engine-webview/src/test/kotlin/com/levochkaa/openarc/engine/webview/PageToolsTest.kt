package com.levochkaa.openarc.engine.webview

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.PageText
import com.levochkaa.openarc.engine.page.PageScripts
import com.levochkaa.openarc.engine.page.PageTools
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PageToolsTest {
    private var state = PageState(url = "https://example.com")
    private val waiting = ArrayDeque<(String?) -> Unit>()
    private val scripts = PageScripts(ApplicationProvider.getApplicationContext<Context>().assets)
    private val tools = PageTools(scripts, { _, _, onResult -> waiting += onResult }, { _, change -> state = state.change() })

    @Test
    fun scriptsReportOnTheirChannel() {
        assertTrue("openArcPageTools.postMessage(JSON.stringify(reported(message)))" in scripts.document)
        assertFalse("window.webkit" in scripts.document)
        val asking = PageScripts(ApplicationProvider.getApplicationContext<Context>().assets, reportsPinch = true)
        assertTrue("leavesPinch" in asking.document)
        assertFalse("window.webkit" in asking.document)
    }

    @Test
    fun messagesChangeTheState() {
        tools.onMessage("a", """{"topColor":[180,30,60]}""")
        assertEquals(0xFFB41E3C.toInt(), state.topColor)
        tools.onMessage("a", """{"topColor":null}""")
        assertNull(state.topColor)
        tools.onMessage("a", """{"themeColor":null,"backgroundColor":[255,300,"x"]}""")
        assertEquals(0xFFFFFF00.toInt(), state.backgroundColor)
        assertFalse(state.forbidsZoom)
        tools.onMessage("a", """{"edgeColor":[32,33,36]}""")
        assertEquals(0xFF202124.toInt(), state.edgeColor)
        tools.onMessage("a", """{"endsInFrame":true}""")
        assertTrue(state.endsInFrame)
        tools.onMessage("a", """{"bottomColor":[16,17,20]}""")
        assertEquals(0xFF101114.toInt(), state.bottomColor)
        tools.onDocument("a", isSameAddress = true)
        assertEquals(0xFF101114.toInt(), state.bottomColor)
        tools.onDocument("a", isSameAddress = false)
        assertNull(state.bottomColor)
        assertNull("the next document may hold nothing there", state.edgeColor)
        assertFalse(state.endsInFrame)
        tools.onMessage("a", """{"themeColor":null,"backgroundColor":null,"forbidsZoom":true}""")
        assertTrue(state.forbidsZoom)
        tools.onMessage("a", """{"leavesPinch":true}""")
        assertTrue(state.leavesPinch)
        tools.onMessage("a", """{"leavesPinch":false}""")
        assertFalse(state.leavesPinch)
    }

    @Test
    fun pagesCanSendAnything() {
        for (message in listOf("", "[]", "1", """{"topColor":"red"}""", """{"icons":[1,{}],"request":"x"}""")) {
            tools.onMessage("a", message)
        }
        assertEquals(PageState(url = "https://example.com"), state)
    }

    @Test
    fun answersOfTheLastDocumentAreDropped() {
        tools.onDocument("a", isSameAddress = false)
        waiting.clear()
        var icons: List<List<String>>? = null
        var text: Any? = "nothing yet"
        tools.setReading("a", true, "View Normal Page", "example.com")
        tools.icons("a") { icons = it }
        tools.pageText("a") { text = it }
        val answers = waiting.toList()
        tools.onDocument("a", isSameAddress = false)
        answers.forEach { it("true") }
        assertFalse(state.isReading)
        assertEquals(emptyList<List<String>>(), icons)
        assertNull(text)
    }

    @Test
    fun theAppComesAsAMessage() {
        val asked = mutableListOf<String>()
        val answers = ArrayDeque<(String?) -> Unit>()
        val tools = PageTools(scripts, { _, script, onResult -> asked += script; answers += onResult }, { _, _ -> })
        var app: String? = "nothing yet"
        tools.webApp("a") { app = it }
        assertTrue("manifestURL" in asked.last())
        // A promise has no value for the engine.
        answers.removeFirst()("{}")
        assertEquals("nothing yet", app)
        tools.onMessage("a", """{"webApp":"{}","request":7}""")
        assertEquals("another request's", "nothing yet", app)
        tools.onMessage("a", """{"webApp":"{\"manifest\":null}","request":1}""")
        assertEquals("""{"manifest":null}""", app)

        tools.webApp("a") { app = it }
        tools.onDocument("a", isSameAddress = false)
        assertNull("the page has gone", app)
        app = "nothing yet"
        answers.clear()
        tools.webApp("a") { app = it }
        answers.last()(null)
        assertNull("no script runs there", app)
    }

    @Test
    fun textComesWithItsLanguage() {
        var text: Any? = null
        tools.pageText("a") { text = it }
        waiting.removeFirst()("""{"texts":["Hallo","Welt"],"lang":"de","title":"T"}""")
        assertEquals(PageText(listOf("Hallo", "Welt"), "de"), text)
        tools.readableText("a", 10) { text = it }
        waiting.removeFirst()("\"Zeile\\n\u201eeins\u201c\"")
        assertEquals("Zeile\n„eins“", text)
    }
}
