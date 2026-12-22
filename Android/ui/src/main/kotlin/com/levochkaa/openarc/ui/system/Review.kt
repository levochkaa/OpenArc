package com.levochkaa.openarc.ui.system

import android.app.Activity
import android.content.Context
import android.os.Build
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.system.ReviewRules

/** Asks for a rating in the store's own card, when [ReviewRules] says it is time. */
class Review(private val context: Context, settings: Settings) {
    private val rules =
        ReviewRules(settings.preferences, context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty())

    /** The person used the browser today. */
    fun recordActiveDay() = rules.recordActiveDay()

    /** The person went to the store by themselves. */
    fun recordRequest() = rules.recordRequest()

    /** Does nothing in an app that did not come from Google Play, or without [showCard]. */
    fun askIfDue(activity: Activity) {
        val show = showCard ?: return
        if (isFromPlay && rules.claimRequest()) show(activity)
    }

    private val isFromPlay: Boolean
        get() {
            val installer = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                context.packageManager.getInstallSourceInfo(context.packageName).installingPackageName
            } else {
                @Suppress("DEPRECATION")
                context.packageManager.getInstallerPackageName(context.packageName)
            }
            return installer == "com.android.vending"
        }

    companion object {
        /**
         * Google Play's card needs its library, `com.google.android.play:review`, which is closed source and not in the
         * app: an owner's decision. With it, set this to ReviewManagerFactory.create(…) with requestReviewFlow and
         * launchReviewFlow; nothing else changes.
         */
        var showCard: ((Activity) -> Unit)? = null
    }
}
