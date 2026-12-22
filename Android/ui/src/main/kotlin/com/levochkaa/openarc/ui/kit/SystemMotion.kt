package com.levochkaa.openarc.ui.kit

import android.animation.ValueAnimator
import android.content.Context
import android.os.Build
import android.provider.Settings

/** The system's animation speed, which Android 13 and up tell the app and older ones keep in a setting. */
object SystemMotion {
    private var older = 1f

    val durationScale: Float
        get() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) ValueAnimator.getDurationScale() else older

    /** Reads the setting on Android 12 and older; call it when a window comes to the front. */
    fun refresh(context: Context) {
        older = Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f)
    }
}
