package com.levochkaa.openarc.ui.search

import android.content.Context
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListScreen

/** The sites the field searches by a shortcut. */
class SiteSearchScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    override val title: CharSequence = context.getString(R.string.browser_settings_site_search)

    override fun ListBuilder.build() {}
}
