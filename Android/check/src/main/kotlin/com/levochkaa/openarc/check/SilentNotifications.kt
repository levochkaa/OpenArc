package com.levochkaa.openarc.check

import android.annotation.SuppressLint
import android.app.NotificationManager
import android.util.Log
import java.lang.reflect.Proxy

/**
 * Stands in for the system's notifications where a check runs without any: apksim's own service ends the process when
 * the app makes a channel, as every download does.
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi", "SoonBlockedPrivateApi")
internal object SilentNotifications {
    fun install() {
        try {
            val type = Class.forName("android.app.INotificationManager")
            val service = Proxy.newProxyInstance(type.classLoader, arrayOf(type)) { _, method, _ -> nothing(method.returnType) }
            NotificationManager::class.java.getDeclaredField("sService").apply { isAccessible = true }.set(null, service)
        } catch (problem: ReflectiveOperationException) {
            Log.w("OpenArc", "Notifications stay the simulator's own", problem)
        }
    }

    /** What a call answers that did nothing. */
    fun nothing(type: Class<*>): Any? = when (type) {
        Boolean::class.javaPrimitiveType -> true
        Int::class.javaPrimitiveType -> 0
        Long::class.javaPrimitiveType -> 0L
        else -> null
    }
}
