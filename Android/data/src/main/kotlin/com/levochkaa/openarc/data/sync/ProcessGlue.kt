package com.levochkaa.openarc.data.sync

import android.app.Activity
import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import android.os.Bundle
import android.os.Handler
import com.levochkaa.openarc.data.account.AccountStore
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch

/** Starts the account with the process. Create it in `Application.onCreate`, before any activity starts. */
class ProcessGlue(private val application: Application, private val account: AccountStore) {
    private var startedActivities = 0

    fun start() {
        application.registerActivityLifecycleCallbacks(windows)
        application.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) = account.networkIsBack()
            },
            Handler(application.mainLooper),
        )
        MainScope().launch { account.start() }
    }

    private val windows = object : Application.ActivityLifecycleCallbacks {
        override fun onActivityStarted(activity: Activity) {
            if (++startedActivities == 1) account.setActive(true)
        }

        override fun onActivityStopped(activity: Activity) {
            if (--startedActivities == 0) account.setActive(false)
        }

        override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit

        override fun onActivityResumed(activity: Activity) = Unit

        override fun onActivityPaused(activity: Activity) = Unit

        override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

        override fun onActivityDestroyed(activity: Activity) = Unit
    }
}
