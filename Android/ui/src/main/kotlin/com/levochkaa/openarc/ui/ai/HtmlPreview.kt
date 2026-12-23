package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.method.LinkMovementMethod
import android.text.style.AbsoluteSizeSpan
import android.text.style.BackgroundColorSpan
import android.text.style.ClickableSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.style.UnderlineSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.sp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** A tag of a preview with its children: other tags and strings. */
internal class HtmlTag(val name: String, val style: Map<String, String>, val link: String?) {
    val children = mutableListOf<Any>()

    val isInline: Boolean
        get() = (name in HtmlPreview.INLINE && style["display"]?.contains("block") != true && style["display"] !in HtmlPreview.ROWS) &&
            children.all { it !is HtmlTag || it.isInline }
}

/**
 * Draws the static HTML an answer asks to preview with plain views: text, boxes, rows and grids with inline styles. It
 * is the model's HTML, so nothing runs and nothing loads: scripts, style sheets, forms and pictures are left out.
 */
internal object HtmlPreview {
    val INLINE = setOf("span", "a", "b", "strong", "i", "em", "u", "s", "del", "small", "code", "br", "sub", "sup", "mark", "label", "time")
    val ROWS = setOf("flex", "inline-flex", "grid", "inline-grid", "table-row")
    private val DROPPED = setOf(
        "script", "style", "title", "iframe", "object", "svg", "template", "video", "audio", "canvas", "select", "textarea", "noscript", "math",
    )
    private val EMPTY = setOf("br", "hr", "img", "input", "meta", "link", "source", "wbr", "col", "embed", "base")
    private const val MAX_TAGS = 1500
    private const val MAX_DEPTH = 20
    private const val MAX_LENGTH = 100_000
    private const val MAX_COLUMNS = 12

    /** Taller than any preview, and small enough for sums of views to stay whole numbers. */
    private const val MAX_POINTS = 10_000f
    private val attribute = Regex("""([a-zA-Z-]+)\s*=\s*("([^"]*)"|'([^']*)'|([^\s"'>]+))""")
    private val space = Regex("\\s+")
    private val entity = Regex("&(#x?[0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});")
    private val entities = mapOf(
        "amp" to "&", "lt" to "<", "gt" to ">", "quot" to "\"", "apos" to "'", "nbsp" to "\u00A0", "mdash" to "—",
        "ndash" to "–", "hellip" to "…", "bull" to "•", "middot" to "·", "copy" to "©", "reg" to "®", "trade" to "™",
        "times" to "×", "rarr" to "→", "larr" to "←", "uarr" to "↑", "darr" to "↓", "check" to "✓", "deg" to "°",
        "euro" to "€", "pound" to "£", "laquo" to "«", "raquo" to "»", "lsquo" to "‘", "rsquo" to "’", "ldquo" to "“", "rdquo" to "”",
    )

    /** Null when nothing is left to draw. */
    fun view(context: Context, html: String, links: LinkHandler): View? {
        val root = parse(html) ?: return null
        val plain = Look(0xFF1C1C1E.toInt(), 16f)
        return HtmlDrawing(context, links).box(root, plain).apply { setPadding(dp(16), dp(16), dp(16), dp(16)) }
    }

    fun parse(html: String): HtmlTag? {
        if (html.length > MAX_LENGTH) return null
        val root = HtmlTag("div", emptyMap(), null)
        val open = ArrayDeque(listOf(root))
        var count = 0
        var at = 0
        while (at < html.length) {
            val next = html.indexOf('<', at).let { if (it < 0) html.length else it }
            if (next > at) open.last().children += decoded(html.substring(at, next))
            if (next == html.length) break
            if (html.startsWith("<!--", next)) {
                at = html.indexOf("-->", next).let { if (it < 0) html.length else it + 3 }
                continue
            }
            val following = html.getOrNull(next + 1)
            if (following == null || !(following.isLetter() || following == '/' || following == '!')) {
                open.last().children += "<"
                at = next + 1
                continue
            }
            val end = tagEnd(html, next)
            val body = html.substring(next + 1, end)
            at = min(html.length, end + 1)
            val name = body.trimStart('/').takeWhile { it.isLetterOrDigit() }.lowercase()
            when {
                body.startsWith("!") || name.isEmpty() -> {}
                body.startsWith("/") -> {
                    val index = open.indexOfLast { it.name == name }
                    if (index > 0) while (open.size > index) open.removeLast()
                }
                name in DROPPED -> {
                    val close = html.indexOf("</$name", at, ignoreCase = true)
                    at = if (close < 0) html.length else min(html.length, tagEnd(html, close) + 1)
                }
                else -> {
                    if (++count > MAX_TAGS) return null
                    val tag = tag(name, body)
                    // Authors leave these open.
                    if (name in setOf("li", "p", "tr", "td", "th") && open.last().name == name && open.size > 1) open.removeLast()
                    open.last().children += tag
                    if (name !in EMPTY && !body.endsWith("/") && open.size < MAX_DEPTH) open.addLast(tag)
                }
            }
        }
        return root.takeIf(::hasText)
    }

    /** The tag's closing bracket; one inside quotes does not count. */
    private fun tagEnd(html: String, start: Int): Int {
        var quote: Char? = null
        for (index in start until html.length) {
            val character = html[index]
            when {
                quote != null -> if (character == quote) quote = null
                character == '>' -> return index
                (character == '"' || character == '\'') && html[index - 1] == '=' -> quote = character
            }
        }
        return html.length
    }

    private fun tag(name: String, body: String): HtmlTag {
        val attributes = attribute.findAll(body).associate { found ->
            found.groupValues[1].lowercase() to decoded(found.groupValues.drop(3).joinToString(""))
        }
        val style = attributes["style"].orEmpty().split(';').mapNotNull { rule ->
            val parts = rule.split(':', limit = 2)
            if (parts.size == 2) parts[0].trim().lowercase() to parts[1].substringBefore('!').trim().lowercase() else null
        }.toMap()
        val link = attributes["href"]?.takeIf { it.startsWith("https://", true) || it.startsWith("http://", true) }
        return HtmlTag(name, style, link)
    }

    private fun hasText(tag: HtmlTag): Boolean = tag.children.any { if (it is HtmlTag) hasText(it) else (it as String).isNotBlank() }

    private fun decoded(text: String) = entity.replace(text) { found ->
        val name = found.groupValues[1]
        val code = when {
            name.startsWith("#x", true) -> name.drop(2).toIntOrNull(16)
            name.startsWith("#") -> name.drop(1).toIntOrNull()
            else -> return@replace entities[name] ?: found.value
        }
        if (code != null && Character.isValidCodePoint(code)) String(Character.toChars(code)) else found.value
    }

    fun collapsed(text: String) = space.replace(text, " ").replace('\u00A0', ' ')

    /** The model may write any number of digits; a `Float` reads too many as infinity. */
    fun number(text: String?): Float? = text?.toFloatOrNull()?.takeIf { it.isFinite() }

    /** Points of a CSS length, null for a share or a keyword. */
    fun length(value: String?): Float? {
        val text = value?.trim() ?: return null
        val digits = text.takeWhile { it.isDigit() || it == '.' || it == '-' }
        val number = number(digits) ?: return null
        val points = when (text.drop(digits.length)) {
            "px", "" -> number
            "rem", "em" -> number * 16
            "pt" -> number * 4 / 3
            else -> return null
        }
        return points.coerceIn(-MAX_POINTS, MAX_POINTS)
    }

    private val colors = mapOf(
        "white" to 0xFFFFFFFF, "black" to 0xFF000000, "red" to 0xFFFF0000, "green" to 0xFF008000, "blue" to 0xFF0000FF,
        "gray" to 0xFF808080, "grey" to 0xFF808080, "orange" to 0xFFFFA500, "yellow" to 0xFFFFFF00, "purple" to 0xFF800080,
        "pink" to 0xFFFFC0CB, "teal" to 0xFF008080, "navy" to 0xFF000080, "silver" to 0xFFC0C0C0, "gold" to 0xFFFFD700,
        "tomato" to 0xFFFF6347, "crimson" to 0xFFDC143C, "lightgray" to 0xFFD3D3D3, "darkgray" to 0xFFA9A9A9, "whitesmoke" to 0xFFF5F5F5,
        "transparent" to 0x00000000,
    )
    private val colorPattern = Regex("#[0-9a-f]{3,8}|rgba?\\([^)]*\\)|\\b[a-z]+\\b")

    /** The first color of a value such as `1px solid #ddd` or a gradient. */
    fun color(value: String?): Int? = colorPattern.findAll(value ?: return null).firstNotNullOfOrNull { single(it.value) }

    private fun single(text: String): Int? {
        if (text.startsWith("#")) {
            val digits = text.drop(1).let { if (it.length <= 4) it.map { digit -> "$digit$digit" }.joinToString("") else it }
            val number = digits.toLongOrNull(16) ?: return null
            return when (digits.length) {
                6 -> (0xFF000000 or number).toInt()
                8 -> ((number shr 8) or ((number and 0xFF) shl 24)).toInt()
                else -> null
            }
        }
        if (text.startsWith("rgb")) {
            val parts = text.substringAfter('(').removeSuffix(")").split(',', ' ', '/').filter { it.isNotBlank() }
            val channels = parts.take(3).map { number(it.trim())?.roundToInt()?.coerceIn(0, 255) ?: return null }
            if (channels.size < 3) return null
            val alpha = ((number(parts.getOrNull(3)?.trim()) ?: 1f).coerceIn(0f, 1f) * 255).roundToInt()
            return (alpha shl 24) or (channels[0] shl 16) or (channels[1] shl 8) or channels[2]
        }
        return colors[text]?.toInt()
    }

    /** How many columns `repeat(3, 1fr)` or `1fr 1fr` makes. */
    fun columns(template: String?): Int {
        val text = template?.trim().orEmpty()
        val repeated = Regex("^repeat\\(\\s*(\\d+)").find(text)?.groupValues?.get(1)?.let { it.toIntOrNull() ?: MAX_COLUMNS }
        return (repeated ?: if (text.startsWith("repeat")) 2 else text.split(space).count { it.isNotEmpty() }).coerceIn(1, MAX_COLUMNS)
    }
}

/** What a tag's text takes from the tags around it. */
private data class Look(
    val color: Int,
    val size: Float,
    val isBold: Boolean = false,
    val isItalic: Boolean = false,
    val isMono: Boolean = false,
    val align: String? = null,
) {
    fun inside(tag: HtmlTag): Look {
        val style = tag.style
        val base = when (tag.name) {
            "h1" -> copy(size = 28f, isBold = true)
            "h2" -> copy(size = 22f, isBold = true)
            "h3" -> copy(size = 19f, isBold = true)
            "h4", "h5", "h6", "b", "strong", "th" -> copy(isBold = true)
            "i", "em" -> copy(isItalic = true)
            "small", "sub", "sup" -> copy(size = size * 0.8f)
            "code", "pre" -> copy(isMono = true, size = size * 0.9f)
            "button" -> copy(align = "center")
            else -> this
        }
        val weight = style["font-weight"]
        return base.copy(
            color = HtmlPreview.color(style["color"]) ?: base.color,
            size = HtmlPreview.length(style["font-size"])?.coerceIn(8f, 64f) ?: base.size,
            isBold = when {
                weight == null -> base.isBold
                weight == "bold" || weight == "bolder" -> true
                else -> (weight.toIntOrNull() ?: 400) >= 600
            },
            isItalic = style["font-style"]?.let { it == "italic" } ?: base.isItalic,
            align = style["text-align"] ?: base.align,
        )
    }
}

private class HtmlDrawing(private val context: Context, private val links: LinkHandler) {
    /** A block with its children; a run of inline ones becomes one text. */
    fun box(tag: HtmlTag, around: Look): View {
        val look = around.inside(tag)
        val style = tag.style
        val isGrid = style["display"]?.contains("grid") == true
        val isRow = tag.name == "tr" || (style["display"]?.contains("flex") == true && style["flex-direction"]?.startsWith("column") != true)
        val gap = HtmlPreview.length(style["gap"])?.let(context::dp)?.toInt() ?: 0
        val children = children(tag, look, isolates = isRow || isGrid)
        val inner: ViewGroup = if (isRow || isGrid) {
            HtmlRow(context, gap, if (isGrid) HtmlPreview.columns(style["grid-template-columns"]) else 0, tag.name == "tr", style)
        } else {
            LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        }
        val centers = style["align-items"] == "center" && !isRow
        children.forEachIndexed { index, (child, view) ->
            val params = LinearLayout.LayoutParams(if (centers) ViewGroup.LayoutParams.WRAP_CONTENT else ViewGroup.LayoutParams.MATCH_PARENT, -2)
            val sides = sides(child?.style.orEmpty(), "margin")
            val space = if (child?.style.orEmpty().keys.any { it.startsWith("margin") }) 0 else defaultMargin(child?.name)
            params.topMargin = sides[0] + if (index == 0) 0 else gap + space
            params.bottomMargin = sides[2]
            params.leftMargin = sides[3]
            params.rightMargin = sides[1]
            if (centers || isCentered(child)) params.gravity = Gravity.CENTER_HORIZONTAL
            if (child != null && look.align == "center" && child.style["display"]?.startsWith("inline") == true) {
                params.gravity = Gravity.CENTER_HORIZONTAL
                params.width = ViewGroup.LayoutParams.WRAP_CONTENT
            }
            inner.addView(view, params)
        }
        val padding = sides(style, "padding")
        when (tag.name) {
            "ul", "ol" -> if (style.keys.none { it.startsWith("padding") }) padding[3] = context.dp(4)
            "td", "th" -> if (style.keys.none { it.startsWith("padding") }) padding.indices.forEach { padding[it] = context.dp(6) }
            "button" -> if (style.keys.none { it.startsWith("padding") }) {
                padding[0] = context.dp(8); padding[2] = padding[0]; padding[1] = context.dp(14); padding[3] = padding[1]
            }
            "hr" -> inner.minimumHeight = context.dp(1)
        }
        inner.setPadding(padding[3], padding[0], padding[1], padding[2])
        inner.background = background(tag)
        return HtmlBox(context, style, inner).takeIf { it.isNeeded } ?: inner.also { (it.parent as? ViewGroup)?.removeView(it) }
    }

    private fun isCentered(tag: HtmlTag?) = tag != null && tag.style["margin"]?.endsWith("auto") == true

    private fun defaultMargin(name: String?) = context.dp(
        when (name) {
            "p", "ul", "ol", "table", "pre", "blockquote", "h4", "h5", "h6" -> 10
            "h1", "h2", "h3" -> 14
            "hr" -> 12
            "li" -> 4
            else -> 0
        },
    )

    private fun children(tag: HtmlTag, look: Look, isolates: Boolean): List<Pair<HtmlTag?, View>> {
        val result = mutableListOf<Pair<HtmlTag?, View>>()
        var line = SpannableStringBuilder()
        fun flush() {
            while (line.isNotEmpty() && line.last().isWhitespace()) line.delete(line.length - 1, line.length)
            if (line.isNotEmpty()) result += null to label(line, look)
            line = SpannableStringBuilder()
        }
        val marker = if (tag.name == "ol") 1 else 0
        tag.children.filterIsInstance<HtmlTag>().filter { it.name == "li" }.forEachIndexed { index, item ->
            if (tag.name in setOf("ul", "ol") && tag.style["list-style"] != "none" && tag.style["list-style-type"] != "none") {
                item.children.add(0, if (marker > 0) "${index + marker}. " else "• ")
            }
        }
        for (child in tag.children) {
            when {
                child is String -> append(line, if (tag.name == "pre") child else HtmlPreview.collapsed(child), look, tag.link, tag.name == "pre")
                child is HtmlTag && child.isInline && !isolates -> inline(line, child, look, tag.link)
                child is HtmlTag -> {
                    flush()
                    result += child to box(child, look)
                }
            }
        }
        flush()
        return result
    }

    private fun inline(line: SpannableStringBuilder, tag: HtmlTag, around: Look, link: String?) {
        if (tag.name == "br") {
            line.append("\n")
            return
        }
        val look = around.inside(tag)
        val start = line.length
        for (child in tag.children) {
            if (child is HtmlTag) inline(line, child, look, tag.link ?: link) else append(line, HtmlPreview.collapsed(child as String), look, tag.link ?: link, false)
        }
        fun set(span: Any) = line.setSpan(span, start, line.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        if (tag.name == "u") set(UnderlineSpan())
        if (tag.name == "s" || tag.name == "del") set(StrikethroughSpan())
        (HtmlPreview.color(tag.style["background"] ?: tag.style["background-color"]) ?: if (tag.name == "mark") Color.YELLOW else null)
            ?.let { set(BackgroundColorSpan(it)) }
    }

    private fun append(line: SpannableStringBuilder, text: String, look: Look, link: String?, isPlain: Boolean) {
        val words = if (!isPlain && (line.isEmpty() || line.last().isWhitespace())) text.trimStart() else text
        if (words.isEmpty()) return
        val start = line.length
        line.append(words)
        fun set(span: Any) = line.setSpan(span, start, line.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        // A link's own color comes last, so the text keeps the author's.
        link?.let { url ->
            set(object : ClickableSpan() {
                override fun onClick(widget: View) = links.open(url)
            })
        }
        set(ForegroundColorSpan(look.color))
        set(AbsoluteSizeSpan(context.sp(look.size).toInt()))
        val face = (if (look.isBold) Typeface.BOLD else 0) or (if (look.isItalic) Typeface.ITALIC else 0)
        if (face != 0) set(StyleSpan(face))
        if (look.isMono) set(TypefaceSpan("monospace"))
    }

    private fun label(text: CharSequence, look: Look) = TextView(context).apply {
        setTextColor(look.color)
        this.text = text
        movementMethod = LinkMovementMethod.getInstance()
        setLineSpacing(0f, 1.2f)
        gravity = when (look.align) {
            "center" -> Gravity.CENTER_HORIZONTAL
            "right", "end" -> Gravity.END
            else -> Gravity.START
        }
    }

    private fun sides(style: Map<String, String>, name: String): IntArray {
        val all = style[name]?.split(' ')?.filter { it.isNotEmpty() }?.map { HtmlPreview.length(it) ?: 0f } ?: listOf(0f)
        val sides = floatArrayOf(all[0], all.getOrElse(1) { all[0] }, all.getOrElse(2) { all[0] }, all.getOrElse(3) { all.getOrElse(1) { all[0] } })
        listOf("top", "right", "bottom", "left").forEachIndexed { index, side ->
            HtmlPreview.length(style["$name-$side"])?.let { sides[index] = it }
        }
        return IntArray(4) { context.dp(sides[it].coerceIn(0f, 200f)).toInt() }
    }

    private fun background(tag: HtmlTag): GradientDrawable? {
        val style = tag.style
        val fill = HtmlPreview.color(style["background"] ?: style["background-color"])
            ?: when (tag.name) {
                "hr" -> 0xFFD1D1D6.toInt()
                "button" -> 0xFFE5E5EA.toInt()
                else -> null
            }
        val line = style["border"]?.takeIf { it != "none" && it != "0" }
        if (fill == null && line == null) return null
        return GradientDrawable().apply {
            setColor(fill ?: Color.TRANSPARENT)
            cornerRadius = when {
                style["border-radius"]?.endsWith("%") == true -> context.dp(999f)
                else -> context.dp(HtmlPreview.length(style["border-radius"]?.substringBefore(' ')) ?: 0f)
            }
            if (line != null) {
                val width = HtmlPreview.length(line.substringBefore(' ')) ?: 1f
                setStroke(max(1, context.dp(width).toInt()), HtmlPreview.color(line.substringAfter(' ')) ?: Color.GRAY)
            }
        }
    }
}

/** Gives its child the width and height its style asks for. */
@SuppressLint("ViewConstructor")
private class HtmlBox(context: Context, style: Map<String, String>, private val child: View) : ViewGroup(context) {
    private val share = style["width"]?.takeIf { it.endsWith("%") }?.dropLast(1)?.let(HtmlPreview::number)?.div(100)?.takeIf { it in 0f..<1f }
    private val fixed = HtmlPreview.length(style["width"])
    private val limit = HtmlPreview.length(style["max-width"])
    private val tall = HtmlPreview.length(style["height"] ?: style["min-height"])

    /** How much of a row's free width it takes. */
    val weight = HtmlPreview.number(style["flex"]?.substringBefore(' ')) ?: HtmlPreview.number(style["flex-grow"]) ?: 0f
    val isNeeded = share != null || fixed != null || limit != null || tall != null || weight > 0

    init {
        addView(child)
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val room = MeasureSpec.getSize(widthSpec)
        val mode = MeasureSpec.getMode(widthSpec)
        val wanted = when {
            share != null -> (room * share).toInt()
            fixed != null -> if (mode == MeasureSpec.UNSPECIFIED) dp(fixed).toInt() else min(room, dp(fixed).toInt())
            limit != null && (mode == MeasureSpec.UNSPECIFIED || room > dp(limit)) -> dp(limit).toInt()
            else -> null
        }
        val spec = when {
            wanted == null -> widthSpec
            share == null && fixed == null && mode != MeasureSpec.EXACTLY -> MeasureSpec.makeMeasureSpec(wanted, MeasureSpec.AT_MOST)
            else -> MeasureSpec.makeMeasureSpec(wanted, MeasureSpec.EXACTLY)
        }
        child.minimumHeight = tall?.let { dp(it).toInt() } ?: 0
        child.measure(spec, MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        setMeasuredDimension(child.measuredWidth, child.measuredHeight)
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) =
        child.layout(0, 0, right - left, bottom - top)
}

/** Children side by side: a row that shrinks or wraps when it is too wide, or a grid of equal columns. */
@SuppressLint("ViewConstructor")
private class HtmlRow(
    context: Context, private val gap: Int, private val columns: Int, private val isTable: Boolean, private val style: Map<String, String>,
) : ViewGroup(context) {
    private val wraps = style["flex-wrap"] == "wrap"
    private var lines = emptyList<List<View>>()

    override fun generateLayoutParams(params: LayoutParams) = LinearLayout.LayoutParams(params)

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val room = max(0, MeasureSpec.getSize(widthSpec) - paddingLeft - paddingRight)
        val children = (0 until childCount).map(::getChildAt)
        val free = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        fun exact(view: View, width: Int) = view.measure(MeasureSpec.makeMeasureSpec(max(0, width), MeasureSpec.EXACTLY), free)
        val equal = if (isTable) children.size else columns
        if (equal > 0) {
            lines = children.chunked(equal)
            children.forEach { exact(it, (room - gap * (equal - 1)) / equal) }
        } else {
            children.forEach { it.measure(MeasureSpec.makeMeasureSpec(room, MeasureSpec.AT_MOST), free) }
            lines = if (wraps) wrapped(children, room) else listOf(children)
            for (line in lines) {
                val spare = room - gap * (line.size - 1) - line.sumOf { it.measuredWidth }
                val weights = line.sumOf { weight(it).toDouble() }.toFloat()
                if (weights > 0) {
                    val fixed = line.filter { weight(it) == 0f }.sumOf { it.measuredWidth }
                    val shared = room - gap * (line.size - 1) - fixed
                    line.filter { weight(it) > 0 }.forEach { exact(it, (shared * weight(it) / weights).toInt()) }
                } else if (spare < 0) {
                    val total = line.sumOf { it.measuredWidth }.coerceAtLeast(1)
                    line.forEach { exact(it, it.measuredWidth + (spare.toLong() * it.measuredWidth / total).toInt()) }
                }
            }
        }
        val height = lines.sumOf { line -> line.maxOfOrNull { it.measuredHeight } ?: 0 } + gap * max(0, lines.size - 1)
        val wide = lines.maxOfOrNull { line -> line.sumOf { it.measuredWidth } + gap * (line.size - 1) } ?: 0
        val width = if (MeasureSpec.getMode(widthSpec) == MeasureSpec.EXACTLY) room else min(room, wide)
        setMeasuredDimension(width + paddingLeft + paddingRight, max(suggestedMinimumHeight, height + paddingTop + paddingBottom))
    }

    private fun weight(view: View) = (view as? HtmlBox)?.weight ?: 0f

    private fun wrapped(children: List<View>, room: Int): List<List<View>> {
        val result = mutableListOf<MutableList<View>>()
        var used = 0
        for (child in children) {
            if (result.isEmpty() || used + gap + child.measuredWidth > room) {
                result += mutableListOf(child)
                used = child.measuredWidth
            } else {
                result.last() += child
                used += gap + child.measuredWidth
            }
        }
        return result
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val room = width - paddingLeft - paddingRight
        val content = lines.sumOf { line -> line.maxOfOrNull { it.measuredHeight } ?: 0 } + gap * max(0, lines.size - 1)
        val isMiddle = style["align-items"] == "center"
        var y = paddingTop + if (isMiddle) max(0, height - paddingTop - paddingBottom - content) / 2 else 0
        for (line in lines) {
            val high = line.maxOfOrNull { it.measuredHeight } ?: 0
            val spare = max(0, room - line.sumOf { it.measuredWidth } - gap * (line.size - 1))
            var x = paddingLeft
            var between = gap
            if (columns == 0) {
                when (style["justify-content"]) {
                    "center" -> x += spare / 2
                    "flex-end", "end", "right" -> x += spare
                    "space-between" -> if (line.size > 1) between += spare / (line.size - 1)
                    "space-around", "space-evenly" -> {
                        between += spare / (line.size + 1)
                        x += spare / (line.size + 1)
                    }
                }
            }
            for (child in line) {
                // Cards beside each other are equally tall unless the author centers them.
                val tall = if (isMiddle || style["align-items"]?.endsWith("start") == true) child.measuredHeight else high
                val childTop = y + if (isMiddle) (high - child.measuredHeight) / 2 else 0
                child.layout(x, childTop, x + child.measuredWidth, childTop + tall)
                x += child.measuredWidth + between
            }
            y += high + gap
        }
    }
}
