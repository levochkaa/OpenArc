package com.levochkaa.openarc.gallery

import android.content.res.Configuration
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.os.LocaleList
import android.view.Gravity
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.system.SearchWidget

/** The Home Screen widget as a launcher makes it, in the sizes of two and four cells. `--es language ar`. */
class WidgetActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val locales = intent.getStringExtra("language")?.let(LocaleList::forLanguageTags) ?: resources.configuration.locales
        val context = createConfigurationContext(Configuration(resources.configuration).apply { setLocales(locales) })
        val column = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            layoutDirection = context.resources.configuration.layoutDirection
            background = GradientDrawable(GradientDrawable.Orientation.TL_BR, intArrayOf(0xFF6D8BC9.toInt(), 0xFF8E6BA8.toInt()))
        }
        for ((width, height) in listOf(110 to 110, 170 to 180, 310 to 110, 370 to 180)) {
            val host = FrameLayout(context)
            host.addView(SearchWidget.views(context, width).apply(context, host))
            column.addView(host, LinearLayout.LayoutParams(dp(width), dp(height)).apply { topMargin = dp(16) })
        }
        setContentView(column)
    }
}
