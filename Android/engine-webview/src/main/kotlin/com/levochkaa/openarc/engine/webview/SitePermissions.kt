package com.levochkaa.openarc.engine.webview

import android.content.Context
import androidx.core.content.edit
import com.levochkaa.openarc.engine.PagePermission
import uniffi.openarc_core.coreSitePermissionOrigin

/** What each site was allowed or refused for good. */
internal class SitePermissions(context: Context) {
    private val preferences by lazy { context.getSharedPreferences("openarc-webview-permissions", Context.MODE_PRIVATE) }

    fun of(url: String): Map<PagePermission, Boolean> {
        val origin = coreSitePermissionOrigin(url) ?: return emptyMap()
        return PagePermission.entries.filter { preferences.contains(key(origin, it)) }
            .associateWith { preferences.getBoolean(key(origin, it), false) }
    }

    fun set(url: String, permission: PagePermission, allowed: Boolean?) {
        val key = key(coreSitePermissionOrigin(url) ?: return, permission)
        preferences.edit { if (allowed == null) remove(key) else putBoolean(key, allowed) }
    }

    private fun key(origin: String, permission: PagePermission) = "$origin ${permission.name}"
}

/** The site as a question names it: its host on https, the whole origin on anything else. */
internal fun displayOrigin(url: String?): String =
    url?.let { coreSitePermissionOrigin(it) }.orEmpty().removePrefix("https://")
