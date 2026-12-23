package com.levochkaa.openarc.engine.chromium

import android.content.Context
import android.os.Build
import android.preference.PreferenceManager
import androidx.core.content.edit
import org.chromium.chrome.browser.preferences.ChromePreferenceKeys

/**
 * The app's language for Chromium before Android 13, where the system does not keep it. Chromium has a setting of its own
 * for that and reads it before anything else; when the language changes while it starts, it ends the app.
 */
object ChromiumLanguage {
    /** Call it before the application takes [base]. An empty [tag] is the system's language. */
    fun set(base: Context, tag: String) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) return
        @Suppress("DEPRECATION") // Chromium reads this very file.
        val preferences = PreferenceManager.getDefaultSharedPreferences(base)
        val key = ChromePreferenceKeys.APPLICATION_OVERRIDE_LANGUAGE
        if (preferences.getString(key, null).orEmpty() == tag) return
        preferences.edit { if (tag.isEmpty()) remove(key) else putString(key, tag) }
    }
}
