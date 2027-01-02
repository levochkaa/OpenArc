package com.levochkaa.openarc.ui.settings

import android.content.Context
import android.text.format.DateUtils
import com.levochkaa.openarc.data.privacy.ExtraList
import com.levochkaa.openarc.data.privacy.PrivacyState
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.SwipeAction

/** The order the blocker's switches are listed in. */
internal val mainKinds = listOf(Kind.ADS, Kind.COOKIE_BANNERS, Kind.TRACKERS)

/** What a site can let through. */
internal val siteKinds = mainKinds + Kind.ANNOYANCES + Kind.POPUPS

internal fun Context.blockTitle(kind: Kind): String = getString(
    when (kind) {
        Kind.ADS -> R.string.oa_block_ads
        Kind.COOKIE_BANNERS -> R.string.oa_block_cookie_banners
        Kind.TRACKERS -> R.string.oa_block_trackers
        Kind.ANNOYANCES -> R.string.oa_hide_overlays_and_widgets
        Kind.POPUPS -> R.string.oa_block_pop_ups
    },
)

class PrivacyScreen(context: Context, private val shell: Shell) : SettingsList(context) {
    private val privacy = shell.services.privacy
    private val settings = shell.services.settings

    override val title get() = context.getString(R.string.oa_privacy_security)

    override val changes get() = listOf(privacy.state)

    override fun ListBuilder.build() {
        val state = privacy.state.value
        section("block", context.getString(R.string.oa_block), updateNote(state)) {
            for (kind in mainKinds) {
                add(ListRow.Switch(kind.name, context.blockTitle(kind), kind in state.blocked) { privacy.setBlocks(kind, it) })
            }
            add(extraSwitch(context, shell, ExtraList.ANNOYANCES, state))
            add(ListRow.Switch("popups", context.getString(R.string.oa_pop_ups), settings.blockPopups.value) { settings.blockPopups.value = it })
            add(ListRow.Item("more", context.getString(R.string.oa_more_block_lists), accessory = ListRow.Accessory.CHEVRON) {
                push(MoreBlockListsScreen(context, shell))
            })
            add(
                ListRow.Item(
                    "update", context.getString(R.string.oa_update_filter_lists), role = ListRow.Role.ACTION, isEnabled = state.canUpdate,
                ) { privacy.updateNow() },
            )
        }
        section("https", footer = context.getString(R.string.oa_known_adult_sites_open_in_private_tabs_after_the_list_downloads_existing)) {
            add(ListRow.Switch("https", context.getString(R.string.oa_https_only), settings.httpsOnly.value) { settings.httpsOnly.value = it })
            add(extraSwitch(context, shell, ExtraList.ADULT, state))
        }
        section("device", footer = context.getString(R.string.oa_sites_that_ask_dont_get_this_devices_model_and_android_version)) {
            add(ListRow.Switch("device", context.getString(R.string.oa_hide_device_model), settings.hidesDevice.value) { settings.hidesDevice.value = it })
        }
        section("usage", footer = context.getString(R.string.oa_once_a_day_openarc_tells_our_server_that_it_was_used_with_the_system_the)) {
            add(
                ListRow.Switch("usage", context.getString(R.string.oa_anonymous_usage_count), settings.sendsUsageMark.value) {
                    settings.sendsUsageMark.value = it
                },
            )
        }
        section("data") {
            add(ListRow.Item("data", context.getString(R.string.oa_website_data), accessory = ListRow.Accessory.CHEVRON) {
                push(WebsiteDataScreen(context, shell))
            })
        }
        if (state.exceptions.isEmpty()) return
        section("exceptions", context.getString(R.string.oa_sites_with_exceptions)) {
            for ((site, kinds) in state.exceptions) {
                add(
                    ListRow.Item(
                        "site.$site", site, allowed(kinds),
                        swipe = listOf(SwipeAction(context.getString(R.string.oa_block), "hand.raised.fill", isDestructive = true) {
                            privacy.removeException(site)
                        }),
                    ),
                )
            }
        }
    }

    private fun updateNote(state: PrivacyState): String? {
        if (state.isUpdating) return context.getString(R.string.oa_updating_filter_lists)
        val date = state.updatedAt ?: return null
        val now = System.currentTimeMillis()
        return context.getString(
            R.string.oa_filter_lists_updated_arg,
            // A download of this minute reads "0 minutes ago" there.
            DateUtils.getRelativeTimeSpanString(minOf(date, now - DateUtils.MINUTE_IN_MILLIS), now, DateUtils.MINUTE_IN_MILLIS),
        )
    }

    private fun allowed(kinds: Set<Kind>): String =
        if (kinds.size == Kind.entries.size) context.getString(R.string.oa_nothing_blocked)
        else siteKinds.filter { it in kinds }.joinToString(", ") {
            context.getString(
                when (it) {
                    Kind.ADS -> R.string.oa_ads_allowed
                    Kind.COOKIE_BANNERS -> R.string.oa_cookie_banners_allowed
                    Kind.TRACKERS -> R.string.oa_trackers_allowed
                    Kind.ANNOYANCES -> R.string.oa_overlays_and_widgets_allowed
                    Kind.POPUPS -> R.string.oa_pop_ups_allowed
                },
            )
        }
}

/** The lists the app does not come with. */
class MoreBlockListsScreen(context: Context, private val shell: Shell) : SettingsList(context) {
    private val privacy = shell.services.privacy
    private val lists = ExtraList.entries - ExtraList.ANNOYANCES - ExtraList.ADULT

    override val title get() = context.getString(R.string.oa_more_block_lists)

    override val changes get() = listOf(privacy.state)

    override val actions get() = listOf(
        BarAction(context.getString(R.string.oa_enable_all)) { (lists - privacy.state.value.extras).forEach { privacy.setExtra(it, true) } },
    )

    override fun ListBuilder.build() {
        section(footer = context.getString(R.string.oa_lists_download_when_enabled_changes_apply_the_next_time_a_page_loads)) {
            for (list in lists) add(extraSwitch(context, shell, list, privacy.state.value, showsAuthor = true))
        }
    }
}

private fun extraSwitch(context: Context, shell: Shell, list: ExtraList, state: PrivacyState, showsAuthor: Boolean = false) =
    ListRow.Switch(
        "extra.${list.key}",
        when (list) {
            ExtraList.ANNOYANCES -> context.getString(R.string.oa_hide_overlays_and_widgets)
            ExtraList.MOBILE_ADS -> context.getString(R.string.oa_mobile_ads)
            ExtraList.TRACKING -> context.getString(R.string.oa_extra_tracking_protection)
            ExtraList.APP_BANNERS -> context.getString(R.string.oa_app_banners)
            ExtraList.DNS -> context.getString(R.string.oa_dns_ad_blocking)
            ExtraList.BADWARE -> context.getString(R.string.oa_malware)
            ExtraList.SCAMS -> context.getString(R.string.oa_scam_and_fake_sites)
            ExtraList.GAMBLING -> context.getString(R.string.oa_gambling)
            ExtraList.UBLOCK -> "uBlock Origin"
            ExtraList.ADULT -> context.getString(R.string.oa_open_adult_sites_privately)
        },
        list in state.extras,
        subtitle = when (list) {
            in state.failed -> context.getString(R.string.oa_update_failed_toggle_to_retry)
            in state.loading -> context.getString(R.string.oa_updating_filter_lists)
            else -> list.author.takeIf { showsAuthor }
        },
    ) { shell.services.privacy.setExtra(list, it) }
