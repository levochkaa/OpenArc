package com.levochkaa.openarc.ui.kit

import android.os.Build
import android.view.Window
import android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
import android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
import androidx.core.view.WindowCompat

/** Whether the clock and its neighbors are dark, for a light background. */
var Window.hasDarkStatusIcons: Boolean
    get() = bars.isAppearanceLightStatusBars
    set(value) {
        bars.isAppearanceLightStatusBars = value
        set(APPEARANCE_LIGHT_STATUS_BARS, value)
    }

/** The same for the buttons or the handle at the bottom. */
var Window.hasDarkNavigationIcons: Boolean
    get() = bars.isAppearanceLightNavigationBars
    set(value) {
        bars.isAppearanceLightNavigationBars = value
        set(APPEARANCE_LIGHT_NAVIGATION_BARS, value)
    }

private val Window.bars get() = WindowCompat.getInsetsController(this, decorView)

/**
 * AndroidX sets only the older flags before Android 15. Android 11 needs them off for light icons, and the system ignores
 * them once Chromium has used the newer ones, so both are set.
 */
private fun Window.set(flag: Int, isOn: Boolean) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) insetsController?.setSystemBarsAppearance(if (isOn) flag else 0, flag)
}
