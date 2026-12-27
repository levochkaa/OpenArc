package com.levochkaa.openarc.ui.search

import android.content.Context
import androidx.core.net.toUri
import com.levochkaa.openarc.data.privacy.SiteChoices
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.settings.blockTitle
import com.levochkaa.openarc.ui.settings.siteKinds
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge

/** What the page menu's Site Settings card offers for the site of the open page. */
internal class SiteControls(private val context: Context, private val shell: Shell) {
    /** The rows of one kind, which open together under a row of their own. */
    enum class Section { BLOCKING, PERMISSIONS }

    /** [id] is what checks call it, after `browser.siteSettings.`. */
    sealed class Control(val id: String, val title: String, val symbol: String, val section: Section?)

    class Switch(
        id: String, title: String, symbol: String, val isOn: Boolean, val isEnabled: Boolean = true, section: Section? = null,
        val set: (Boolean) -> Unit,
    ) : Control(id, title, symbol, section)

    /** The answer the site gets when it asks for something; null asks the person. */
    class Answer(id: String, title: String, symbol: String, val isAllowed: Boolean?, val set: (Boolean?) -> Unit) :
        Control(id, title, symbol, Section.PERMISSIONS)

    private val privacy = shell.services.privacy
    private val sites = shell.services.sites
    private val engine = shell.services.engine

    /** A choice here or in Settings changed. The engine tells of no change in a site's answers. */
    val changes: Flow<Unit> = merge(
        privacy.state, shell.services.settings.blockPopups.flow, sites.darkMode.flow, sites.darkModeExceptions.flow, sites.expandedBars.flow,
    ).map { }

    fun hasSite(url: String?): Boolean = url != null && SiteChoices.host(url) != null

    fun blocked(url: String): List<Kind> = siteKinds.filter { privacy.blocks(it, url) }

    fun of(url: String): List<Control> = buildList {
        for (kind in siteKinds) {
            // Turned off in Settings, it is off everywhere.
            val id = "block." + name(kind)
            add(Switch(id, context.blockTitle(kind), symbol(kind), privacy.blocks(kind, url), privacy.blocks(kind), Section.BLOCKING) {
                privacy.setBlocks(kind, it, url)
            })
        }
        add(Switch("adaptiveDarkMode", context.getString(R.string.oa_adaptive_dark_mode), "moon.fill", sites.isDarkModeOn(url)) {
            sites.setDarkMode(it, url)
        })
        add(Switch("collapseBar", context.getString(R.string.oa_collapse_bottom_bar), "iphone.gen3", sites.collapsesBar(url)) {
            sites.setCollapsesBar(it, url)
        })
        val origin = url.toUri().run { "$scheme://$encodedAuthority" }
        val saved = engine.permissions(origin)
        for (permission in PagePermission.entries) {
            val (title, symbol) = look(permission) ?: continue
            // The rest is rare, so it shows only once the site has asked.
            if (permission > PagePermission.NOTIFICATIONS && permission !in saved) continue
            add(Answer("permission." + permission.name.lowercase(), context.getString(title), symbol, saved[permission]) {
                engine.setPermission(origin, permission, it)
            })
        }
    }

    /** As the iOS app calls it. */
    private fun name(kind: Kind) = when (kind) {
        Kind.ADS -> "ads"
        Kind.COOKIE_BANNERS -> "cookieBanners"
        Kind.TRACKERS -> "trackers"
        Kind.ANNOYANCES -> "annoyances"
        Kind.POPUPS -> "popups"
    }

    private fun symbol(kind: Kind) = when (kind) {
        Kind.ADS -> "hand.raised.fill"
        Kind.COOKIE_BANNERS -> "rectangle.bottomthird.inset.filled"
        Kind.TRACKERS -> "eyeglasses"
        Kind.ANNOYANCES -> "macwindow"
        Kind.POPUPS -> "rectangle.on.rectangle"
    }

    private fun look(permission: PagePermission): Pair<Int, String>? = when (permission) {
        PagePermission.CAMERA -> R.string.oa_browser_site_setting_camera to "camera.fill"
        PagePermission.MICROPHONE -> R.string.oa_browser_site_setting_microphone to "mic.fill"
        PagePermission.LOCATION -> R.string.oa_browser_site_setting_location to "location.fill"
        PagePermission.NOTIFICATIONS -> R.string.oa_browser_site_setting_notifications to "bell.fill"
        PagePermission.PROTECTED_MEDIA -> R.string.oa_browser_settings_protected_video_section to "play.rectangle.fill"
        PagePermission.MIDI -> R.string.oa_browser_site_setting_midi to "pianokeys"
        PagePermission.CLIPBOARD -> R.string.oa_browser_site_setting_clipboard to "doc.on.clipboard"
        // Chromium gives these without asking.
        PagePermission.SENSORS -> null
    }
}
