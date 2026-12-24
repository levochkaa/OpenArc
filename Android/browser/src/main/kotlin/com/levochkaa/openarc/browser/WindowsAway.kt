package com.levochkaa.openarc.browser

import android.app.Activity
import android.app.Application
import android.os.Bundle
import android.os.Handler
import android.os.Looper

/**
 * Calls [onAway] once the last window has left the screen. `onTrimMemory` says so too, but not while a service of the
 * app is in the foreground: a download or a playing page. Start it before any activity starts.
 */
internal class WindowsAway(private val app: Application, onAway: () -> Unit) : Application.ActivityLifecycleCallbacks {
    private val handler = Handler(Looper.getMainLooper())
    private val report = Runnable(onAway)
    private var started = 0

    fun start() = app.registerActivityLifecycleCallbacks(this)

    override fun onActivityStarted(activity: Activity) {
        started++
        handler.removeCallbacks(report)
    }

    /** A window that is made again, or follows another, starts right after. */
    override fun onActivityStopped(activity: Activity) {
        if (--started == 0) handler.postDelayed(report, 700)
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit

    override fun onActivityResumed(activity: Activity) = Unit

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

    override fun onActivityDestroyed(activity: Activity) = Unit
}
