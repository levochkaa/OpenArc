package com.levochkaa.openarc.data.ai

import org.junit.Assert.assertEquals
import org.junit.Test

class ChatMarkupTest {
    private fun text(value: String) = ChatBlock.Paragraph(listOf(ChatRun(value)))

    private fun runs(source: String) = (ChatMarkup.parse(source).single() as ChatBlock.Paragraph).runs

    @Test
    fun blocks() {
        val source = """
            # Title
            One
            line
            - a
              - b
            - c

            1. x

            2. y
            > quoted
            ---
            | A | B |
            |---|:-:|
            | 1 | `x` |
            | 2
            ```Kotlin
            val x = 1

            // # no
            ```
            End
        """.trimIndent()
        val expected = listOf(
            ChatBlock.Heading(1, listOf(ChatRun("Title"))),
            text("One line"),
            ChatBlock.Items(null, listOf(listOf(text("a"), ChatBlock.Items(null, listOf(listOf(text("b"))))), listOf(text("c")))),
            ChatBlock.Items(1, listOf(listOf(text("x")), listOf(text("y")))),
            ChatBlock.Quote(listOf(text("quoted"))),
            ChatBlock.Rule,
            ChatBlock.Table(
                listOf(listOf(ChatRun("A")), listOf(ChatRun("B"))),
                listOf(listOf(listOf(ChatRun("1")), listOf(ChatRun("x", isCode = true))), listOf(listOf(ChatRun("2")), emptyList())),
            ),
            ChatBlock.Code("kotlin", "val x = 1\n\n// # no"),
            text("End"),
        )
        assertEquals(expected.joinToString("\n"), ChatMarkup.parse(source).joinToString("\n"))
    }

    @Test
    fun `styles and links`() {
        assertEquals(
            listOf(ChatRun("a "), ChatRun("bold ", isBold = true), ChatRun("both", isBold = true, isItalic = true), ChatRun(" ~x~ snake_case_name")),
            runs("a **bold *both*** ~x~ snake_case_name"),
        )
        assertEquals(
            listOf(ChatRun("site", link = "https://a.b/c_(d)"), ChatRun(", "), ChatRun("https://a.b", link = "https://a.b"), ChatRun(".")),
            runs("[site](https://a.b/c_(d)), https://a.b."),
        )
        // Only web addresses are links, and 2 * 3 * 4 is no emphasis.
        assertEquals(listOf(ChatRun("x 2 * 3 * 4 *")), runs("[x](javascript:alert) 2 * 3 * 4 \\*"))
        assertEquals(listOf(ChatRun("a\nb")), runs("a<br>b"))
    }

    @Test(timeout = 20_000)
    fun `any cut and any nesting ends`() {
        val source = "**a `b` [c](https://d.e) *f***\n- g\n  1. h\n\n| i | j |\n| - | - |\n~~~x\nk\n~~~\n> l"
        for (length in 0..source.length) ChatMarkup.parse(source.take(length))
        for (mark in listOf("> ", "- ", "*", "*_", "[", "`", "~~", "1. ", "**a ")) ChatMarkup.parse(mark.repeat(1500))
    }
}
