package com.levochkaa.openarc.ui.settings

import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.Motion
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Whether the glass bends and shines and whether anything moves, by the person's choice. */
object Appearance {
    /** Follows the settings from launch on. */
    fun start(settings: Settings, scope: CoroutineScope) {
        scope.launch { settings.glassEffects.flow.collect { GlassLevel.hasEffects = it } }
        scope.launch { settings.reduceMotion.flow.collect { Motion.isReduced = it } }
    }
}
