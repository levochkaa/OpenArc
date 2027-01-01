package com.levochkaa.openarc.ui.spaces

import android.content.Context
import android.icu.text.RelativeDateTimeFormatter
import android.icu.util.ULocale
import android.text.format.DateUtils
import android.view.View
import androidx.core.net.toUri
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.ArchiveEntry
import com.levochkaa.openarc.data.ArchiveException
import com.levochkaa.openarc.data.ArchivePage
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.SwipeAction
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.window
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The tabs closed on this device, by day, fifty at a time. A tap brings one back. */
class ArchiveScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    private val workspace = shell.workspace
    private val scope = context.activity.lifecycleScope

    /** The query [page] is for, or is being read for. */
    private var readQuery = ""

    /** Where each page up to the one shown starts. */
    private var cursors = listOf<String?>(null)
    private var page = ArchivePage(emptyList(), null)
    private var loading: Job? = null
    private var isLoading = true
    private var isChanging = false
    private var problem: Problem? = null
    private var revision: Int? = null

    /** The Auto-Archive time chosen last, which Retry chooses again if it could not be saved. */
    private var chosenLifetime: Pair<String?, String?>? = null

    override val title get() = context.getString(R.string.oa_archive)

    override val searchHint get() = context.getString(R.string.oa_search_archive)

    override val actions
        get() = listOf(BarAction(context.getString(R.string.oa_browser_site_control_more), "ellipsis", isLeading = true, onClick = ::showMenu))

    private val canChange get() = workspace.state.value.canManageArchive && !isChanging

    override fun createView(): View = super.createView().apply {
        whileAttached {
            launch {
                workspace.state.collect {
                    if (revision != it.archiveRevision) {
                        revision = it.archiveRevision
                        load(listOf(null), keepsPlace = page.entries.isNotEmpty())
                    } else {
                        reload()
                    }
                }
            }
            launch { shell.services.favicons.changes.collect { reload() } }
        }
    }

    // Reading

    /** Shows the page that starts at the last of [starts]. The rows on screen stay until it is read. */
    private fun load(starts: List<String?>, wait: Long = 0, keepsPlace: Boolean = false) {
        cursors = starts
        loading?.cancel()
        isLoading = true
        problem = null
        reload()
        loading = scope.launch {
            delay(wait)
            try {
                page = workspace.loadArchive(readQuery, starts.last())
            } catch (error: ArchiveException) {
                page = ArchivePage(emptyList(), null)
                problem = Problem(error.message.orEmpty(), if (error.canRetry) ({ load(starts) }) else null)
            }
            isLoading = false
            reload()
            if (!keepsPlace) recycler.scrollToPosition(0)
        }
    }

    // Showing

    private val shownProblem: Problem?
        get() {
            val state = workspace.state.value
            return state.sessionError?.let { Problem(it, ::retryPersistence) } ?: problem
                ?: state.tabLifetimeError?.let { Problem(it, ::retryLifetime) } ?: state.archiveError?.let { Problem(it) }
        }

    override val emptyText: CharSequence?
        get() = when {
            shownProblem != null -> null
            isLoading -> context.getString(R.string.oa_loading_archive)
            readQuery.isNotEmpty() -> context.getString(R.string.oa_no_matching_tabs)
            else -> context.getString(R.string.oa_no_archived_tabs) + "\n" + context.getString(R.string.oa_tabs_you_close_appear_here)
        }

    override fun ListBuilder.build() {
        // The core takes no longer ones.
        val typed = query.take(256)
        if (typed != readQuery) {
            readQuery = typed
            scope.launch { load(listOf(null), wait = 200) }
        }
        problem(context, shownProblem, isEnabled = !isChanging)
        for ((day, entries) in page.entries.groupBy { dayTitle(it.archivedAt) }) {
            section(day, header = day) { entries.mapTo(this, ::row) }
        }
        val isEnabled = !isLoading && !isChanging
        val pages = listOfNotNull(
            if (cursors.size > 1) pageRow(R.string.oa_newer, isEnabled) { load(cursors.dropLast(1)) } else null,
            if (page.cursor != null) pageRow(R.string.oa_older, isEnabled) { load(cursors + page.cursor) } else null,
        )
        if (pages.isNotEmpty()) section("pages") { addAll(pages) }
    }

    private fun pageRow(title: Int, isEnabled: Boolean, onClick: () -> Unit) =
        ListRow.Item("page$title", context.getString(title), role = ListRow.Role.ACTION, isEnabled = isEnabled) { onClick() }

    private fun row(entry: ArchiveEntry): ListRow {
        val group = entry.group
        val isChat = entry.url.startsWith(Tab.CHAT_PREFIX)
        val lines = if (context.resources.configuration.fontScale > 1.3f) 0 else 1
        val icon = when {
            isChat -> "bubble.left.and.bubble.right.fill"
            group != null -> if (group.isSpace) "square.stack" else "folder"
            else -> "globe"
        }
        return ListRow.Item(
            id = entry.id,
            title = group?.title ?: entry.title.ifEmpty { entry.url.toUri().host ?: entry.url },
            subtitle = when {
                isChat -> "OpenArc Chat"
                group != null -> null
                else -> entry.url.replace(Regex("^https?://", RegexOption.IGNORE_CASE), "")
            },
            image = context.pageIcon(shell.services.favicons, if (icon == "globe") entry.url else "", icon),
            titleLines = lines,
            subtitleLines = lines,
            isEnabled = canChange,
            swipe = if (canChange) listOf(SwipeAction(context.getString(R.string.oa_delete), "trash", isDestructive = true) { delete(entry) }) else emptyList(),
            spoken = DateUtils.formatDateTime(
                context, entry.archivedAt, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_TIME or DateUtils.FORMAT_SHOW_YEAR,
            ),
            clickLabel = context.getString(R.string.oa_restore_tab),
            onLongClick = { view ->
                if (canChange) {
                    Menus.show(
                        view,
                        listOf(
                            MenuItem(context.getString(R.string.oa_restore_tab), "arrow.uturn.backward") { restore(entry) },
                            MenuItem(context.getString(R.string.oa_delete), "trash", isDestructive = true) { delete(entry) },
                        ),
                    )
                }
            },
        ) { restore(entry) }
    }

    private fun showMenu(anchor: View) {
        val state = workspace.state.value
        val lifetime = workspace.tabLifetime
        val times = LIFETIMES.map { (key, name) ->
            MenuItem(context.getString(name), isChecked = key == lifetime) {
                chooseLifetime(key)
            }
        }
        // An archive known to be empty has nothing to clear.
        val isEmpty = page.entries.isEmpty() && readQuery.isEmpty() && cursors.size == 1 && !isLoading && problem == null
        Menus.show(
            anchor,
            listOf(
                MenuItem(
                    context.getString(R.string.oa_auto_archive), "timer",
                    subtitle = context.getString(LIFETIMES.first { it.first == lifetime }.second), submenu = times,
                    isEnabled = state.canManageArchive,
                ),
                MenuItem(
                    context.getString(R.string.oa_clear_archive), "trash", isDestructive = true, isEnabled = canChange && !isEmpty,
                    onClick = ::askToClear,
                ),
            ),
        )
    }

    // Changing

    private fun chooseLifetime(key: String?) {
        chosenLifetime = key to workspace.tabLifetime
        workspace.tabLifetime = key
        reload()
    }

    private fun retryLifetime() {
        val (key, previous) = chosenLifetime ?: (null to null)
        if (key != previous && workspace.tabLifetime == previous) return chooseLifetime(key)
        scope.launch { workspace.reloadTabLifetime() }
    }

    private fun restore(entry: ArchiveEntry) {
        if (!canChange) return
        context.window.hideKeyboard()
        if (workspace.restoreArchived(entry.id)) shell.showPage() else reload()
    }

    private fun delete(entry: ArchiveEntry) {
        if (!canChange) return
        page = page.copy(entries = page.entries - entry)
        change(retry = { delete(entry) }) { workspace.deleteArchived(entry.id) }
    }

    private fun askToClear() {
        context.window.hideKeyboard()
        // Tabs archived while the question waits stay.
        scope.launch {
            val boundary = try {
                workspace.archiveBoundary()
            } catch (error: ArchiveException) {
                problem = Problem(error.message.orEmpty(), ::askToClear)
                return@launch reload()
            }
            if (!view.isAttachedToWindow) return@launch
            Alert(
                context, context.getString(R.string.oa_clear_archive_2),
                context.getString(R.string.oa_remove_all_currently_archived_tabs_including_those_hidden_by_search_tabs),
                actions = listOf(
                    AlertAction(context.getString(R.string.oa_clear_archive), AlertAction.Role.DESTRUCTIVE) { clear(boundary) },
                    AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
                ),
            ).show()
        }
    }

    private fun clear(boundary: Long): Unit = change(retry = { clear(boundary) }) { workspace.clearArchive(boundary) }

    /** The archive's new revision reads the list again; after a failure nothing changed, so this does. */
    private fun change(retry: () -> Unit, action: suspend () -> Boolean) {
        isChanging = true
        problem = null
        reload()
        scope.launch {
            val isDone = action()
            isChanging = false
            if (isDone) return@launch reload()
            load(cursors, keepsPlace = true)
            loading?.join()
            val text = workspace.state.value.archiveError ?: context.getString(R.string.oa_the_archive_could_not_be_changed_try_again)
            problem = Problem(text, retry)
            reload()
        }
    }

    private fun retryPersistence() {
        isChanging = true
        reload()
        scope.launch {
            workspace.retryPersistence()
            isChanging = false
            load(listOf(null))
        }
    }

    private companion object {
        val LIFETIMES = listOf(
            null to R.string.oa_off,
            "12h" to R.string.oa_after_12_hours,
            "24h" to R.string.oa_after_1_day,
            "3d" to R.string.oa_after_3_days,
            "7d" to R.string.oa_after_7_days,
            "30d" to R.string.oa_after_30_days,
        )
    }

    /** Today, yesterday, 3 days ago, 2 weeks ago, then months. */
    private fun dayTitle(time: Long): String {
        val zone = ZoneId.systemDefault()
        val days = ChronoUnit.DAYS.between(Instant.ofEpochMilli(time).atZone(zone).toLocalDate(), LocalDate.now(zone))
        val locale = context.resources.configuration.locales[0]
        val words = RelativeDateTimeFormatter.getInstance(ULocale.forLocale(locale))
        return when {
            days <= 0 -> context.getString(R.string.oa_today)
            days < 7 -> words.format(-days.toDouble(), RelativeDateTimeFormatter.RelativeDateTimeUnit.DAY)
            days < 35 -> words.formatNumeric(-(days / 7).toDouble(), RelativeDateTimeFormatter.RelativeDateTimeUnit.WEEK)
            else -> DateUtils.formatDateTime(
                context, time, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_NO_MONTH_DAY or DateUtils.FORMAT_SHOW_YEAR,
            )
        }.replaceFirstChar { it.titlecase(locale) }
    }
}
