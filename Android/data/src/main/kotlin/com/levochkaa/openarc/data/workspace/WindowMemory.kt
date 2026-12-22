package com.levochkaa.openarc.data.workspace

import android.content.SharedPreferences
import androidx.core.content.edit

/**
 * What one window showed: its tab, its Space and the order of its stack. Android does not name windows, so a window
 * keeps its id in the activity's saved state, and a launch without one takes the window used last that is not open.
 */
internal class WindowMemory private constructor(private val preferences: SharedPreferences, val id: String) {
    private val key = "mobile.scene.$id"

    var tabId: String? by text(".tab")
    var spaceId: String? by text(".space")

    /** Tabs this window showed, the latest first. */
    var recent: List<String> by list(".recent")
    var switcher: List<String> by list(".switcher")

    fun detach() {
        attached.remove(id)
    }

    private fun text(suffix: String) = Saved({ it }, { it }, suffix)

    private fun list(suffix: String) =
        Saved({ it?.split('\n')?.filter(String::isNotEmpty).orEmpty() }, { it.joinToString("\n") }, suffix)

    private inner class Saved<T>(read: (String?) -> T, private val write: (T) -> String?, private val suffix: String) {
        private var value = read(preferences.getString(key + suffix, null))

        operator fun getValue(owner: Any?, property: kotlin.reflect.KProperty<*>): T = value

        operator fun setValue(owner: Any?, property: kotlin.reflect.KProperty<*>, new: T) {
            if (new == value) return
            value = new
            preferences.edit { putString(key + suffix, write(new)) }
        }
    }

    companion object {
        private const val WINDOWS = "mobile.scenes"
        private const val LIMIT = 12
        private val attached = HashSet<String>()

        /** Main thread only. [detach] frees the window for the next launch. */
        fun attach(preferences: SharedPreferences, savedId: String?, newId: () -> String): WindowMemory {
            val known = preferences.getString(WINDOWS, null)?.split('\n')?.filter(String::isNotEmpty).orEmpty()
            val id = savedId?.takeIf { it !in attached } ?: known.firstOrNull { it !in attached } ?: newId()
            attached.add(id)
            val windows = listOf(id) + (known - id)
            preferences.edit {
                putString(WINDOWS, windows.take(LIMIT).joinToString("\n"))
                for (old in windows.drop(LIMIT)) {
                    for (suffix in listOf(".tab", ".space", ".recent", ".switcher")) remove("mobile.scene.$old$suffix")
                }
            }
            return WindowMemory(preferences, id)
        }
    }
}
