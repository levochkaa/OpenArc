package com.levochkaa.openarc.engine.chromium

import android.app.ActivityManager
import android.content.ComponentCallbacks2
import android.content.Context
import android.content.res.Configuration
import kotlin.math.ceil

/**
 * Keeps the pages shown last and puts the others to sleep: each live page has a process of its own, and Android holds
 * an app to a share of the device's memory (docs/android-engine.md).
 */
internal class SleepingPages(context: Context, private val pages: () -> List<ChromiumPage>) : ComponentCallbacks2 {
    private val limit = limit(
        ActivityManager.MemoryInfo().also(context.getSystemService(ActivityManager::class.java)::getMemoryInfo).totalMem,
    )

    init {
        context.registerComponentCallbacks(this)
    }

    fun settle(limit: Int = this.limit) = surplus(pages().filter { it.isAwake }, limit) { it.lastShown }.forEach { it.sleep() }

    /** Another app is in front. Android tells of that by itself only while no page plays or downloads anything. */
    fun onLeft() = settle(limit / 2)

    override fun onTrimMemory(level: Int) = settle(if (level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND) 1 else limit / 2)

    @Deprecated("Android calls onTrimMemory")
    override fun onLowMemory() = Unit

    override fun onConfigurationChanged(newConfig: Configuration) = Unit

    companion object {
        /** One page behind the one on screen for each gigabyte of the device's memory. */
        fun limit(memory: Long): Int = ceil(memory / (1L shl 30).toDouble()).toInt().coerceIn(3, 16)

        fun <T> surplus(pages: List<T>, limit: Int, lastShown: (T) -> Long): List<T> = pages.sortedByDescending(lastShown).drop(limit)
    }
}
