package com.levochkaa.openarc.ui.ai

import com.levochkaa.openarc.data.ai.ChatTurn
import com.levochkaa.openarc.data.ai.VoiceAssistant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatRowsTest {
    private fun rows(text: String, isComplete: Boolean = true) = ChatRows.of(ChatTurn("q", text, isComplete), isLast = true)

    @Test
    fun anAnswerWaitsForItsFirstWords() {
        assertEquals(listOf(ChatRow.Question("q"), ChatRow.Waiting), rows("", isComplete = false))
    }

    @Test
    fun aWholeAnswerCanBeReportedWithWhoWroteIt() {
        val turn = ChatTurn("q", "a", complete = false, answeredBy = "ChatGPT")
        assertTrue(ChatRows.of(turn, isLast = true).none { it is ChatRow.Actions })
        assertEquals(ChatRow.Actions("a", "ChatGPT", isLast = false), ChatRows.of(turn.copy(complete = true), isLast = false).last())
    }

    @Test
    fun listsBecomeRowsWithTheirMarkers() {
        val texts = rows("Lead\n\n3. one\n\n   more\n4. two\n   - inner").filterIsInstance<ChatRow.Text>()
        assertEquals(listOf("Lead", "one", "more", "two", "inner"), texts.map { it.runs.plain() })
        assertEquals(listOf(null, "3.", null, "4.", "•"), texts.map { it.place.marker })
        assertEquals(listOf(0, 1, 1, 1, 2), texts.map { it.place.levels.size })
        assertEquals(ChatRow.Text.Style.LEAD, texts.first().style)
    }

    @Test
    fun aGrowingAnswerChangesOnlyItsEnd() {
        val before = rows("One\n\n- two\n- thr", isComplete = false)
        val after = rows("One\n\n- two\n- three\n\nfour", isComplete = false)
        assertEquals(3, ChatRows.firstDifference(before, after))
        assertEquals(5, after.size)
    }

    @Test
    fun aScreenReaderHearsNoMarks() {
        assertEquals("a b\nc\nx, y\n1, 2", ChatRows.spoken(rows("**a** `b`\n\n- c\n\n|x|y|\n|-|-|\n|1|2|\n\n```\ncode\n```")))
    }

    @Test
    fun aRightToLeftAnswerSaysSo() {
        assertTrue((rows("**ثلاثة** قلوب")[1] as ChatRow.Text).place.isRtl)
    }

    @Test
    fun voiceBarsStayInTheirCapsule() {
        for (phase in VoiceAssistant.Phase.entries) for (index in 0..10) for (step in 0..50) {
            val height = barHeight(index, 11, phase, 1f, step / 10f)
            assertTrue("$phase $height", height in 3f..16f)
        }
    }
}
