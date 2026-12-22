package com.levochkaa.openarc.data.system

import android.content.SharedPreferences
import androidx.core.content.edit
import java.time.Duration
import java.time.Instant
import java.time.ZoneId

/**
 * When the browser may ask for a rating: after three different days of use, once per version and at most every 125
 * days. All windows share the count. The store does not say whether it showed anything.
 */
class ReviewRules(private val preferences: SharedPreferences, private val version: String, private val zone: ZoneId = ZoneId.systemDefault()) {
    fun recordActiveDay(now: Instant = Instant.now()) {
        val days = preferences.getInt(DAYS, 0)
        if (days >= NEEDED_DAYS || time(LAST_DAY)?.let(::day) == day(now)) return
        preferences.edit {
            putLong(LAST_DAY, now.toEpochMilli())
            putInt(DAYS, days + 1)
        }
    }

    /** True when it is time to ask, which then counts as done. Call it only when the window can show the question. */
    fun claimRequest(now: Instant = Instant.now()): Boolean {
        if (preferences.getInt(DAYS, 0) < NEEDED_DAYS) return false
        if (version.isEmpty() || preferences.getString(VERSION, null) == version) return false
        if (time(LAST_REQUEST)?.let { Duration.between(it, now) < PAUSE } == true) return false
        recordRequest(now)
        return true
    }

    fun recordRequest(now: Instant = Instant.now()) = preferences.edit {
        putString(VERSION, version)
        putLong(LAST_REQUEST, now.toEpochMilli())
    }

    private fun day(instant: Instant) = instant.atZone(zone).toLocalDate()

    private fun time(key: String): Instant? = if (preferences.contains(key)) Instant.ofEpochMilli(preferences.getLong(key, 0)) else null

    private companion object {
        const val DAYS = "browser.review.days"
        const val LAST_DAY = "browser.review.lastDay"
        const val VERSION = "browser.review.version"
        const val LAST_REQUEST = "browser.review.lastRequest"
        const val NEEDED_DAYS = 3
        val PAUSE: Duration = Duration.ofDays(125)
    }
}
