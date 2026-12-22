package com.levochkaa.openarc.data.workspace

import android.net.Uri

/** What a widget and the app icon's shortcuts open the app to do, as `openarc://` links. */
enum class AppLink(val id: String) {
    /** Search in a new tab, the keyboard up. */
    SEARCH("search"),

    /** Search in a new tab by voice. */
    VOICE_SEARCH("voice-search"),

    /** A new tab, its search open. */
    NEW_TAB("new-tab"),

    /** The app icon picker. */
    APP_ICON("app-icon");

    val uri: Uri get() = Uri.parse("openarc://$id")

    companion object {
        /** The action a link names; null for any other link. */
        fun from(uri: Uri): AppLink? {
            if (!uri.scheme.equals("openarc", ignoreCase = true)) return null
            return entries.firstOrNull { it.id.equals(uri.host, ignoreCase = true) }
        }
    }
}
