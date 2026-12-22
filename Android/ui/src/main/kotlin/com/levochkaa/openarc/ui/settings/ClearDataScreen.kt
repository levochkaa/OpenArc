package com.levochkaa.openarc.ui.settings

import android.content.Context
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListScreen

class ClearDataScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    override val title get() = context.getString(R.string.clear_data)

    override fun ListBuilder.build() {}
}
