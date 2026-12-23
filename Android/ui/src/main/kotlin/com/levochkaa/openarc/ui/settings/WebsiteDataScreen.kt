package com.levochkaa.openarc.ui.settings

import android.content.Context
import com.levochkaa.openarc.engine.WebsiteData
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.SwipeAction
import java.text.NumberFormat

/** The sites that keep something on this device. */
class WebsiteDataScreen(context: Context, shell: Shell) : SettingsList(context) {
    private val engine = shell.services.engine
    private var sites = emptyList<WebsiteData>()
    private var isLoading = true

    override val title get() = context.getString(R.string.oa_website_data)

    override val searchHint get() = context.getString(R.string.oa_browser_settings_search)

    override val actions get() = listOf(
        BarAction(context.getString(R.string.oa_clear_website_data), "trash", isEnabled = !isLoading && sites.isNotEmpty()) { confirm(null) },
    )

    override fun onShow() = load()

    private fun load() {
        isLoading = true
        updateBar()
        engine.websiteData { data ->
            sites = data.sortedWith(compareBy(collator()) { it.host })
            isLoading = false
            updateBar()
            reload()
        }
    }

    override fun ListBuilder.build() {
        val shown = sites.filter { it.host.contains(query, ignoreCase = true) }
        val count = NumberFormat.getIntegerInstance(context.locale).format(shown.size)
        section("sites", if (isLoading && sites.isEmpty()) null else "${context.getString(R.string.oa_websites)} · $count") {
            for (site in shown) {
                add(
                    ListRow.Item(
                        site.host, site.host, site.kinds.map(::name).sorted().joinToString(", "),
                        swipe = listOf(SwipeAction(context.getString(R.string.oa_clear_website_data), "trash", isDestructive = true) { confirm(site) }),
                    ) { confirm(site) },
                )
            }
        }
    }

    private fun name(kind: WebsiteData.Kind): String = when (kind) {
        WebsiteData.Kind.COOKIES -> "Cookies"
        WebsiteData.Kind.CACHE -> context.getString(R.string.oa_cache)
        WebsiteData.Kind.LOCAL_STORAGE -> context.getString(R.string.oa_local_storage)
        WebsiteData.Kind.SESSION_STORAGE -> context.getString(R.string.oa_session_storage)
        WebsiteData.Kind.INDEXED_DB -> "IndexedDB"
        WebsiteData.Kind.SERVICE_WORKERS -> "Service Workers"
    }

    private fun confirm(site: WebsiteData?) {
        Alert(
            context,
            site?.host ?: context.getString(R.string.oa_clear_website_data_2),
            context.getString(
                if (site == null) R.string.oa_this_removes_cookies_caches_and_other_data_websites_keep_on_this_device
                else R.string.oa_remove_this_sites_stored_data_you_may_be_signed_out,
            ),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
                AlertAction(context.getString(R.string.oa_clear_website_data), AlertAction.Role.DESTRUCTIVE) {
                    if (site == null) engine.clearWebsiteData(::load) else engine.removeWebsiteData(site.host, ::load)
                },
            ),
        ).show()
    }
}
