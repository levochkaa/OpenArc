package com.levochkaa.openarc.ui.settings

import android.content.Context
import android.text.Html
import android.text.method.LinkMovementMethod
import android.view.View
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed

/** The projects OpenArc is made of, from the credits page every platform ships. */
class LicensesScreen(context: Context, private val shell: Shell) : SettingsList(context) {
    private val notices = Notice.read(context.assets.open("Credits.html").bufferedReader().use { it.readText() })
        .sortedWith(compareBy(collator()) { it.name })

    override val title get() = context.getString(R.string.oa_open_source_licenses)

    override fun ListBuilder.build() {
        section {
            notices.forEachIndexed { index, notice ->
                add(ListRow.Item("notice.$index", notice.name, accessory = ListRow.Accessory.CHEVRON) { push(NoticeScreen(context, shell, notice)) })
            }
        }
    }
}

internal class Notice(val name: String, val html: String) {
    companion object {
        /** The page's part under each second-level heading; what comes before the first is OpenArc's own. */
        fun read(page: String): List<Notice> {
            val body = page.substringAfter("<body>").substringBeforeLast("</body>")
            return body.split("<h2>").mapIndexed { index, part ->
                val heading = if (index == 0) "</h1>" else "</h2>"
                val name = if (index == 0) "OpenArc" else Html.fromHtml(part.substringBefore(heading), Html.FROM_HTML_MODE_COMPACT).toString()
                Notice(name.trim(), part.substringAfter(heading))
            }
        }

        /** [Html] folds the line breaks of a license's preformatted text. */
        fun text(html: String): CharSequence = Html.fromHtml(
            Regex("<pre>(.*?)</pre>", RegexOption.DOT_MATCHES_ALL).replace(html) { block ->
                "<p>" + block.groupValues[1].trim().replace("\n", "<br>") + "</p>"
            },
            Html.FROM_HTML_MODE_COMPACT,
        ).trim()
    }
}

private class NoticeScreen(context: Context, private val shell: Shell, private val notice: Notice) : Screen(context) {
    override val title get() = notice.name

    override fun createView(): View {
        val text = context.text(TextStyle.SUBHEADLINE, linked(Notice.text(notice.html))).apply {
            themed { setLinkTextColor(it.blue) }
            movementMethod = LinkMovementMethod.getInstance()
            // Licenses are in English, whatever the interface's direction.
            textDirection = View.TEXT_DIRECTION_LTR
            padding(dp(20), dp(12))
        }
        return androidx.core.widget.NestedScrollView(context).apply {
            clipToPadding = false
            isFillViewport = true
            addView(text)
        }
    }

    private fun linked(text: CharSequence): CharSequence = android.text.SpannableStringBuilder(text).apply {
        for (link in getSpans(0, length, android.text.style.URLSpan::class.java)) {
            val start = getSpanStart(link)
            val end = getSpanEnd(link)
            removeSpan(link)
            setSpan(object : android.text.style.ClickableSpan() {
                override fun onClick(view: View) = shell.open(link.url)
            }, start, end, 0)
        }
    }
}
