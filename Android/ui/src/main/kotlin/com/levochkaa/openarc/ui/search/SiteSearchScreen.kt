package com.levochkaa.openarc.ui.search

import android.content.Context
import android.text.InputType
import android.view.inputmethod.EditorInfo
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.SwipeAction
import java.text.Collator
import java.util.UUID
import uniffi.openarc_core.CoreSiteSearch
import uniffi.openarc_core.coreSiteSearchNormalizedKeyword

/** The sites the field searches by a shortcut. */
class SiteSearchScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    override val title: CharSequence = context.getString(R.string.oa_browser_settings_site_search)

    override val searchHint: CharSequence = context.getString(R.string.oa_search)

    private val searches = shell.services.siteSearches

    override fun onShow() {
        // The editor below this screen saved, or an account sent its sites.
        reload()
    }

    override fun ListBuilder.build() {
        section("switch", footer = context.getString(R.string.oa_type_a_shortcut_then_tap_the_site_or_press_space_twice)) {
            add(ListRow.Switch("on", title, isOn = !searches.isDisabled.value) { searches.isDisabled.value = !it })
            add(
                ListRow.Item(
                    "restore", context.getString(R.string.oa_browser_settings_site_search_restore_defaults),
                    symbol = "arrow.counterclockwise", role = ListRow.Role.ACTION, isEnabled = searches.hidden.value.isNotEmpty(),
                ) {
                    searches.hidden.value = emptySet()
                    reload()
                },
            )
        }
        section("custom", footer = context.getString(R.string.oa_custom_sites_sync_across_your_devices_with_your_openarc_account)) {
            add(
                ListRow.Item(
                    "add", context.getString(R.string.oa_browser_settings_site_search_add), symbol = "plus", role = ListRow.Role.ACTION,
                ) { push(SiteSearchEditor(context, shell, null, isCustom = false)) },
            )
            val names = Collator.getInstance()
            for (site in searches.custom.value.sortedWith(compareBy(names) { it.name }).filter(::matches)) {
                add(row(site, isCustom = true) { searches.remove(site) })
            }
        }
        val builtIns = searches.builtIns().filter(::matches)
        if (builtIns.isNotEmpty()) section("built-in") {
            for (site in builtIns) add(row(site, isCustom = false) { searches.hidden.value += site.keyword })
        }
    }

    private fun matches(site: CoreSiteSearch) =
        site.name.contains(query, ignoreCase = true) || site.keyword.contains(query, ignoreCase = true)

    private fun row(site: CoreSiteSearch, isCustom: Boolean, remove: () -> Unit) = ListRow.Item(
        (if (isCustom) "custom:" else "built-in:") + site.id, site.name, value = site.keyword, accessory = ListRow.Accessory.CHEVRON,
        titleLines = 1,
        swipe = listOf(
            SwipeAction(context.getString(R.string.oa_browser_settings_site_search_remove), "trash", isDestructive = true) {
                remove()
                reload()
            },
        ),
    ) { push(SiteSearchEditor(context, shell, site, isCustom)) }

    internal companion object {
        const val PLAIN = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
    }
}

/** A new site, one of the person's own, or a built-in one, which saves as their own in its place. */
private class SiteSearchEditor(context: Context, shell: Shell, private val original: CoreSiteSearch?, private val isCustom: Boolean) :
    ListScreen(context) {
    override val title: CharSequence = original?.name ?: context.getString(R.string.oa_browser_settings_site_search_add)

    private val searches = shell.services.siteSearches
    private var name = original?.name.orEmpty()
    private var keyword = original?.keyword.orEmpty()
    private var url = original?.urlTemplate.orEmpty()

    /** Another site's shortcut would hide that site. */
    private val taken = (searches.custom.value + searches.builtIns()).filter { it.id != original?.id }
        .mapTo(HashSet()) { coreSiteSearchNormalizedKeyword(it.keyword) }

    private val canSave: Boolean
        get() = name.isNotBlank() && coreSiteSearchNormalizedKeyword(keyword) !in taken && searches.isUsable(keyword.trim(), url.trim())

    override val actions: List<BarAction>
        get() = listOf(BarAction(context.getString(R.string.oa_save), isProminent = true, isEnabled = canSave) { save() })

    override fun ListBuilder.build() {
        section(
            "site", footer = context.getString(R.string.oa_use_a_unique_shortcut_without_spaces_and_replace_the_query_in_the_url_wi, "%s"),
        ) {
            add(field("name", R.string.oa_browser_settings_site_search_name, name, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_WORDS, original == null) { name = it })
            add(field("keyword", R.string.oa_browser_settings_site_search_keyword, keyword, SiteSearchScreen.PLAIN) { keyword = it })
            add(field("url", R.string.oa_browser_settings_site_search_url, url, SiteSearchScreen.PLAIN or InputType.TYPE_TEXT_VARIATION_URI) { url = it })
        }
    }

    private fun field(id: String, hint: Int, text: String, type: Int, takesFocus: Boolean = false, onChange: (String) -> Unit) =
        ListRow.Field(
            // Only the address's hint has a place in it, for the %s to type.
            id, context.getString(hint, "%s"), text, inputType = type, takesFocus = takesFocus,
            imeAction = if (id == "url") EditorInfo.IME_ACTION_DONE else EditorInfo.IME_ACTION_NEXT,
            onSubmit = if (id == "url") ({ if (canSave) save() }) else null,
        ) {
            onChange(it)
            updateBar()
        }

    private fun save() {
        // A list this app cannot read stays as it is.
        if (!searches.isReadable) {
            Alert(
                context, null, context.getString(R.string.oa_couldnt_save_site_search),
                actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
            ).show()
            return
        }
        val id = original?.id?.takeIf { isCustom } ?: UUID.randomUUID().toString().uppercase()
        searches.save(CoreSiteSearch(id, name.trim(), coreSiteSearchNormalizedKeyword(keyword), url.trim(), original?.colorHex))
        pop()
    }
}
