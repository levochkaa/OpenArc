package com.levochkaa.openarc.ui.settings

import android.content.Context
import android.text.format.Formatter
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.data.ai.AiProviderKind
import com.levochkaa.openarc.data.downloads.DownloadApps
import com.levochkaa.openarc.data.search.AiSearch
import com.levochkaa.openarc.data.search.SearchEngine
import com.levochkaa.openarc.data.system.isFromGooglePlay
import com.levochkaa.openarc.engine.AppLinks
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.ai.AiProvidersScreen
import com.levochkaa.openarc.ui.ai.WhisperKeyScreen
import com.levochkaa.openarc.ui.extensions.ExtensionsScreen
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.isFoldable
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.search.SiteSearchScreen
import com.levochkaa.openarc.ui.spaces.ArchiveScreen
import com.levochkaa.openarc.ui.spaces.DownloadsScreen
import com.levochkaa.openarc.ui.shell.BarStyle
import com.levochkaa.openarc.ui.shell.BarView
import com.levochkaa.openarc.ui.shell.DownloadToasts
import com.levochkaa.openarc.ui.system.DefaultBrowser
import com.levochkaa.openarc.ui.system.Notifications
import com.levochkaa.openarc.ui.system.PasswordManager
import com.levochkaa.openarc.ui.system.Review

class SettingsScreen(context: Context, private val shell: Shell) : SettingsList(context) {
    private val settings = shell.services.settings
    private val sites = shell.services.sites
    private val ai = shell.services.ai
    private val workspace = shell.workspace
    private val updates = shell.services.updates
    private val tips = shell.services.tips
    private val palette get() = Palette.of(context)
    private var isCheckingUpdates = false

    override val title get() = context.getString(R.string.oa_settings)
    override val checkName get() = "browser.settings"

    override val changes get() = listOf(shell.services.account.state, ai.whisper.key.hint, updates.available, updates.install.entries, tips.tips)

    override fun createView(): View {
        tips.refresh()
        return super.createView().apply { onReturn { reload(animated = false) } }
    }

    override fun ListBuilder.build() {
        section("shortcuts") {
            add(ListRow.Custom("shortcuts", isPlain = true) { Shortcuts(it, shell, ::push) })
        }
        section("privacy") {
            page("globalSiteSettings", R.string.oa_privacy_security, "hand.raised.fill", palette.red) { push(PrivacyScreen(context, shell)) }
            if (PasswordManager.isAvailable(context)) passwords()
            workspace.extensions?.let { extensions ->
                page("extensions", R.string.oa_extensions, "puzzlepiece.extension.fill", palette.teal) {
                    push(ExtensionsScreen(context, shell, extensions))
                }
            }
        }
        section("system") { system() }
        section("search") {
            if (ai.translator.engine.languages.isNotEmpty()) {
                page("translation", R.string.oa_translation, "translate", palette.blue) { push(TranslationScreen(context, shell)) }
            }
            page("searchEngine", R.string.oa_search_engine, "magnifyingglass", palette.blue, SearchChoices.engine(context, settings)) {
                push(SearchChoices.engines(context, shell))
            }
            page("siteSearch", R.string.oa_browser_settings_site_search, "text.magnifyingglass", palette.blue) {
                push(SiteSearchScreen(context, shell))
            }
        }
        section("ai", header = context.getString(R.string.oa_ai)) {
            page("aiSearch", R.string.oa_browser_settings_ai_search_provider, "text.bubble.fill", palette.indigo, AiSearch.current(settings).title(context)) {
                push(SearchChoices.aiProviders(context, shell))
            }
            val hasAiSearch = AiSearch.current(settings) != AiSearch.OFF
            add(
                ListRow.Switch(
                    "askAIFirst", context.getString(R.string.oa_ask_ai_first), hasAiSearch && settings.askAIFirst.value,
                    symbol = "sparkles", tile = palette.indigo, isEnabled = hasAiSearch,
                ) { settings.askAIFirst.value = it },
            )
            add(
                ListRow.Item(
                    "summaries", context.getString(R.string.oa_browser_chat_models),
                    subtitle = "${context.getString(R.string.oa_page_summaries)}, ChatGPT, Gemini",
                    symbol = "text.quote", tile = palette.purple, accessory = ListRow.Accessory.CHEVRON,
                ) { push(AiProvidersScreen(context, shell)) },
            )
        }
        section("tabs") { tabs() }
        section("language") {
            page("app-language", R.string.oa_browser_settings_app_language, "globe", palette.blue, AppLanguage.name(context, settings.appLanguage.value)) {
                push(AppLanguageScreen(context, shell))
            }
            page("languages", R.string.oa_voice_search, "character.bubble.fill", palette.green) { push(VoiceSearchScreen(context, shell)) }
        }
        section("pages") { pages() }
        if (shell.services.account.state.value.isConfigured) {
            section("account") {
                page("account", R.string.oa_account, "person.crop.circle.fill", palette.indigo, shell.services.account.state.value.email) {
                    shell.show(ShellScreen.Account)
                }
            }
        }
        if (updates.isEnabled) section("updates") { updates() }
        section("about", footer = "OpenArc ${Support.version(context)}") { about() }
    }

    private fun MutableList<ListRow>.passwords() {
        val manager = PasswordManager.name(context)
        add(
            ListRow.Item(
                "passwords", context.getString(R.string.oa_browser_settings_passwords),
                context.getString(R.string.oa_turn_on_a_password_manager_to_save_your_passwords).takeIf { manager == null },
                value = manager ?: context.onOff(false), symbol = "lock.fill", tile = palette.gray, accessory = ListRow.Accessory.CHEVRON,
            ) { PasswordManager.choose(context) },
        )
    }

    private fun MutableList<ListRow>.system() {
        if (DefaultBrowser.isAvailable(context)) {
            page("defaultBrowser", R.string.oa_default_browser, "safari.fill", palette.blue, "OpenArc".takeIf { DefaultBrowser.isDefault(context) }) {
                DefaultBrowser.ask(context) { reload() }
            }
        }
        if (AppIcons(context).all.size > 1) {
            act("appIcon", R.string.oa_change_app_icon, "app.badge.fill", palette.blue) { AppIconScreen.show(context) }
        }
        val widgets = HomeScreenWidgets.all(context)
        if (widgets.isNotEmpty()) {
            act("addToHomeScreen", R.string.oa_add_to_home_screen, "apps.iphone", palette.purple) { row ->
                if (widgets.size == 1) return@act HomeScreenWidgets.add(context, widgets[0])
                showMenu(row, widgets.map { MenuItem(it.loadLabel(context.packageManager)) { HomeScreenWidgets.add(context, it) } })
            }
        }
        switch("glass", R.string.oa_glass_effects, "drop.fill", palette.teal, settings.glassEffects.value) {
            settings.glassEffects.value = it
            context.window.content.invalidateGlass()
        }
        add(
            ListRow.Switch(
                "motion", context.getString(R.string.oa_reduce_motion), settings.reduceMotion.value,
                symbol = "figure.walk.motion", tile = palette.green,
            ) { settings.reduceMotion.value = it },
        )
    }

    private fun MutableList<ListRow>.tabs() {
        val layouts = listOf("cards" to context.getString(R.string.oa_tab_cards), "grid" to context.getString(R.string.oa_grid))
        add(
            menuRow(
                "tabLayout", context.getString(R.string.oa_tab_layout), "square.grid.2x2.fill", palette.teal, layouts, settings.tabLayout.value,
            ) { settings.tabLayout.value = it },
        )
        val bars = listOf(
            BarStyle.FLOATING.id to context.getString(R.string.oa_floating),
            BarStyle.ADDRESS.id to context.getString(R.string.oa_floating_with_address),
            BarStyle.DOCKED.id to context.getString(R.string.oa_docked),
        )
        add(
            menuRow(
                "barStyle", context.getString(R.string.oa_address_bar), "rectangle.bottomthird.inset.filled", palette.blue, bars,
                BarStyle.of(settings.barStyle.value).id,
            ) { settings.barStyle.value = it },
        )
        switch("recent", R.string.oa_move_recent_tabs_to_end, "arrow.right.to.line", palette.orange, settings.movesRecent) {
            settings.moveRecentToEnd.value = it
        }
        // Over the system's buttons the bar's strip stays.
        if (!BarView.hasButtons(context.window.edges.bars.bottom / context.resources.displayMetrics.density)) {
            switch("hidesBottomBar", R.string.oa_fully_hide_bottom_bar_on_scroll, "iphone.gen3", palette.indigo, settings.hidesBottomBar.value) {
                settings.hidesBottomBar.value = it
            }
        }
        if (settings.hasLargeScreen && context.isFoldable) {
            switch("desktop", R.string.oa_desktop_sites_when_unfolded, "desktopcomputer", palette.blue, settings.desktopUnfolded.value) {
                settings.desktopUnfolded.value = it
            }
            switch("fullWidth", R.string.oa_full_width, "arrow.left.and.right", palette.teal, settings.fullWidth.value) {
                settings.fullWidth.value = it
            }
        }
        val lifetimes = listOf(
            null to R.string.oa_browser_settings_automatic_archival_never, "12h" to R.string.oa_after_12_hours, "24h" to R.string.oa_after_1_day,
            "3d" to R.string.oa_after_3_days, "7d" to R.string.oa_after_7_days, "30d" to R.string.oa_after_30_days,
        ).map { (value, name) -> value to context.getString(name) }
        add(
            menuRow(
                "archiveInactiveTabs", context.getString(R.string.oa_archive_inactive_tabs), "archivebox.fill", palette.purple, lifetimes,
                workspace.tabLifetime, isEnabled = workspace.state.value.canManageArchive,
            ) { workspace.tabLifetime = it },
        )
    }

    private fun MutableList<ListRow>.pages() {
        switch("autoOpenKeyboard", R.string.oa_auto_open_keyboard, "keyboard.fill", palette.yellow, settings.autoOpenKeyboard.value) {
            settings.autoOpenKeyboard.value = it
        }
        switch(
            "adaptiveDarkMode", R.string.oa_adaptive_dark_mode, "moon.fill", palette.purple, sites.darkMode.value,
            R.string.oa_light_websites_turn_dark_in_dark_mode,
        ) { sites.darkMode.value = it }
        page("whisper", R.string.oa_whisper_dictation, "waveform", palette.teal, context.onOff(ai.whisper.key.hint.value != null)) {
            push(WhisperKeyScreen(context, shell))
        }
        add(
            menuRow(
                "appLinks", context.getString(R.string.oa_open_app_links_in), "arrow.up.forward.app.fill", palette.blue,
                listOf(
                    AppLinks.OPEN_APP to context.getString(R.string.oa_native_app),
                    AppLinks.ASK to context.getString(R.string.oa_browser_site_setting_ask),
                    AppLinks.STAY to "OpenArc",
                ),
                AppLinks.of(settings.appLinks.value),
            ) { settings.appLinks.value = it.id },
        )
        page(
            "downloadApp", R.string.oa_download_with, "arrow.down.circle.fill", palette.green,
            DownloadApps(context).chosen(settings.downloadApp.value)?.name ?: "OpenArc",
        ) { push(downloadApps(context, settings)) }
        act("clearWebsiteData", R.string.oa_clear_browsing_data, "eraser.fill", palette.red) { ClearDataScreen.show(context, shell) }
        add(
            ListRow.Item(
                "exportData", context.getString(R.string.oa_export_data), context.getString(R.string.oa_share_your_open_tab_urls),
                symbol = "square.and.arrow.up", tile = palette.blue,
            ) { exportedUrls(workspace)?.let { Support.share(context, it) } },
        )
    }

    private fun MutableList<ListRow>.updates() {
        val update = updates.available.value
        if (update != null) {
            val version = context.getString(R.string.oa_version_arg, "${update.version} (${update.build})")
            val state = updates.install.entries.value.firstOrNull()?.let { DownloadToasts.subtitle(context, it) }
            add(
                ListRow.Item(
                    "update", context.getString(R.string.oa_browser_updates_ready_title),
                    "$version · ${state ?: Formatter.formatShortFileSize(context, update.bytes)}",
                    symbol = "arrow.down.circle.fill", tile = palette.blue,
                ) { Notifications.proceed(context.activity, updates.install) },
            )
        } else {
            val title = if (isCheckingUpdates) R.string.oa_checking_for_updates else R.string.oa_check_for_updates
            act("update", title, "arrow.triangle.2.circlepath", palette.blue) { checkUpdates() }
        }
        val channels = listOf(
            "stable" to context.getString(R.string.oa_browser_updates_channel_stable),
            "beta" to context.getString(R.string.oa_browser_updates_channel_beta),
        )
        add(
            menuRow(
                "updateChannel", context.getString(R.string.oa_browser_settings_general_update_channel), "shippingbox.fill",
                palette.blue, channels, settings.updateChannel.value,
            ) { channel ->
                updates.choose(channel) { reload() }
            },
        )
    }

    private fun MutableList<ListRow>.about() {
        if (tips.tips.value.isNotEmpty()) {
            page("tips", R.string.oa_support_openarc, "heart.fill", palette.red) { push(TipJarScreen(context, shell)) }
        } else if (!context.isFromGooglePlay) {
            act("tips", R.string.oa_support_openarc, "heart.fill", palette.red) { shell.open(Support.TIPS) }
        }
        act("releaseNotes", R.string.oa_release_notes, "newspaper.fill", palette.gray) { shell.open(Support.RELEASES) }
        act("rate", R.string.oa_rate_openarc, "star.fill", palette.gray) {
            if (Support.rate(context)) Review(context, settings).recordRequest()
        }
        act("contact", R.string.oa_contact_the_team, "envelope.fill", palette.gray) { Support.contact(context) }
        act("onboarding", R.string.oa_show_onboarding, "hand.wave", palette.gray) { dismiss { shell.show(ShellScreen.Onboarding) } }
        act("privacyPolicy", R.string.oa_privacy_policy, "hand.raised.fill", palette.gray) { shell.open(Support.PRIVACY_POLICY) }
        act("terms", R.string.oa_terms_of_use, "doc.plaintext.fill", palette.gray) { shell.open(Support.TERMS) }
        page("licenses", R.string.oa_open_source_licenses, "doc.text.fill", palette.gray) { push(LicensesScreen(context, shell)) }
    }

    /** A newer version takes the row's place, so only its absence needs words. */
    private fun checkUpdates() {
        if (isCheckingUpdates) return
        isCheckingUpdates = true
        reload()
        updates.checkNow { didAnswer ->
            isCheckingUpdates = false
            reload()
            // The person may have left meanwhile.
            if (updates.available.value != null || !view.isAttachedToWindow) return@checkNow
            val app = context.packageManager.getPackageInfo(context.packageName, 0)
            Alert(
                context,
                context.getString(if (didAnswer) R.string.oa_browser_updates_up_to_date_title else R.string.oa_browser_updates_unavailable),
                if (didAnswer) context.getString(R.string.oa_browser_updates_up_to_date_message, app.versionName, app.longVersionCode.toString()) else null,
                actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
            ).show()
        }
    }

    private fun MutableList<ListRow>.page(id: String, title: Int, symbol: String, tile: Int, value: String? = null, open: () -> Unit) {
        add(ListRow.Item(id, context.getString(title), value = value, symbol = symbol, tile = tile, accessory = ListRow.Accessory.CHEVRON) { open() })
    }

    private fun MutableList<ListRow>.act(id: String, title: Int, symbol: String, tile: Int, run: (View) -> Unit) {
        add(ListRow.Item(id, context.getString(title), symbol = symbol, tile = tile, onClick = run))
    }

    private fun MutableList<ListRow>.switch(
        id: String, title: Int, symbol: String, tile: Int, isOn: Boolean, subtitle: Int? = null, change: (Boolean) -> Unit,
    ) {
        add(ListRow.Switch(id, context.getString(title), isOn, subtitle?.let(context::getString), symbol, tile, onChange = change))
    }

    internal companion object {
        /** The open tabs' addresses, one per line, without private, blank and chat tabs. */
        fun exportedUrls(workspace: Workspace): String? =
            workspace.state.value.tabs.filter { !it.isPrivate && !it.isBlank && it.chatId == null && it.url.isNotEmpty() }
                .joinToString("\n") { it.url }.ifEmpty { null }
    }
}

/** The lists behind Search Engine and AI Search. */
internal object SearchChoices {
    fun engine(context: Context, settings: Settings): String =
        context.getString((SearchEngine.entries.firstOrNull { it.id == settings.searchEngine.value } ?: SearchEngine.GOOGLE).title)

    fun engines(context: Context, shell: Shell) = ChoiceScreen(context, R.string.oa_search_engine, shell.services.settings.searchEngine) {
        listOf(ChoiceScreen.Section(SearchEngine.entries.map { ChoiceScreen.Choice(it.id, this.context.getString(it.title)) }))
    }

    fun aiProviders(context: Context, shell: Shell) =
        ChoiceScreen(context, R.string.oa_browser_settings_ai_search_provider, shell.services.settings.aiSearch) {
            fun choice(search: AiSearch) = ChoiceScreen.Choice(search.id, search.title(this.context))
            val model = AiProviderKind.of(shell.services.ai.chatProvider.value) ?: AiProviderKind.CHATGPT
            val chat = choice(AiSearch.OPENARC_CHAT).copy(subtitle = model.title, symbol = "bubble.left.and.bubble.right.fill")
            listOf(
                ChoiceScreen.Section(
                    listOf(chat),
                    footer = this.context.getString(R.string.oa_chat_with_chatgpt_in_an_openarc_tab_conversations_are_saved_on_this_devi)
                        .takeIf { model == AiProviderKind.CHATGPT },
                ),
                ChoiceScreen.Section(
                    (AiSearch.entries - AiSearch.OFF - AiSearch.OPENARC_CHAT).map(::choice),
                    header = this.context.getString(R.string.oa_websites),
                ),
                ChoiceScreen.Section(listOf(choice(AiSearch.OFF))),
            )
        }
}

/** OpenArc and the download managers on this device. One that has gone leaves the choice to OpenArc until it is back. */
internal fun downloadApps(context: Context, settings: Settings): ChoiceScreen {
    val apps = DownloadApps(context)
    val chosen = Settings.Setting(apps.chosen(settings.downloadApp.value)?.id ?: DownloadApps.OPENARC) { settings.downloadApp.value = it }
    return ChoiceScreen(context, R.string.oa_download_with, chosen) {
        val others = apps.all().map { ChoiceScreen.Choice(it.id, it.name, it.part) }
        listOf(
            ChoiceScreen.Section(
                listOf(ChoiceScreen.Choice(DownloadApps.OPENARC, "OpenArc")) + others,
                footer = this.context.getString(R.string.oa_download_managers_on_this_device_appear_here_they_get_a_files_address_bu),
            ),
        )
    }
}

/** Downloads and Archive side by side above the list. */
private class Shortcuts(context: Context, shell: Shell, push: (Screen) -> Unit) : LinearLayout(context) {
    init {
        layoutParams = linear()
        addView(button("downloads", R.string.oa_downloads, "folder") { push(DownloadsScreen(context, shell)) })
        addView(button("archive", R.string.oa_archive, "archivebox") { push(ArchiveScreen(context, shell)) })
        // One over the other where a large font leaves no room for two.
        themed {
            val isStacked = resources.configuration.fontScale >= 1.3f && !context.window.isWide
            orientation = if (isStacked) VERTICAL else HORIZONTAL
            getChildAt(0).layoutParams = if (isStacked) linear() else linear(0, WRAP, 1f)
            getChildAt(1).layoutParams = (if (isStacked) linear() else linear(0, WRAP, 1f)).apply {
                if (isStacked) topMargin = dp(8) else marginStart = dp(8)
            }
        }
    }

    private fun button(id: String, title: Int, symbol: String, onClick: () -> Unit) = context.row {
        checkId = "browser.settings.$id"
        gravity = Gravity.CENTER
        minimumHeight = dp(48)
        padding(dp(12), dp(8))
        themed { background = rounded(it.groupedRow, dp(24f)) }
        addView(context.symbol(symbol, 15f, SymbolWeight.MEDIUM), linear(dp(20), dp(20)).apply { marginEnd = dp(8) })
        addView(context.text(TextStyle.BODY).apply {
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            themed { text = context.getString(title) }
        }, linear(WRAP))
        asButton()
        setOnClickListener { onClick() }
        PressFeedback(this, 0.97f)
    }
}
