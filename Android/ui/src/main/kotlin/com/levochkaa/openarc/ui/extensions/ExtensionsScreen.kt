package com.levochkaa.openarc.ui.extensions

import android.content.Context
import com.levochkaa.openarc.engine.EngineExtension
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.AlertField
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.SwipeAction
import com.levochkaa.openarc.ui.settings.SettingsList

/** Extensions in Settings: the installed ones, where to get more, and a look for updates. */
class ExtensionsScreen(context: Context, private val shell: Shell, private val extensions: EngineExtensions) : SettingsList(context) {
    private val installer = ExtensionInstaller(context, extensions)
    private var isChecking = false

    override val title get() = context.getString(R.string.oa_extensions)

    override val changes get() = listOf(extensions.installed)

    override fun ListBuilder.build() {
        val installed = extensions.installed.value.sortedBy { it.name.lowercase() }
        section("installed", context.getString(R.string.oa_installed)) {
            if (installed.isEmpty()) {
                add(ListRow.Item("none", context.getString(R.string.oa_no_extensions), isEnabled = false))
            }
            for (extension in installed) {
                add(
                    ListRow.Item(
                        "extension.${extension.id}", extension.name, context.state(extension),
                        // The list tints a symbol and leaves a picture as it is.
                        symbol = "puzzlepiece.extension".takeIf { extension.icon == null },
                        image = extension.icon?.let { context.extensionIcon(it, 22f) }, accessory = ListRow.Accessory.CHEVRON,
                    ) { push(ExtensionScreen(context, shell, extensions, extension.id)) },
                )
            }
        }
        section(
            "get", context.getString(R.string.oa_get_extensions),
            context.getString(R.string.oa_open_an_extensions_page_in_the_chrome_web_store_and_tap_add_to_openarc),
        ) {
            add(ListRow.Item("store", context.getString(R.string.oa_chrome_web_store), symbol = "bag", accessory = ListRow.Accessory.CHEVRON) {
                shell.open(STORE_URL)
            })
            add(
                ListRow.Item(
                    "file", context.getString(R.string.oa_browser_extensions_add), ".crx, .zip", symbol = "folder",
                    accessory = ListRow.Accessory.CHEVRON,
                ) { installer.pickFile() },
            )
        }
        section("updates", footer = context.getString(R.string.oa_extensions_also_update_about_once_a_day_when_openarc_opens)) {
            add(
                ListRow.Item(
                    "update",
                    context.getString(if (isChecking) R.string.oa_checking_for_updates else R.string.oa_check_for_updates),
                    role = ListRow.Role.ACTION, isEnabled = !isChecking && installed.isNotEmpty(),
                ) { check() },
            )
        }
    }

    private fun check() {
        isChecking = true
        reload()
        ExtensionUpdates(shell.services.settings.preferences).check(extensions) { count ->
            isChecking = false
            reload()
            // The person may have left meanwhile.
            if (!view.isAttachedToWindow) return@check
            Alert(
                context,
                if (count == 0) context.getString(R.string.oa_extensions_are_up_to_date)
                else context.getString(R.string.oa_updated_num_extensions, count),
                actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
            ).show()
        }
    }
}

/** "1.62.0 · Off" */
private fun Context.state(extension: EngineExtension): String = listOfNotNull(
    extension.version.ifEmpty { null },
    when {
        extension.error != null -> getString(R.string.oa_failed_to_load)
        !extension.isEnabled -> getString(R.string.oa_off)
        else -> null
    },
).joinToString(" · ")

/** One extension: whether it runs, where, its own options and its end. */
class ExtensionScreen(
    context: Context,
    private val shell: Shell,
    private val extensions: EngineExtensions,
    private val id: String,
) : SettingsList(context) {
    /** Stays after the extension is gone, while its page leaves. */
    private var extension = find()
    private var isLeaving = false

    private fun find() = extensions.installed.value.firstOrNull { it.id == id }

    override val title get() = extension?.name.orEmpty()

    override val changes get() = listOf(extensions.installed)

    override fun ListBuilder.build() {
        val found = find()
        if (found != null) {
            extension = found
        } else if (!isLeaving) {
            isLeaving = true
            view.post { pop() }
        }
        val extension = extension ?: return
        section("info", footer = extension.description.ifEmpty { null }) {
            add(ListRow.Switch("enabled", context.getString(R.string.oa_enabled), extension.isEnabled) { extensions.setEnabled(id, it) })
            add(ListRow.Item("version", context.getString(R.string.oa_version), value = extension.version))
            extension.error?.let { add(ListRow.Item("error", it, role = ListRow.Role.DESTRUCTIVE)) }
        }
        extension.sites?.let { sites ->
            section(
                "sites", context.getString(R.string.oa_site_access),
                context.getString(R.string.oa_content_scripts_and_blocking_run_only_on_the_sites_the_extension_may_acc),
            ) {
                add(choice("all", R.string.oa_all_requested_sites, !sites.isLimited) { extensions.setSitesLimited(id, false) })
                add(choice("selected", R.string.oa_only_selected_sites, sites.isLimited) { extensions.setSitesLimited(id, true) })
                if (!sites.isLimited) return@section
                for (host in sites.hosts.sorted()) {
                    add(
                        ListRow.Item(
                            "site.$host", host, symbol = "globe",
                            swipe = listOf(SwipeAction(context.getString(R.string.oa_remove), "trash", isDestructive = true) {
                                extensions.setSiteAllowed(id, host, false)
                            }),
                        ),
                    )
                }
                add(ListRow.Item("add", context.getString(R.string.oa_add_site), role = ListRow.Role.ACTION) { addSite() })
            }
        }
        extension.areUserScriptsAllowed?.let { isAllowed ->
            section(
                "userScripts",
                footer = context.getString(R.string.oa_the_extension_will_be_able_to_run_code_which_has_not_been_reviewed_by_go),
            ) {
                add(ListRow.Switch("userScripts", context.getString(R.string.oa_allow_user_scripts), isAllowed) {
                    extensions.setUserScriptsAllowed(id, it)
                })
            }
        }
        section(
            "private",
            footer = context.getString(R.string.oa_private_pages_keep_no_history_or_website_data_an_extension_allowed_there),
        ) {
            add(
                ListRow.Switch("private", context.getString(R.string.oa_allow_in_private_browsing), extension.isAllowedInPrivate) {
                    extensions.setAllowedInPrivate(id, it)
                },
            )
        }
        if (extension.hasOptions) {
            section("options") {
                add(ListRow.Item("options", context.getString(R.string.oa_extension_options), accessory = ListRow.Accessory.EXTERNAL) {
                    extensions.optionsUrl(id)?.let(shell::open)
                })
            }
        }
        section("remove") {
            add(ListRow.Item("remove", context.getString(R.string.oa_remove_extension), role = ListRow.Role.DESTRUCTIVE) { confirmRemove() })
        }
    }

    private fun choice(id: String, title: Int, isChosen: Boolean, choose: () -> Unit) = ListRow.Item(
        id, context.getString(title), accessory = if (isChosen) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
    ) { if (!isChosen) choose() }

    private fun addSite() {
        Alert(
            context, context.getString(R.string.oa_add_site_2),
            context.getString(R.string.oa_the_extension_runs_on_this_site_and_its_subdomains),
            fields = listOf(AlertField("example.com")),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
                AlertAction(context.getString(R.string.oa_add), AlertAction.Role.PREFERRED) { (text) ->
                    siteHost(text)?.let { extensions.setSiteAllowed(id, it, true) }
                },
            ),
        ).show()
    }

    private fun confirmRemove() {
        Alert(
            context, context.getString(R.string.oa_remove_arg, title),
            context.getString(R.string.oa_its_settings_and_data_on_this_device_are_deleted),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
                AlertAction(context.getString(R.string.oa_remove_extension), AlertAction.Role.DESTRUCTIVE) { extensions.uninstall(id) },
            ),
        ).show()
    }
}
