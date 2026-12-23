package com.levochkaa.openarc.ui.spaces

import android.content.Context
import android.graphics.drawable.Drawable
import android.graphics.drawable.InsetDrawable
import androidx.core.graphics.drawable.toDrawable
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.switcher.Favicons

/** What went wrong, above a list's rows; [retry] is null when trying again would not help. */
internal class Problem(val text: String, val retry: (() -> Unit)? = null)

internal fun ListBuilder.problem(context: Context, problem: Problem?, isEnabled: Boolean) {
    if (problem == null) return
    section("problem") {
        add(ListRow.Item("problem", problem.text, symbol = "exclamationmark.circle"))
        val retry = problem.retry ?: return@section
        add(ListRow.Item("retry", context.getString(R.string.oa_retry), role = ListRow.Role.ACTION, isEnabled = isEnabled) { retry() })
    }
}

/** The site's icon, small in a row's place for one; a gray [fallback] when there is none. */
internal fun Context.pageIcon(favicons: Favicons, url: String, fallback: String = "globe"): Drawable {
    val icon = if (isNight) favicons.iconOnDark(url) else favicons.icon(url)
    return icon?.let { InsetDrawable(it.toDrawable(resources), dp(4)) }
        ?: InsetDrawable(Symbols.drawable(this, fallback, 18f).apply { setTint(Palette.of(this@pageIcon).secondaryLabel) }, dp(4))
}
