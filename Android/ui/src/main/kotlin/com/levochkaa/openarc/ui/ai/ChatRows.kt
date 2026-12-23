package com.levochkaa.openarc.ui.ai

import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.ChatBlock
import com.levochkaa.openarc.data.ai.ChatMarkup
import com.levochkaa.openarc.data.ai.ChatRun
import com.levochkaa.openarc.data.ai.ChatTurn

/** What the transcript's list shows, one view each. An answer is flat, so while it grows only its last rows change. */
internal sealed interface ChatRow {
    data class Question(val text: String) : ChatRow

    data class Text(val runs: List<ChatRun>, val style: Style, val place: Place) : ChatRow {
        enum class Style { LEAD, BODY, HEADING, LARGE_HEADING }
    }

    /** [isComplete] once the answer ended: an HTML block can show its preview then. */
    data class Code(val language: String, val text: String, val isComplete: Boolean, val place: Place) : ChatRow

    data class Table(val block: ChatBlock.Table, val place: Place) : ChatRow

    data class Rule(val place: Place) : ChatRow

    data object Waiting : ChatRow

    data class Note(val isStopped: Boolean, val failure: AiFailure?) : ChatRow

    data class Actions(val answer: String, val answeredBy: String?, val isLast: Boolean) : ChatRow
}

/** Where a row of an answer stands. */
internal data class Place(
    /** Levels of lists and quotes around it, outermost first. */
    val levels: List<Level> = emptyList(),
    /** The bullet or number before the first row of a list's item. */
    val marker: String? = null,
    val gap: Gap = Gap.BLOCK,
    /** Its innermost quote begins here. */
    val opensQuote: Boolean = false,
    /** The answer reads right to left. */
    val isRtl: Boolean = false,
) {
    enum class Level { LIST, QUOTE }

    /** The room above it. */
    enum class Gap { ANSWER, BLOCK, ITEM, HEADING, NONE }
}

internal object ChatRows {
    fun of(turn: ChatTurn, isLast: Boolean): List<ChatRow> = buildList {
        add(ChatRow.Question(turn.prompt))
        if (turn.text.isEmpty() && !turn.complete) add(ChatRow.Waiting)
        val isRtl = isRtl(turn.text)
        flatten(ChatMarkup.parse(turn.text), turn.complete, Place(gap = Place.Gap.ANSWER, isRtl = isRtl), this)
        val lead = this.getOrNull(1)
        if (lead is ChatRow.Text && lead.style == ChatRow.Text.Style.BODY && lead.place.levels.isEmpty()) {
            set(1, lead.copy(style = ChatRow.Text.Style.LEAD))
        }
        if (!turn.complete) return@buildList
        if (turn.isStopped || turn.failure != null) add(ChatRow.Note(turn.isStopped, turn.failure))
        if (turn.text.isNotEmpty() || isLast) add(ChatRow.Actions(turn.text, turn.answeredBy, isLast))
    }

    /** [first] is the place of the first block; the ones after it keep its levels. */
    private fun flatten(blocks: List<ChatBlock>, isComplete: Boolean, first: Place, rows: MutableList<ChatRow>) {
        var place = first
        for ((index, block) in blocks.withIndex()) {
            if (index > 0) {
                val isAfterHeading = blocks[index - 1] is ChatBlock.Heading
                val isInnerList = block is ChatBlock.Items && first.levels.lastOrNull() == Place.Level.LIST
                place = first.copy(
                    marker = null, opensQuote = false,
                    gap = if (isAfterHeading) Place.Gap.NONE else if (isInnerList) Place.Gap.ITEM else Place.Gap.BLOCK,
                )
            }
            if (block is ChatBlock.Heading && place.gap == Place.Gap.BLOCK) place = place.copy(gap = Place.Gap.HEADING)
            when (block) {
                is ChatBlock.Paragraph -> rows += ChatRow.Text(block.runs, ChatRow.Text.Style.BODY, place)
                is ChatBlock.Heading -> rows += ChatRow.Text(
                    block.runs, if (block.level == 1) ChatRow.Text.Style.LARGE_HEADING else ChatRow.Text.Style.HEADING, place,
                )
                is ChatBlock.Code -> rows += ChatRow.Code(block.language, block.text, isComplete, place)
                is ChatBlock.Table -> rows += ChatRow.Table(block, place)
                ChatBlock.Rule -> rows += ChatRow.Rule(place)
                is ChatBlock.Quote ->
                    flatten(block.blocks, isComplete, place.copy(levels = place.levels + Place.Level.QUOTE, opensQuote = true), rows)
                is ChatBlock.Items -> block.items.forEachIndexed { number, item ->
                    val marker = block.start?.let { "${it + number}." } ?: "•"
                    val gap = if (number == 0) place.gap else Place.Gap.ITEM
                    // An item that only holds a list keeps its marker on a line of its own.
                    val content = item.ifEmpty { listOf(ChatBlock.Paragraph(emptyList())) }.let {
                        if (it.first() is ChatBlock.Items) listOf(ChatBlock.Paragraph(emptyList())) + it else it
                    }
                    flatten(content, isComplete, place.copy(levels = place.levels + Place.Level.LIST, marker = marker, gap = gap), rows)
                }
            }
        }
    }

    /** By the first letter that has a direction. */
    private fun isRtl(text: String): Boolean {
        for (char in text) {
            when (Character.getDirectionality(char)) {
                Character.DIRECTIONALITY_LEFT_TO_RIGHT -> return false
                Character.DIRECTIONALITY_RIGHT_TO_LEFT, Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC -> return true
            }
        }
        return false
    }

    /** The last answer's words without its marks; code is there to read. */
    fun spoken(rows: List<ChatRow>): String = rows.takeLastWhile { it !is ChatRow.Question }.mapNotNull { row ->
        when (row) {
            is ChatRow.Text -> row.runs.plain()
            is ChatRow.Table -> (listOf(row.block.header) + row.block.rows).joinToString("\n") { line -> line.joinToString { it.plain() } }
            else -> null
        }
    }.joinToString("\n")

    /** What changed between two transcripts, as a list view wants it: the rows after the first difference. */
    fun firstDifference(old: List<ChatRow>, new: List<ChatRow>): Int {
        val shared = minOf(old.size, new.size)
        return (0 until shared).firstOrNull { old[it] != new[it] } ?: shared
    }
}

/** The words alone, for the clipboard's label and the screen reader. */
internal fun List<ChatRun>.plain(): String = joinToString("") { it.text }
