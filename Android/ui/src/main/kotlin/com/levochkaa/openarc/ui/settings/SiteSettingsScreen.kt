package com.levochkaa.openarc.ui.settings

import android.content.Context
import androidx.core.net.toUri
import com.levochkaa.openarc.data.privacy.SiteChoices
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.withNight
import kotlin.math.abs

/** Settings for the site of the open page. A change of what is blocked loads the page again once the sheet is gone. */
class SiteSettingsScreen(context: Context, private val shell: Shell) : SettingsList(context.withNight(true)) {
    private val privacy = shell.services.privacy
    private val sites = shell.services.sites
    private val engine = shell.services.engine
    private val tab = shell.workspace.state.value.selectedTab
    private val url = tab?.url.orEmpty()
    private val origin = url.toUri().run { "$scheme://$encodedAuthority" }
    private val blockedBefore = siteKinds.filter { privacy.blocks(it, url) }

    override val title get() = context.getString(R.string.oa_site_settings)

    override val changes get() = listOf(privacy.state)

    override fun ListBuilder.build() {
        val palette = Palette.of(context)
        val host = SiteChoices.host(url) ?: return section { add(appSettings()) }
        section("blocking", context.getString(R.string.oa_arg_settings, host)) {
            for (kind in siteKinds) {
                add(
                    ListRow.Switch(
                        kind.name, context.blockTitle(kind), privacy.blocks(kind, url),
                        symbol = when (kind) {
                            Kind.ADS -> "hand.raised.fill"
                            Kind.COOKIE_BANNERS -> "rectangle.bottomthird.inset.filled"
                            Kind.TRACKERS -> "eyeglasses"
                            Kind.ANNOYANCES -> "macwindow"
                        },
                        tile = when (kind) {
                            Kind.ADS -> palette.red
                            Kind.COOKIE_BANNERS -> palette.orange
                            Kind.TRACKERS -> palette.yellow
                            Kind.ANNOYANCES -> palette.teal
                        },
                        // Turned off in Settings, it is off everywhere.
                        isEnabled = privacy.state.value.blocks(kind),
                    ) { privacy.setBlocks(kind, it, url) },
                )
            }
        }
        section("page") {
            add(
                ListRow.Switch(
                    "dark", context.getString(R.string.oa_adaptive_dark_mode), sites.isDarkModeOn(url),
                    symbol = "moon.fill", tile = palette.indigo,
                ) { sites.setDarkMode(it, url) },
            )
            add(
                ListRow.Switch(
                    "bar", context.getString(R.string.oa_collapse_bottom_bar), sites.collapsesBar(url),
                    symbol = "iphone.gen3", tile = palette.purple,
                ) { sites.setCollapsesBar(it, url) },
            )
            if (tab != null) {
                add(zoom(tab.pageId, palette))
                add(
                    ListRow.Switch(
                        "desktop", context.getString(R.string.oa_request_desktop_site),
                        shell.workspace.engine.prefersDesktopSite(tab.pageId), symbol = "desktopcomputer", tile = palette.blue,
                    ) { shell.workspace.engine.setPrefersDesktopSite(tab.pageId, it) },
                )
            }
        }
        section("permissions", footer = context.getString(R.string.oa_sites_remember_your_answer_tap_one_to_change_it)) {
            val saved = engine.permissions(origin)
            for (permission in PagePermission.entries) {
                val look = look(permission, palette) ?: continue
                // The rest is rare, so it shows only once the site has asked.
                if (permission > PagePermission.NOTIFICATIONS && permission !in saved) continue
                add(permission(permission, look, saved[permission]))
            }
        }
        section("app") { add(appSettings()) }
    }

    private fun zoom(pageId: String, palette: Palette): ListRow {
        val current = shell.workspace.engine.textZoom(pageId)
        val levels = ZOOMS.map { it to context.percent(it) }
        return menuRow(
            "zoom", context.getString(R.string.oa_page_zoom), "textformat.size", palette.green, levels,
            ZOOMS.minBy { abs(it - current) },
        ) { shell.workspace.engine.setTextZoom(pageId, it) }
    }

    private class Look(val title: Int, val symbol: String, val color: Int)

    private fun look(permission: PagePermission, palette: Palette): Look? = when (permission) {
        PagePermission.CAMERA -> Look(R.string.oa_browser_site_setting_camera, "camera.fill", palette.gray)
        PagePermission.MICROPHONE -> Look(R.string.oa_browser_site_setting_microphone, "mic.fill", palette.red)
        PagePermission.LOCATION -> Look(R.string.oa_browser_site_setting_location, "location.fill", palette.blue)
        PagePermission.NOTIFICATIONS -> Look(R.string.oa_browser_site_setting_notifications, "bell.fill", palette.red)
        PagePermission.PROTECTED_MEDIA -> Look(R.string.oa_browser_settings_protected_video_section, "play.rectangle.fill", palette.indigo)
        PagePermission.MIDI -> Look(R.string.oa_browser_site_setting_midi, "pianokeys", palette.gray)
        PagePermission.CLIPBOARD -> Look(R.string.oa_browser_site_setting_clipboard, "doc.on.clipboard", palette.gray)
        // Chromium gives these without asking.
        PagePermission.SENSORS -> null
    }

    private fun permission(permission: PagePermission, look: Look, allowed: Boolean?) = menuRow(
        "permission.$permission", context.getString(look.title), look.symbol, look.color,
        listOf(
            null to context.getString(R.string.oa_browser_site_setting_ask),
            true to context.getString(R.string.oa_allow),
            false to context.getString(R.string.oa_block),
        ),
        allowed,
    ) { engine.setPermission(origin, permission, it) }

    private fun appSettings() = ListRow.Item(
        "app", context.getString(R.string.oa_app_settings), symbol = "gearshape.fill", tile = Palette.of(context).gray,
        accessory = ListRow.Accessory.CHEVRON,
    ) { dismiss { shell.show(ShellScreen.Settings) } }

    override fun onHide() {
        val current = shell.workspace.state.value.selectedTab ?: return
        if (current.id == tab?.id && siteKinds.filter { privacy.blocks(it, url) } != blockedBefore) shell.workspace.reload()
    }

    private companion object {
        val ZOOMS = listOf(0.5f, 0.75f, 0.85f, 1f, 1.15f, 1.25f, 1.5f, 1.75f, 2f, 2.5f, 3f)
    }
}
