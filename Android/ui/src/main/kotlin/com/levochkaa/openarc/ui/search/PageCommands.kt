package com.levochkaa.openarc.ui.search

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.text.format.Formatter
import android.view.View
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.createBitmap
import androidx.core.graphics.drawable.IconCompat
import androidx.core.net.toUri
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.SyncState
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.ai.ModelDownload
import com.levochkaa.openarc.data.ai.TranslationEngine
import com.levochkaa.openarc.data.ai.TranslationException
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.engine.PageText
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.spaces.path
import com.levochkaa.openarc.ui.system.Clipboard
import java.util.Locale
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine

/**
 * What can be done with the selected page. The page menu and the search panel offer the same commands, and a
 * translation goes on after either has closed, so a window has one of these.
 */
internal class PageCommands private constructor(private val context: Context, private val shell: Shell) {
    /** [run] gets the view it was chosen from. */
    class Command(val title: String, val symbol: String, val isEnabled: Boolean = true, val run: (View) -> Unit)

    private class Run(val tabId: String, val url: String?, val job: Job)

    private val workspace = shell.workspace
    private val engine = workspace.engine
    private val state get() = workspace.state.value
    private var translation: Run? = null

    val tab: Tab? get() = state.selectedTab

    /** The selected page when it is one of the web's or a file: the kinds most commands work on. */
    val page: Tab? get() = tab?.takeIf { isWeb(it.url) || OpenedFiles.isFile(it.url) }

    /** The selected page when it has an address that works elsewhere. */
    val webPage: Tab? get() = page?.takeIf { isWeb(it.url) }

    /** A page still loading and one that did not load have nothing to find. */
    val canFind: Boolean get() = page?.page?.let { !it.isLoading && it.error == null && (!it.isPdf || it.canFindInPdf) } == true

    val canPin: Boolean get() = webPage?.isPrivate == false && state.canEdit

    /** Without Spaces there is nowhere to pin to: says what is missing and leads there. True when it did. */
    fun explainsPin(): Boolean {
        if (state.spaces.isNotEmpty()) return false
        val account = shell.services.account
        val (text, action, run) = when {
            !account.state.value.isSignedIn ->
                Triple(R.string.oa_sign_in_to_pin_pages_to_your_spaces, R.string.oa_sign_in) { shell.show(ShellScreen.Account) }
            account.state.value.sync == SyncState.NEEDS_CONFIRMATION ->
                Triple(R.string.oa_turn_on_sync_to_pin_pages_to_your_spaces, R.string.oa_enable_sync) { account.enableSync() }
            else -> Triple(R.string.oa_create_a_space_to_pin_pages_to, R.string.oa_new_space) { shell.show(ShellScreen.Spaces) }
        }
        shell.showPage()
        shell.toast(context.getString(text), "pin", ToastAction(context.getString(action), run = run))
        return true
    }

    val isPinned: Boolean get() = page?.let { workspace.pinnedPageId(it.url) } != null

    val canTranslate: Boolean get() = shell.services.ai.translator.engine.languages.isNotEmpty()

    /** Translated or about to be. */
    val isTranslated: Boolean get() = tab?.let { it.page.isTranslated || translation?.tabId == it.id } == true

    val prefersDesktop: Boolean get() = tab?.let { engine.prefersDesktopSite(it.pageId) } == true

    val canAddToHome: Boolean get() = webPage?.isPrivate == false && ShortcutManagerCompat.isRequestPinShortcutSupported(context)

    val hasExtensions: Boolean get() = workspace.extensions != null

    var zoom: Float
        get() = tab?.let { engine.textZoom(it.pageId) } ?: 1f
        set(value) {
            tab?.let { engine.setTextZoom(it.pageId, value) }
        }

    val isPdf: Boolean get() = page?.page?.isPdf == true

    fun find() = shell.show(ShellScreen.Find)

    fun savePdf() {
        val page = webPage ?: return
        shell.showPage()
        engine.savePdf(page.pageId)
    }

    fun toggleReader() {
        val page = webPage ?: return
        shell.showPage()
        engine.setReading(page.pageId, !page.page.isReading)
    }

    fun toggleDesktop() {
        val page = webPage ?: return
        shell.showPage()
        engine.setPrefersDesktopSite(page.pageId, !engine.prefersDesktopSite(page.pageId))
    }

    fun copyLink() {
        val page = webPage ?: return
        shell.showPage()
        Clipboard.copyLink(context, page.url, shell, page.title)
    }

    fun share(anchor: View) {
        val page = page ?: return
        shell.share(page.url, page.title, anchor)
    }

    fun unpin() {
        page?.let { workspace.pinnedPageId(it.url) }?.let(workspace::removePage)
    }

    /** Favorites and the Spaces. A Space with folders opens them in place of the menu; one without pins at once. */
    fun pinMenu(onPinned: () -> Unit): List<MenuItem> {
        if (state.spaces.isEmpty()) return emptyList()
        fun item(title: String, symbol: String, target: PinTarget) = MenuItem(title, symbol) {
            workspace.pin(target)
            onPinned()
        }
        return buildList {
            add(item(context.getString(R.string.oa_favorite_in_app), "iphone", PinTarget.Favorites))
            add(MenuItem.divider())
            add(MenuItem.heading(context.getString(R.string.oa_pin_to_space)))
            for (space in state.spaces) {
                val folders = workspace.folders(space.id)
                if (folders.isEmpty()) {
                    add(item(space.title, space.icon, PinTarget.Pinned(space.id)))
                    continue
                }
                add(MenuItem(space.title, space.icon, submenu = buildList {
                    add(MenuItem.heading(space.title))
                    add(item(context.getString(R.string.oa_pin_to_space_2), "pin", PinTarget.Pinned(space.id)))
                    add(MenuItem.divider())
                    for (folder in folders) {
                        add(item(folders.path(folder), folder.icon ?: "folder", PinTarget.Pinned(space.id, folder.id)))
                    }
                }))
            }
        }
    }

    fun print() {
        val page = page ?: return
        shell.showPage()
        engine.print(page.pageId)
    }

    /** Asks the launcher for an icon that opens the page here. */
    fun addToHome() {
        val page = page ?: return
        val title = page.title.ifBlank { displayAddress(page.url) }
        val intent = Intent(Intent.ACTION_VIEW, page.url.toUri()).setPackage(context.packageName)
        val shortcut = ShortcutInfoCompat.Builder(context, "page:${page.url}")
            .setShortLabel(title)
            .setIcon(IconCompat.createWithAdaptiveBitmap(homeIcon(page.url)))
            .setIntent(intent)
            .build()
        shell.showPage()
        ShortcutManagerCompat.requestPinShortcut(context, shortcut, null)
    }

    /** The site's icon in the middle of the launcher's 108 dp square, whose outer sixth the launcher cuts. */
    private fun homeIcon(url: String): Bitmap {
        val side = context.dp(108)
        val bitmap = createBitmap(side, side)
        val canvas = Canvas(bitmap)
        canvas.drawColor(Color.WHITE)
        val icon = shell.services.favicons.icon(url)
        val from = side * 0.31f
        val to = side - from
        if (icon != null) {
            canvas.drawBitmap(icon, null, RectF(from, from, to, to), Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG))
        } else {
            Symbols.drawable(context, "globe", 44f, SymbolWeight.REGULAR).mutate().apply {
                setTint(0xFF3C3C43.toInt())
                setBounds(from.toInt(), from.toInt(), to.toInt(), to.toInt())
                draw(canvas)
            }
        }
        return bitmap
    }

    /** Translates the page in place, or puts its own text back. */
    fun toggleTranslation() {
        val page = page ?: return
        shell.showPage()
        val wasTranslated = isTranslated
        translation?.job?.cancel()
        translation = null
        if (wasTranslated) return engine.restoreOriginalText(page.pageId)
        val url = page.page.url
        val job = context.activity.lifecycleScope.launch {
            try {
                // The texts belong to the page as it is: another address in the tab ends the translation.
                val work = this
                val watch = launch {
                    workspace.state.first { state -> state.tabs.none { it.id == page.id && it.page.url == url } }
                    work.cancel()
                }
                translate(page)
                watch.cancel()
            } catch (error: TranslationException) {
                showFailure(error)
            } finally {
                if (translation?.job === coroutineContext[Job]) translation = null
            }
        }
        // It may have ended already, on a page without text.
        if (job.isActive) translation = Run(page.id, url, job)
    }

    private suspend fun translate(page: Tab) = coroutineScope {
        val text = suspendCancellableCoroutine<PageText?> { waiting ->
            engine.pageText(page.pageId) { if (waiting.isActive) waiting.resume(it) }
        } ?: return@coroutineScope
        var start = 0
        val ready = mutableListOf<String>()
        var sent = System.nanoTime()
        shell.services.ai.translator.translate(text, ::confirmDownload).collect { translated ->
            // Blank texts are skipped by the translator; they go in as they are, so a batch has no holes.
            while (start + ready.size < translated.index) ready += text.texts[start + ready.size]
            ready += translated.text
            if (ready.size < BATCH && System.nanoTime() - sent < BATCH_NANOS) return@collect
            engine.applyTranslation(page.pageId, start, ready.toList())
            start += ready.size
            ready.clear()
            sent = System.nanoTime()
        }
        if (ready.isNotEmpty()) engine.applyTranslation(page.pageId, start, ready)
    }

    private suspend fun confirmDownload(languages: List<String>): ModelDownload = suspendCancellableCoroutine { waiting ->
        val names = languages.joinToString(", ", transform = ::languageName)
        val alert = Alert(
            context, context.getString(R.string.oa_translate),
            "$names · ${Formatter.formatShortFileSize(context, languages.size * TranslationEngine.MODEL_MEGABYTES * 1_000_000L)}",
            actions = listOf(
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL) { waiting.resume(ModelDownload.DECLINED) },
                AlertAction(context.getString(R.string.oa_downloads_confirm_download), AlertAction.Role.PREFERRED) {
                    waiting.resume(ModelDownload.ANY_NETWORK)
                },
            ),
        ).show()
        waiting.invokeOnCancellation { alert.dismiss() }
    }

    private fun showFailure(error: TranslationException) {
        val language = error.language?.let(::languageName)
        val message = when (error.reason) {
            TranslationException.Reason.DECLINED -> return
            TranslationException.Reason.SAME_LANGUAGE ->
                context.getString(R.string.oa_this_page_is_already_in_arg, language.orEmpty())
            TranslationException.Reason.EXCLUDED ->
                context.getString(R.string.oa_you_excluded_this_language_in_translation_settings)
            TranslationException.Reason.UNSUPPORTED ->
                context.getString(R.string.oa_this_pages_language_cant_be_translated_on_this_device)
            TranslationException.Reason.NO_SPACE ->
                context.getString(R.string.oa_there_is_not_enough_free_space_on_this_device)
            TranslationException.Reason.NO_NETWORK, TranslationException.Reason.FAILED -> null
        }
        Alert(
            context, context.getString(R.string.oa_couldnt_translate), message,
            actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.CANCEL)),
        ).show()
    }

    private fun languageName(tag: String): String {
        val locale = context.resources.configuration.locales[0]
        return Locale.forLanguageTag(tag).getDisplayLanguage(locale).replaceFirstChar { it.titlecase(locale) }
    }

    /** What the search panel finds by name. */
    fun all(): List<Command> {
        val page = page ?: return emptyList()
        fun text(id: Int) = context.getString(id)
        val isWeb = webPage != null
        return buildList {
            add(Command(text(R.string.oa_find_on_page), "doc.text.magnifyingglass", canFind) { find() })
            if (isPdf) {
                if (isWeb) add(Command(text(R.string.oa_downloads_confirm_download), "arrow.down.circle") { savePdf() })
            } else {
                val isReading = page.page.isReading
                if (isWeb) add(
                    Command(
                        text(if (isReading) R.string.oa_hide_reader_mode else R.string.oa_reader_mode),
                        if (isReading) "doc.plaintext.fill" else "doc.plaintext",
                    ) { toggleReader() },
                )
                if (canTranslate) {
                    add(Command(text(if (isTranslated) R.string.oa_view_original_site else R.string.oa_translate), "globe.americas.fill") { toggleTranslation() })
                }
                add(Command(text(R.string.oa_summarize), "sparkles") { shell.show(ShellScreen.Summary) })
            }
            add(Command(text(R.string.oa_share), "square.and.arrow.up") { share(it) })
            if (isWeb) add(Command(text(R.string.oa_copy_link), "link") { copyLink() })
            if (isPinned) {
                add(Command(text(R.string.oa_unpin), "pin.slash") {
                    unpin()
                    shell.showPage()
                })
            } else if (canPin) {
                add(Command(text(R.string.oa_pin), "pin") {
                    if (explainsPin()) return@Command
                    (state.selectedSpaceId ?: state.spaces.firstOrNull()?.id)?.let { workspace.pin(PinTarget.Pinned(it)) }
                    shell.showPage()
                })
            }
            if (!isPdf && isWeb) {
                add(
                    Command(
                        text(if (prefersDesktop) R.string.oa_request_mobile_site else R.string.oa_request_desktop_site),
                        if (prefersDesktop) "iphone" else "desktopcomputer",
                    ) { toggleDesktop() },
                )
            }
            if (isWeb) {
                add(Command(text(R.string.oa_blocking), "checkmark.shield") { shell.show(ShellScreen.Blocking) })
                add(Command(text(R.string.oa_permissions), "lock.fill") { shell.show(ShellScreen.Permissions) })
            }
            if (hasExtensions) add(Command(text(R.string.oa_extensions), "puzzlepiece.extension") { shell.show(ShellScreen.ExtensionActions) })
            if (canAddToHome) add(Command(text(R.string.oa_add_to_home_screen), "plus.square") { addToHome() })
            add(Command(text(R.string.oa_browser_context_print), "printer") { print() })
        }
    }

    companion object {
        private const val BATCH = 24
        private const val BATCH_NANOS = 150_000_000L
        private val ZOOMS = floatArrayOf(0.5f, 0.75f, 0.85f, 1f, 1.15f, 1.25f, 1.5f, 1.75f, 2f, 2.5f, 3f)

        /** The window's own. */
        fun of(context: Context, shell: Shell): PageCommands {
            val window = context.window
            return window.getTag(R.id.page_commands) as? PageCommands
                ?: PageCommands(context.activity, shell).also { window.setTag(R.id.page_commands, it) }
        }

        fun isWeb(url: String): Boolean = url.startsWith("https://", ignoreCase = true) || url.startsWith("http://", ignoreCase = true)

        /** The next step of the page's zoom; null at the end. */
        fun nextZoom(from: Float, isLarger: Boolean): Float? =
            if (isLarger) ZOOMS.firstOrNull { it > from + 0.001f } else ZOOMS.lastOrNull { it < from - 0.001f }

        /** A web page's host and port, a file's name; other addresses whole, and nothing for a blank tab. */
        fun displayAddress(url: String): String {
            if (url == Tab.BLANK_URL) return ""
            if (url.startsWith(Tab.CHAT_PREFIX)) return "OpenArc Chat"
            if (!isWeb(url)) return OpenedFiles.name(url) ?: url
            val uri = url.toUri()
            val host = uri.host.orEmpty().ifEmpty { return url }
            val shown = if (host.startsWith("www.", ignoreCase = true)) host.drop(4) else host
            return if (uri.port > 0) "$shown:${uri.port}" else shown
        }

        /** Commands with a word that starts with [text]; short texts name none. */
        fun matching(text: String, commands: List<Command>): List<Command> {
            val typed = text.trim()
            if (typed.length < 3) return emptyList()
            return commands.filter { command ->
                command.isEnabled && (command.title.startsWith(typed, ignoreCase = true) ||
                    command.title.split(' ').any { it.length > 2 && it.startsWith(typed, ignoreCase = true) })
            }.take(2)
        }
    }
}
