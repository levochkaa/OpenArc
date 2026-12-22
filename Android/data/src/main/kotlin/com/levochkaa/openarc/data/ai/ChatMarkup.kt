package com.levochkaa.openarc.data.ai

/** Text with one style. [link] is an http or https address. */
data class ChatRun(
    val text: String,
    val isBold: Boolean = false,
    val isItalic: Boolean = false,
    val isCode: Boolean = false,
    val isStruck: Boolean = false,
    val link: String? = null,
)

/** A block of an answer's Markdown. */
sealed interface ChatBlock {
    data class Paragraph(val runs: List<ChatRun>) : ChatBlock

    data class Heading(val level: Int, val runs: List<ChatRun>) : ChatBlock

    /** [start] numbers the first item; null for bullets. */
    data class Items(val start: Int?, val items: List<List<ChatBlock>>) : ChatBlock

    data class Quote(val blocks: List<ChatBlock>) : ChatBlock

    /** [language] is lower case; `html-preview` asks for a drawn preview. HTML is the model's: never run it. */
    data class Code(val language: String, val text: String) : ChatBlock

    data class Table(val header: List<List<ChatRun>>, val rows: List<List<List<ChatRun>>>) : ChatBlock

    data object Rule : ChatBlock
}

/** Reads the Markdown models write. It takes an answer cut anywhere, so it can run while text arrives. */
object ChatMarkup {
    fun parse(source: String): List<ChatBlock> = blocks(source.replace("\r\n", "\n").replace("\t", "    ").lines(), 0)

    /** Blocks and styles nested deeper stay plain text, so no answer can exhaust the stack. */
    private const val MAX_DEPTH = 16

    private val fence = Regex("^ {0,3}(`{3,}|~{3,})\\s*([^\\s`]*)[^`]*$")
    private val heading = Regex("^ {0,3}(#{1,6})(?:\\s+(.*?))?(?:\\s+#+)?\\s*$")
    private val rule = Regex("^ {0,3}([-*_])(?: *\\1){2,} *$")
    private val quote = Regex("^ {0,3}> ?")
    private val item = Regex("^( *)([-*+]|\\d{1,9}[.)])( +|$)(.*)$")
    private val divider = Regex("^ *\\|? *:?-+:? *(?:\\| *:?-+:? *)*\\|? *$")

    private fun blocks(lines: List<String>, depth: Int): List<ChatBlock> {
        if (depth == MAX_DEPTH) return listOf(ChatBlock.Paragraph(listOf(ChatRun(joined(lines)))))
        val result = mutableListOf<ChatBlock>()
        var index = 0
        while (index < lines.size) {
            val line = lines[index]
            val opening = fence.matchEntire(line)
            val title = heading.matchEntire(line)
            when {
                line.isBlank() -> index++

                opening != null -> {
                    val mark = opening.groupValues[1]
                    val indent = line.indexOf(mark)
                    val body = lines.drop(index + 1).takeWhile { !closes(it, mark) }
                    result += ChatBlock.Code(
                        opening.groupValues[2].lowercase(),
                        body.joinToString("\n") { it.drop(minOf(indent, it.indent())) },
                    )
                    index += body.size + 2
                }

                title != null -> {
                    result += ChatBlock.Heading(title.groupValues[1].length, runs(title.groupValues[2]))
                    index++
                }

                rule.matches(line) -> {
                    result += ChatBlock.Rule
                    index++
                }

                quote.containsMatchIn(line) -> {
                    val body = lines.drop(index).takeWhile { quote.containsMatchIn(it) }
                    result += ChatBlock.Quote(blocks(body.map { quote.replaceFirst(it, "") }, depth + 1))
                    index += body.size
                }

                item.matches(line) -> index = list(lines, index, depth, result)

                isTable(lines, index) -> {
                    val body = lines.drop(index + 2).takeWhile { '|' in it }
                    val header = cells(line)
                    // A row short of cells gets empty ones, as when it is still being written.
                    val rows = body.map { row -> cells(row).let { cells -> List(header.size) { cells.getOrElse(it) { emptyList() } } } }
                    result += ChatBlock.Table(header, rows)
                    index += body.size + 2
                }

                else -> {
                    val end = (index + 1..<lines.size).firstOrNull { startsBlock(lines, it) } ?: lines.size
                    result += ChatBlock.Paragraph(runs(joined(lines.subList(index, end))))
                    index = end
                }
            }
        }
        return result
    }

    private fun closes(line: String, mark: String): Boolean {
        val text = line.trim()
        return line.indent() < 4 && text.length >= mark.length && text.all { it == mark[0] }
    }

    private fun startsBlock(lines: List<String>, index: Int): Boolean {
        val line = lines[index]
        return line.isBlank() || listOf(fence, heading, rule, item).any { it.matches(line) } ||
            quote.containsMatchIn(line) || isTable(lines, index)
    }

    private fun isTable(lines: List<String>, index: Int): Boolean {
        val next = lines.getOrNull(index + 1) ?: return false
        return '|' in lines[index] && '|' in next && divider.matches(next)
    }

    /** Adds the list starting at [start] and returns the line after it. */
    private fun list(lines: List<String>, start: Int, depth: Int, result: MutableList<ChatBlock>): Int {
        val first = item.matchEntire(lines[start])!!.groupValues[2]
        val isOrdered = first[0].isDigit()
        val items = mutableListOf<List<ChatBlock>>()
        var index = start
        while (index < lines.size) {
            val match = item.matchEntire(lines[index]) ?: break
            val (indent, mark, space, text) = match.destructured
            if (mark[0].isDigit() != isOrdered || rule.matches(lines[index])) break
            val width = indent.length + mark.length + if (space.length in 1..4) space.length else 1
            val body = mutableListOf(text)
            index++
            while (index < lines.size) {
                val line = lines[index]
                val isInside = when {
                    line.isBlank() -> lines.drop(index).firstOrNull { it.isNotBlank() }?.let { it.indent() >= width } == true
                    line.indent() >= width -> true
                    // A paragraph may go on without its indent.
                    else -> body.last().isNotBlank() && !startsBlock(lines, index)
                }
                if (!isInside) break
                body += line.drop(minOf(width, line.indent()))
                index++
            }
            items += blocks(body, depth + 1)
            // Blank lines between items leave them one list.
            val next = (index..<lines.size).firstOrNull { lines[it].isNotBlank() } ?: break
            if (item.matches(lines[next])) index = next
        }
        result += ChatBlock.Items(if (isOrdered) first.dropLast(1).toInt() else null, items)
        return index
    }

    private fun cells(row: String): List<List<ChatRun>> =
        row.trim().removePrefix("|").removeSuffix("|").split(Regex("(?<!\\\\)\\|"))
            .map { runs(it.trim().replace("\\|", "|")) }

    /** One line ends in a space, or in a break when it asks for one. */
    private fun joined(lines: List<String>) = buildString {
        for ((index, line) in lines.withIndex()) {
            val text = line.trim()
            append(text.removeSuffix("\\"))
            if (index < lines.lastIndex) append(if (line.endsWith("  ") || text.endsWith("\\")) '\n' else ' ')
        }
    }

    private fun String.indent() = indexOfFirst { it != ' ' }.let { if (it < 0) length else it }

    // MARK: Inline

    private const val PUNCTUATION = "\\`*_{}[]()#+-.!|~<>\"'$%&,/:;=?@^"
    private val lineBreak = Regex("<br */?>", RegexOption.IGNORE_CASE)
    private val address = Regex("https?://[^\\s<>]+")
    private val link = Regex("!?\\[((?:[^\\[\\]\\\\]|\\\\.|\\[[^\\[\\]]*])*)]\\(\\s*<?((?:[^\\s()<>]|\\([^\\s()]*\\))*)>?(?:\\s+[\"'][^\"']*[\"'])?\\s*\\)")

    private fun runs(text: String): List<ChatRun> {
        val runs = mutableListOf<ChatRun>()
        inline(text, ChatRun(""), 0, runs)
        return runs
    }

    private fun inline(text: String, style: ChatRun, depth: Int, runs: MutableList<ChatRun>) {
        var index = 0
        fun add(run: ChatRun) {
            val last = runs.lastOrNull()
            when {
                run.text.isEmpty() -> {}
                last != null && last.copy(text = "") == run.copy(text = "") ->
                    runs[runs.lastIndex] = last.copy(text = last.text + run.text)
                else -> runs += run
            }
        }
        if (depth == MAX_DEPTH) return add(style.copy(text = text))
        while (index < text.length) {
            val char = text[index]
            if (char == '\\' && index + 1 < text.length && text[index + 1] in PUNCTUATION) {
                add(style.copy(text = text[index + 1].toString()))
                index += 2
                continue
            }
            if (char == '`') {
                val mark = text.substring(index).takeWhile { it == '`' }
                val end = codeEnd(text, index + mark.length, mark.length)
                if (end != null) {
                    val code = text.substring(index + mark.length, end)
                    val isPadded = code.length > 2 && code.first() == ' ' && code.last() == ' '
                    add(style.copy(text = if (isPadded) code.drop(1).dropLast(1) else code, isCode = true))
                    index = end + mark.length
                } else {
                    add(style.copy(text = mark))
                    index += mark.length
                }
                continue
            }
            if (char == '[' || char == '!') {
                val match = link.matchAt(text, index)
                if (match != null) {
                    val (label, target) = match.destructured
                    val isWeb = char == '[' && target.matches(address)
                    inline(label, if (isWeb) style.copy(link = target) else style, depth + 1, runs)
                    index = match.range.last + 1
                    continue
                }
            }
            if (char == '<') {
                val end = lineBreak.matchAt(text, index)
                val target = address.matchAt(text, index + 1)
                if (end != null) {
                    add(style.copy(text = "\n"))
                    index = end.range.last + 1
                    continue
                }
                if (target != null && text.getOrNull(target.range.last + 1) == '>') {
                    add(style.copy(text = target.value, link = target.value))
                    index = target.range.last + 2
                    continue
                }
            }
            if (char == 'h' && style.link == null && text.getOrNull(index - 1)?.isLetterOrDigit() != true) {
                val target = address.matchAt(text, index)?.value?.trimEnd('.', ',', ';', ':', '!', '?', '*', '_', '"', '\'')
                    ?.let { if (it.endsWith(')') && '(' !in it) it.dropLast(1) else it }
                if (target != null) {
                    add(style.copy(text = target, link = target))
                    index += target.length
                    continue
                }
            }
            if (char == '*' || char == '_' || char == '~') {
                val length = text.substring(index).takeWhile { it == char }.length.coerceAtMost(3)
                val end = if (char == '~' && length != 2) null else emphasisEnd(text, index, length)
                if (end != null) {
                    val inner = when {
                        char == '~' -> style.copy(isStruck = true)
                        length == 1 -> style.copy(isItalic = true)
                        length == 2 -> style.copy(isBold = true)
                        else -> style.copy(isBold = true, isItalic = true)
                    }
                    inline(text.substring(index + length, end), inner, depth + 1, runs)
                    index = end + length
                } else {
                    add(style.copy(text = text.substring(index, index + length)))
                    index += length
                }
                continue
            }
            add(style.copy(text = char.toString()))
            index++
        }
    }

    private fun codeEnd(text: String, from: Int, length: Int): Int? {
        var index = from
        while (true) {
            index = text.indexOf('`', index)
            if (index < 0) return null
            val run = text.substring(index).takeWhile { it == '`' }.length
            if (run == length) return index
            index += run
        }
    }

    /** Where the emphasis opened at [start] closes: a run of the same marks after text, not inside a word for `_`. */
    private fun emphasisEnd(text: String, start: Int, length: Int): Int? {
        val mark = text[start]
        val first = text.getOrNull(start + length) ?: return null
        if (first.isWhitespace()) return null
        if (mark == '_' && text.getOrNull(start - 1)?.isLetterOrDigit() == true) return null
        var index = start + length
        while (index < text.length) {
            when (text[index]) {
                '\\' -> index += 2
                '`' -> {
                    val run = text.substring(index).takeWhile { it == '`' }.length
                    index = codeEnd(text, index + run, run)?.plus(run) ?: (index + run)
                }
                mark -> {
                    val run = text.substring(index).takeWhile { it == mark }.length
                    val canClose = !text[index - 1].isWhitespace() &&
                        (mark != '_' || text.getOrNull(index + run)?.isLetterOrDigit() != true)
                    // `**a *b***`: the inner mark takes its own part of a longer run first.
                    if (canClose && (run == length || (run > length && run != 2))) return index + run - length
                    index += run
                }
                else -> index++
            }
        }
        return null
    }
}
