package com.levochkaa.openarc.ui.settings

import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.Motion
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** How much glass is drawn and whether anything moves, by the person's choice. */
object Appearance {
    /** Follows the settings from launch on. */
    fun start(settings: Settings, scope: CoroutineScope) {
        scope.launch { settings.glass.flow.collect { GlassLevel.override = level(it) } }
        scope.launch { settings.reduceMotion.flow.collect { Motion.isReduced = it } }
    }

    /** Null follows the device and its battery saver. */
    fun level(choice: String): GlassLevel? = when (choice) {
        "full" -> GlassLevel.best
        "simple" -> maxOf(GlassLevel.best, GlassLevel.BLUR)
        "off" -> GlassLevel.SOLID
        else -> null
    }

    /** Before Android 13 a simpler glass than the full one does not exist. */
    val choices: List<String>
        get() = if (GlassLevel.best == GlassLevel.LENS) listOf("auto", "full", "simple", "off") else listOf("auto", "full", "off")
}
