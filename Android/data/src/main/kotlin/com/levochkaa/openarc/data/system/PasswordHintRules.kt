package com.levochkaa.openarc.data.system

import android.content.SharedPreferences
import androidx.core.content.edit

/** How often the browser says that no password manager is on: once a launch and window, three times in all. */
class PasswordHintRules(private val preferences: SharedPreferences) {
    private var isClaimed = false

    /** Whether to say it now, which counts. */
    fun claim(): Boolean {
        val shown = preferences.getInt(SHOWN, 0)
        if (isClaimed || shown >= LIMIT) return false
        isClaimed = true
        preferences.edit { putInt(SHOWN, shown + 1) }
        return true
    }

    private companion object {
        const val SHOWN = "openarc.passwordHints"
        const val LIMIT = 3
    }
}
