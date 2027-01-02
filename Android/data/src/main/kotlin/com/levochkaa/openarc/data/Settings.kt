package com.levochkaa.openarc.data

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import com.levochkaa.openarc.data.downloads.DownloadApps
import com.levochkaa.openarc.engine.AppLinks
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The app's own choices, kept on this device under the names the iOS app keeps them under. Main thread only. */
class Settings(context: Context) {
    val preferences: SharedPreferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    val searchEngine = text("BrowserMobileSettings.searchEngine", "google")
    val aiSearch = text("BrowserMobileSettings.aiSearch", "googleAI")
    val askAIFirst = flag("BrowserMobileSettings.askAIFirst", false)
    val autoOpenKeyboard = flag("BrowserMobileSettings.autoOpenKeyboard", true)

    /** An [AppLinks] by its id. Until 0.6.7 it was a flag, as iOS has it. */
    val appLinks = text(
        "BrowserMobileSettings.appLinks",
        (if (preferences.getBoolean("BrowserMobileSettings.opensAppLinksInApps", true)) AppLinks.OPEN_APP else AppLinks.STAY).id,
    )

    /** Android's own: the app that gets a download, as [DownloadApps] names it. */
    val downloadApp = text("BrowserMobileSettings.downloadApp", DownloadApps.OPENARC)
    val blockPopups = flag("BrowserMobileSettings.blockPopups", true)
    val httpsOnly = flag("BrowserMobileSettings.httpsOnly", true)

    /** Android's own: Safari tells no site the device. */
    val hidesDevice = flag("BrowserMobileSettings.hidesDevice", false)

    /** The anonymous mark once a day that the app was used. */
    val sendsUsageMark = flag("BrowserMobileSettings.sendsUsageMark", true)

    /** Whether the device has a tablet's screen; a foldable's counts once the app has started on it. */
    val hasLargeScreen: Boolean = preferences.getBoolean(LARGE_SCREEN, false) ||
        (context.resources.configuration.smallestScreenWidthDp >= 600).also { if (it) preferences.edit { putBoolean(LARGE_SCREEN, true) } }

    /** `cards` or `grid`. */
    val tabLayout = text("BrowserMobileSettings.tabLayout", if (hasLargeScreen) "grid" else "cards")

    /** `floating` over the page on glass, `address` with the site's name in it too, or `docked` to the window's edge. */
    val barStyle = text("BrowserMobileSettings.barStyle", "floating")

    /** Null until chosen; [movesRecent] is what counts. */
    val moveRecentToEnd = choice("BrowserMobileSettings.moveRecentToEnd")

    /** Whether the switcher puts the tab opened last at the end: with cards, not with the grid. */
    val movesRecent: Boolean get() = moveRecentToEnd.value ?: (tabLayout.value == "cards")

    /** Scrolling down takes the bar off the screen instead of leaving a strip over the system's navigation. */
    val hidesBottomBar = flag("BrowserMobileSettings.hidesBottomBar", false)

    /** The page shows blurred under the status bar and at the bottom bar; off, it ends at a solid band. */
    val blursUnderBars = flag("BrowserMobileSettings.blursUnderBars", true)

    /** A flick carries a page half as far. */
    val smoothScrolling = flag("BrowserMobileSettings.smoothScrolling", false)
    val desktopUnfolded = flag("BrowserMobileSettings.desktopUnfolded", false)

    /** The languages added for Voice Search in their order, and the checked one; empty follows the keyboard. */
    val voiceLanguages = list("browser.settings.voiceSearchLanguages")
    val voiceLanguage = text("browser.settings.voiceSearchLanguage", "")

    /** The app's language as a BCP 47 tag; empty follows the system. */
    val appLanguage = text("browser.settings.appLanguage", "")

    /** Android's own: whether the glass bends and shines over its blur and whether motion is off. */
    val glassEffects = flag("BrowserMobileSettings.glassEffects", true)
    val reduceMotion = flag("BrowserMobileSettings.reduceMotion", false)

    /** `stable`, or `beta` for pre-releases too; a copy that updates itself reads it. */
    val updateChannel = text("browser.settings.updateChannel", "stable")

    /** A choice others watch. Setting [value] saves it. */
    class Setting<T>(initial: T, private val save: (T) -> Unit) {
        private val state = MutableStateFlow(initial)

        val flow: StateFlow<T> = state.asStateFlow()

        var value: T
            get() = state.value
            set(new) {
                if (new == state.value) return
                save(new)
                state.value = new
            }
    }

    fun flag(key: String, default: Boolean): Setting<Boolean> =
        Setting(preferences.getBoolean(key, default)) { preferences.edit { putBoolean(key, it) } }

    /** Null until chosen. */
    fun choice(key: String): Setting<Boolean?> =
        Setting(if (preferences.contains(key)) preferences.getBoolean(key, false) else null) {
            preferences.edit { if (it == null) remove(key) else putBoolean(key, it) }
        }

    fun text(key: String, default: String): Setting<String> =
        Setting(preferences.getString(key, null) ?: default) { preferences.edit { putString(key, it) } }

    fun number(key: String, default: Int): Setting<Int> =
        Setting(preferences.getInt(key, default)) { preferences.edit { putInt(key, it) } }

    fun texts(key: String): Setting<Set<String>> =
        Setting(preferences.getStringSet(key, null)?.toSet() ?: emptySet()) {
            preferences.edit { putStringSet(key, it.toSet()) }
        }

    /** Texts whose order counts. */
    fun list(key: String): Setting<List<String>> =
        Setting(preferences.getString(key, null)?.split('\n').orEmpty()) {
            preferences.edit { if (it.isEmpty()) remove(key) else putString(key, it.joinToString("\n")) }
        }

    private companion object {
        const val LARGE_SCREEN = "openarc.hasLargeScreen"
    }
}
