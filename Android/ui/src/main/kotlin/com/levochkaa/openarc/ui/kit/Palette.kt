package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.graphics.Typeface
import android.os.Build
import android.util.TypedValue
import android.view.ContextThemeWrapper
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import com.levochkaa.openarc.ui.R

/** The iOS system colors the screens use, light and dark. */
class Palette private constructor(val isDark: Boolean) {
    val label = if (isDark) 0xFFFFFFFF.toInt() else 0xFF000000.toInt()
    val secondaryLabel = if (isDark) 0x99EBEBF5.toInt() else 0x993C3C43.toInt()
    val tertiaryLabel = if (isDark) 0x4DEBEBF5 else 0x4D3C3C43
    val placeholder = tertiaryLabel
    val separator = if (isDark) 0x99545458.toInt() else 0x493C3C43
    val background = if (isDark) 0xFF000000.toInt() else 0xFFFFFFFF.toInt()

    /** Behind a grouped list, and its rows. In a sheet the dark ones are a step lighter, as a raised surface is. */
    val groupedBackground = if (isDark) 0xFF1C1C1E.toInt() else 0xFFF2F2F7.toInt()
    val groupedRow = if (isDark) 0xFF2C2C2E.toInt() else 0xFFFFFFFF.toInt()
    val elevated = if (isDark) 0xFF2C2C2E.toInt() else 0xFFFFFFFF.toInt()
    val fill = if (isDark) 0x5C787880 else 0x33787880
    val secondaryFill = if (isDark) 0x52787880 else 0x29787880
    val tertiaryFill = if (isDark) 0x3D767680 else 0x1F767680
    val pressed = if (isDark) 0x1FFFFFFF else 0x14000000

    val blue = if (isDark) 0xFF0A84FF.toInt() else 0xFF007AFF.toInt()
    val red = if (isDark) 0xFFFF453A.toInt() else 0xFFFF3B30.toInt()
    val green = if (isDark) 0xFF30D158.toInt() else 0xFF34C759.toInt()
    val orange = if (isDark) 0xFFFF9F0A.toInt() else 0xFFFF9500.toInt()
    val yellow = if (isDark) 0xFFFFD60A.toInt() else 0xFFFFCC00.toInt()
    val purple = if (isDark) 0xFFBF5AF2.toInt() else 0xFFAF52DE.toInt()
    val indigo = if (isDark) 0xFF5E5CE6.toInt() else 0xFF5856D6.toInt()
    val teal = if (isDark) 0xFF40C8E0.toInt() else 0xFF30B0C7.toInt()
    val gray = 0xFF8E8E93.toInt()

    companion object {
        private val light = Palette(false)
        private val dark = Palette(true)

        fun of(context: Context): Palette = if (context.isNight) dark else light

        fun of(isDark: Boolean): Palette = if (isDark) dark else light
    }
}

val Context.isNight: Boolean
    get() = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES

/** A context whose views are dark, or light, whatever the system is. */
fun Context.withNight(isNight: Boolean): Context = NightContext(this).apply {
    applyOverrideConfiguration(
        Configuration().apply {
            fontScale = 0f
            uiMode = if (isNight) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
        },
    )
}

private class NightContext(context: Context) : ContextThemeWrapper(context, 0) {
    /** Before Android 13 the app sets its language on the activity's resources, which these do not follow. */
    override fun getResources(): Resources {
        val own = super.getResources()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) return own
        val locales = baseContext.resources.configuration.locales
        if (own.configuration.locales != locales) {
            @Suppress("DEPRECATION") // As the activity's own are changed.
            own.updateConfiguration(Configuration(own.configuration).apply { setLocales(locales) }, own.displayMetrics)
        }
        return own
    }
}

/**
 * Applies [style] now and again when the system switches between light and dark or changes the font size: the activity
 * is not recreated, so whatever depends on them is set here. A second call on a view adds to the first.
 */
fun <T : View> T.themed(style: T.(Palette) -> Unit): T {
    @Suppress("UNCHECKED_CAST")
    val before = getTag(R.id.kit_theme) as? (() -> Unit)
    val apply = { style(Palette.of(context)) }
    setTag(R.id.kit_theme, if (before == null) apply else ({ before(); apply() }))
    apply()
    return this
}

/**
 * Runs every [themed] block under this view; the window's root calls it on a configuration change. Children go first, as
 * when they were made: a view may set the colors of a label inside it.
 */
fun View.refreshTheme() {
    if (this is ViewGroup) for (index in 0 until childCount) getChildAt(index).refreshTheme()
    @Suppress("UNCHECKED_CAST")
    (getTag(R.id.kit_theme) as? (() -> Unit))?.invoke()
}

/** The iOS text styles at the default size; sizes follow the person's font size. */
enum class TextStyle(val size: Float, val weight: Int = 400) {
    LARGE_TITLE(34f, 700),
    TITLE1(28f, 400),
    TITLE2(22f, 700),
    TITLE3(20f, 600),
    HEADLINE(17f, 600),
    BODY(17f),
    CALLOUT(16f),
    SUBHEADLINE(15f),
    FOOTNOTE(13f),
    CAPTION(12f),
}

fun TextView.textStyle(style: TextStyle, weight: Int = style.weight) = themed { font(style.size, weight) }

/** Sets the size now only; wrap it in [themed] or use [textStyle] unless the view is rebound anyway. */
fun TextView.font(size: Float, weight: Int = 400) {
    setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
    typeface = Typeface.create(Typeface.DEFAULT, weight, false)
}
