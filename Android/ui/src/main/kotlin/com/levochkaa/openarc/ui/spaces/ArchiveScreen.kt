package com.levochkaa.openarc.ui.spaces

import android.content.Context
import android.icu.text.DisplayContext
import android.icu.text.NumberFormat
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
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GroupedList
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.SwipeAction
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbol
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The tabs closed on this device, by day, fifty at a time. A tap brings one back. */
class ArchiveScreen(context: Context, private val shell: Shell) : Screen(context) {
    private val workspace = shell.workspace
    private val scope = context.activity.lifecycleScope
    private val list = GroupedList(context)
    private lateinit var search: SearchField
    private lateinit var newer: View
    private lateinit var older: View

    private var query = ""

    /** Where each page up to the one shown starts. */
    private var cursors = listOf<String?>(null)
    private var page = ArchivePage(emptyList(), null)
    private var loading: Job? = null
    private var isLoading = true
    private var isChanging = false
    private var problem: Problem? = null
    private var revision: Int? = null

    override val title get() = context.getString(R.string.archive)

    override val actions
        get() = listOf(BarAction(context.getString(R.string.browser_site_control_more), "ellipsis", onClick = ::showMenu))

    private val canChange get() = workspace.state.value.canManageArchive && !isChanging

    override fun createView(): View = FloatingBar(
        context, list, BAR_HEIGHT, setInsets = { top, bottom -> list.setPadding(0, top, 0, bottom - list.dp(24)) }, ::makeBar,
    ).apply {
        whileAttached {
            launch {
                workspace.state.collect {
                    if (revision != it.archiveRevision) {
                        revision = it.archiveRevision
                        load(listOf(null))
                    }
                    render()
                }
            }
            launch { shell.services.favicons.changes.collect { render() } }
        }
        render()
    }

    private fun makeBar(backdrop: GlassBackdrop) = context.row {
        clipChildren = false
        search = SearchField(context, backdrop, context.getString(R.string.search_archive)) { setQuery(it.trim()) }
        newer = pageButton(backdrop, R.string.newer, pointsBack = true) { load(cursors.dropLast(1), scrollsUp = true) }
        older = pageButton(backdrop, R.string.older, pointsBack = false) { load(cursors + page.cursor, scrollsUp = true) }
        addView(newer, linear(dp(48), dp(48)).apply { marginEnd = dp(8) })
        addView(search, linear(0, dp(48), 1f))
        addView(older, linear(dp(48), dp(48)).apply { marginStart = dp(8) })
    }

    private fun pageButton(backdrop: GlassBackdrop, label: Int, pointsBack: Boolean, onClick: () -> Unit) =
        glass(context, backdrop).apply {
            addView(
                context.symbol("chevron.forward", 17f).apply { scaleX = if (pointsBack != context.activity.window.decorView.isRtl) -1f else 1f },
                frame(),
            )
            contentDescription = context.getString(label)
            asButton()
            setOnClickListener { onClick() }
        }

    // Reading

    private fun setQuery(new: String) {
        if (new == query) return
        query = new
        load(listOf(null), wait = 200)
    }

    /** Shows the page that starts at the last of [starts]. The rows on screen stay until it is read. */
    private fun load(starts: List<String?>, wait: Long = 0, scrollsUp: Boolean = false) {
        cursors = starts
        loading?.cancel()
        isLoading = true
        problem = null
        render()
        loading = scope.launch {
            delay(wait)
            try {
                page = workspace.loadArchive(query, starts.last())
            } catch (error: ArchiveException) {
                page = ArchivePage(emptyList(), null)
                problem = Problem(error.message.orEmpty(), if (error.canRetry) ({ load(starts) }) else null)
            }
            isLoading = false
            render()
            if (scrollsUp) list.recycler.scrollToPosition(0)
        }
    }

    // Showing

    private fun render() {
        val state = workspace.state.value
        val problem = state.sessionError?.let { Problem(it, ::retryPersistence) } ?: problem ?: state.archiveError?.let { Problem(it) }
        list.emptyText = when {
            problem != null -> null
            isLoading -> context.getString(R.string.loading_archive)
            query.isNotEmpty() -> context.getString(R.string.no_matching_tabs)
            else -> context.getString(R.string.no_archived_tabs) + "\n" + context.getString(R.string.tabs_you_close_appear_here)
        }
        list.set(
            ListBuilder().apply {
                problem(context, problem, isEnabled = !isChanging)
                for ((day, entries) in page.entries.groupBy { dayTitle(it.archivedAt) }) {
                    section(day, header = day) { entries.mapTo(this, ::row) }
                }
            }.sections,
            animated = true,
        )
        newer.setShown(cursors.size > 1)
        older.setShown(page.cursor != null)
    }

    private fun View.setShown(isShown: Boolean) {
        visibility = if (isShown) View.VISIBLE else View.GONE
        isEnabled = !isLoading && !isChanging
    }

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
            swipe = if (canChange) listOf(SwipeAction(context.getString(R.string.delete), "trash", isDestructive = true) { delete(entry) }) else emptyList(),
            onLongClick = { view ->
                if (canChange) {
                    Menus.show(
                        view,
                        listOf(
                            MenuItem(context.getString(R.string.restore_tab), "arrow.uturn.backward") { restore(entry) },
                            MenuItem(context.getString(R.string.delete), "trash", isDestructive = true) { delete(entry) },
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
                workspace.tabLifetime = key
                render()
            }
        }
        // An archive known to be empty has nothing to clear.
        val isEmpty = page.entries.isEmpty() && query.isEmpty() && cursors.size == 1 && !isLoading && problem == null
        Menus.show(
            anchor,
            listOf(
                MenuItem(
                    context.getString(R.string.auto_archive), "timer",
                    subtitle = context.getString(LIFETIMES.first { it.first == lifetime }.second), submenu = times,
                    isEnabled = state.canManageArchive,
                ),
                MenuItem(
                    context.getString(R.string.clear_archive), "trash", isDestructive = true, isEnabled = canChange && !isEmpty,
                    onClick = ::askToClear,
                ),
            ),
        )
    }

    // Changing

    private fun restore(entry: ArchiveEntry) {
        if (!canChange) return
        search.hideKeyboard()
        if (workspace.restoreArchived(entry.id)) shell.showPage() else render()
    }

    private fun delete(entry: ArchiveEntry) {
        if (!canChange) return
        page = page.copy(entries = page.entries - entry)
        change(retry = { delete(entry) }) { workspace.deleteArchived(entry.id) }
    }

    private fun askToClear() {
        search.hideKeyboard()
        // Tabs archived while the question waits stay.
        scope.launch {
            val boundary = try {
                workspace.archiveBoundary()
            } catch (error: ArchiveException) {
                problem = Problem(error.message.orEmpty(), ::askToClear)
                return@launch render()
            }
            if (!view.isAttachedToWindow) return@launch
            Alert(
                context, context.getString(R.string.clear_archive_2),
                context.getString(R.string.remove_all_currently_archived_tabs_including_those_hidden_by_search_tabs),
                actions = listOf(
                    AlertAction(context.getString(R.string.clear_archive), AlertAction.Role.DESTRUCTIVE) { clear(boundary) },
                    AlertAction(context.getString(R.string.cancel), AlertAction.Role.CANCEL),
                ),
            ).show()
        }
    }

    private fun clear(boundary: Long): Unit = change(retry = { clear(boundary) }) { workspace.clearArchive(boundary) }

    /** The archive's new revision reads the list again; after a failure nothing changed, so this does. */
    private fun change(retry: () -> Unit, action: suspend () -> Boolean) {
        isChanging = true
        problem = null
        render()
        scope.launch {
            val isDone = action()
            isChanging = false
            if (isDone) return@launch render()
            load(cursors)
            loading?.join()
            val text = workspace.state.value.archiveError ?: context.getString(R.string.the_archive_could_not_be_changed_try_again)
            problem = Problem(text, retry)
            render()
        }
    }

    private fun retryPersistence() {
        isChanging = true
        render()
        scope.launch {
            workspace.retryPersistence()
            isChanging = false
            load(listOf(null))
        }
    }

    private companion object {
        val LIFETIMES = listOf(
            null to R.string.off,
            "12h" to R.string.after_12_hours,
            "24h" to R.string.after_1_day,
            "3d" to R.string.after_3_days,
            "7d" to R.string.after_7_days,
            "30d" to R.string.after_30_days,
        )
    }

    /** Today, yesterday, 3 days ago, 2 weeks ago, then months. */
    private fun dayTitle(time: Long): String {
        val zone = ZoneId.systemDefault()
        val days = ChronoUnit.DAYS.between(Instant.ofEpochMilli(time).atZone(zone).toLocalDate(), LocalDate.now(zone))
        val locale = context.resources.configuration.locales[0]
        val words = RelativeDateTimeFormatter.getInstance(
            ULocale.forLocale(locale), NumberFormat.getInstance(locale), RelativeDateTimeFormatter.Style.LONG,
            DisplayContext.CAPITALIZATION_FOR_UI_LIST_OR_MENU,
        )
        return when {
            days <= 0 -> context.getString(R.string.today)
            days < 7 -> words.format(-days.toDouble(), RelativeDateTimeFormatter.RelativeDateTimeUnit.DAY)
            days < 35 -> words.formatNumeric(-(days / 7).toDouble(), RelativeDateTimeFormatter.RelativeDateTimeUnit.WEEK)
            else -> DateUtils.formatDateTime(
                context, time, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_NO_MONTH_DAY or DateUtils.FORMAT_SHOW_YEAR,
            )
        }
    }
}
