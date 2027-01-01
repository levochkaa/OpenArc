package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.drawable.ClipDrawable
import android.graphics.drawable.LayerDrawable
import android.text.TextUtils
import android.text.format.Formatter
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import androidx.core.view.children
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.downloads.Download
import com.levochkaa.openarc.data.downloads.Download.Status
import com.levochkaa.openarc.data.downloads.DownloadService
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.AlertField
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.SwipeAction
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.alongRow
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.breakable
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import com.levochkaa.openarc.ui.system.Clipboard
import java.io.IOException
import kotlinx.coroutines.launch
import uniffi.openarc_core.CoreMobileDownloadKind

/** Transfers and finished files, newest first. The files are in the phone's Downloads folder; a tap opens one. */
class DownloadsScreen(context: Context, private val shell: Shell) : ListScreen(context) {
    private val downloads = shell.services.downloads
    private val scope = context.activity.lifecycleScope
    private val rows = mutableMapOf<String, DownloadRow>()
    private var isLoading = true
    private var isRetrying = false

    /** The kind the list is narrowed to; null shows every file. */
    private var kind: CoreMobileDownloadKind? = null
    private var kindBar: DownloadKindBar? = null

    /** What went wrong with one file, until the list changes. */
    private var fileProblem: String? = null

    override val title get() = context.getString(R.string.oa_downloads)

    override val actions
        get() = listOf(
            BarAction(
                context.getString(R.string.oa_clear_completed), "trash", isLeading = true, isEnabled = shownCompletedIds.isNotEmpty(),
                onClick = { askToClear() },
            ),
        )

    override val emptyText: CharSequence?
        get() = when {
            isLoading -> context.getString(R.string.oa_loading_downloads)
            downloads.error.value != null -> null
            else -> context.getString(R.string.oa_no_downloads) + "\n" + context.getString(R.string.oa_files_you_download_appear_here)
        }

    override fun createView(): View = super.createView().apply {
        whileAttached {
            launch {
                downloads.refresh()
                isLoading = false
                reload()
            }
            launch { downloads.error.collect { reload() } }
            launch {
                var ids = emptyList<String>()
                downloads.entries.collect { entries ->
                    for (entry in entries) rows[entry.id]?.show(entry)
                    // Progress comes many times a second and changes no row's place.
                    val new = entries.map { it.id + downloads.canRemove(it.id) + it.kind }
                    if (new != ids) {
                        ids = new
                        fileProblem = null
                        rows.keys.retainAll(entries.mapTo(HashSet()) { it.id })
                        reload()
                    }
                    updateBar()
                }
            }
        }
    }

    override fun ListBuilder.build() {
        val listProblem = downloads.error.value?.let { Problem(context.getString(it), ::retry) }
        problem(context, listProblem ?: fileProblem?.let { Problem(it) }, isEnabled = !isRetrying)
        val kinds = downloads.entries.value.mapTo(sortedSetOf()) { it.kind }.toList()
        // The last file of the kind has gone.
        if (kind !in kinds) kind = null
        if (kinds.size > 1) {
            section("kinds", gap = 0) {
                add(ListRow.Custom("kinds", isWide = true) {
                    DownloadKindBar(context, ::choose).also {
                        it.show(kinds, kind)
                        kindBar = it
                    }
                })
            }
            kindBar?.show(kinds, kind)
        }
        // The buttons are taller for a finger than they look.
        section("files", gap = if (kinds.size > 1) 5 else null) {
            for (entry in shownEntries) {
                val delete = SwipeAction(context.getString(R.string.oa_delete), "trash", isDestructive = true) { setAside(entry.id) }
                add(ListRow.Custom(entry.id, swipe = if (downloads.canRemove(entry.id)) listOf(delete) else emptyList()) { rowView(entry.id) })
            }
        }
    }

    private val shownEntries get() = downloads.entries.value.filter { kind == null || it.kind == kind }

    private val shownCompletedIds get() = shownEntries.mapTo(HashSet()) { it.id }.apply { retainAll(downloads.completedIds) }

    private fun choose(kind: CoreMobileDownloadKind?) {
        this.kind = kind
        reload(animated = false)
        updateBar()
    }

    private fun rowView(id: String) = DownloadRow(
        context, onClick = { open(id) }, onMenu = { showMenu(id, it) },
        onPause = { if (entry(id)?.status == Status.PAUSED) downloads.resume(id) else downloads.pause(id) },
        onCancel = { downloads.cancel(id) },
    ).also { row ->
        rows[id] = row
        entry(id)?.let(row::show)
    }

    private fun entry(id: String) = downloads.entries.value.firstOrNull { it.id == id }

    private fun retry() {
        isRetrying = true
        reload()
        scope.launch {
            downloads.retry()
            isRetrying = false
            reload()
        }
    }

    // One file

    private fun showMenu(id: String, anchor: View) {
        val entry = entry(id) ?: return
        val isCompleted = entry.status == Status.COMPLETED
        val items = buildList {
            if (isCompleted) {
                add(MenuItem(context.getString(R.string.oa_open), "arrow.up.right") { open(id) })
                if (OpenedFiles.canOpen(entry.fileName)) {
                    add(MenuItem(context.getString(R.string.oa_open_in_another_app), "square.on.square") { openElsewhere(entry) })
                }
                add(MenuItem(context.getString(R.string.oa_share), "square.and.arrow.up") { share(entry) })
                add(MenuItem(context.getString(R.string.oa_rename), "pencil") { askForName(entry) })
            }
            entry.linkUrl?.let { url ->
                add(MenuItem(context.getString(R.string.oa_copy_link), "link") { Clipboard.copyLink(context, url, shell) })
            }
            if (downloads.canRemove(id)) {
                add(MenuItem(context.getString(R.string.oa_browser_downloads_remove_from_list), "minus.circle") {
                    scope.launch { downloads.remove(id, deletingFile = false) }
                })
            }
            if (isCompleted) {
                add(MenuItem(context.getString(R.string.oa_delete), "trash", isDestructive = true) { askToDelete(id) })
            }
        }
        if (items.isEmpty()) return
        Haptics.medium(anchor)
        Menus.show(anchor, items)
    }

    private fun open(id: String) {
        val entry = entry(id)?.takeIf { it.status == Status.COMPLETED } ?: return
        if (OpenedFiles.canOpen(entry.fileName)) openHere(entry) else openElsewhere(entry)
    }

    /** In a tab, which closes this screen. */
    private fun openHere(entry: Download) {
        val uri = entry.uri ?: return
        scope.launch {
            try {
                val address = OpenedFiles(context).take(uri, entry.mimeType, entry.fileName)
                shell.workspace.openLink(address, inBackground = false, entry.isPrivate)
                shell.showPage()
            } catch (_: IOException) {
                fileProblem = context.getString(R.string.oa_this_file_cant_be_opened)
                reload()
            }
        }
    }

    private fun openElsewhere(entry: Download) {
        val intent = Intent(Intent.ACTION_VIEW).setDataAndType(entry.uri, entry.mimeType).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        start(intent)
    }

    private fun share(entry: Download) {
        val intent = Intent(Intent.ACTION_SEND).setType(entry.mimeType).putExtra(Intent.EXTRA_STREAM, entry.uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        start(Intent.createChooser(intent, null))
    }

    private fun start(intent: Intent) {
        fileProblem = try {
            context.activity.startActivity(intent)
            null
        } catch (_: ActivityNotFoundException) {
            context.getString(R.string.oa_no_app_on_this_device_can_open_the_file)
        }
        reload()
    }

    private fun askForName(entry: Download) {
        Alert(
            context, context.getString(R.string.oa_rename),
            // The ending stays unless the person goes for it.
            fields = listOf(
                AlertField("", entry.fileName, id = "browser.downloads.name", selected = entry.fileName.substringBeforeLast('.').length),
            ),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
                AlertAction(context.getString(R.string.oa_save), AlertAction.Role.PREFERRED) { texts -> rename(entry.id, texts.first()) },
            ),
        ).show()
    }

    private fun rename(id: String, name: String) {
        scope.launch {
            fileProblem = if (downloads.rename(id, name)) null else context.getString(R.string.oa_this_file_cant_be_renamed)
            reload()
        }
    }

    /** A swipe asks nothing: the file goes once Undo does. */
    private fun setAside(id: String) {
        // One without a file only leaves the list.
        if (entry(id)?.uri == null) return delete(id)
        if (!downloads.setAside(id)) return
        reload()
        val undo = ToastAction(
            context.getString(R.string.oa_browser_context_undo), onLeave = { downloads.deleteAside(id) },
        ) { downloads.bringBack(id) }
        shell.toast(context.getString(R.string.oa_download_deleted), "trash", undo)
    }

    private fun askToDelete(id: String) {
        val entry = entry(id) ?: return
        // One without a file only leaves the list.
        if (entry.uri == null) return delete(id)
        ask(context.getString(R.string.oa_delete_download), breakable(entry.fileName), context.getString(R.string.oa_delete)) { delete(id) }
    }

    private fun delete(id: String) {
        scope.launch {
            val isDeleted = downloads.remove(id, deletingFile = true)
            if (isDeleted || downloads.error.value != null) return@launch
            fileProblem = context.getString(R.string.oa_this_download_can_no_longer_be_deleted)
            reload()
        }
    }

    private fun askToClear() {
        // Files that finish while the question waits stay.
        val ids = shownCompletedIds
        ask(context.getString(R.string.oa_clear_completed_downloads), null, context.getString(R.string.oa_clear_completed_2)) {
            scope.launch { downloads.clear(ids) }
        }
    }

    private fun ask(title: String, message: String?, action: String, onConfirm: () -> Unit) {
        Alert(
            context, title, message,
            actions = listOf(
                AlertAction(action, AlertAction.Role.DESTRUCTIVE) { onConfirm() },
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
            ),
        ).show()
    }
}

/** All, then a button for each kind in the list. It scrolls sideways from edge to edge. */
@SuppressLint("ViewConstructor")
private class DownloadKindBar(context: Context, private val onChoose: (CoreMobileDownloadKind?) -> Unit) : HorizontalScrollView(context) {
    private val row = context.row { setPaddingRelative(dp(12), 0, dp(12), 0) }
    private var shown: List<CoreMobileDownloadKind>? = null

    init {
        isHorizontalScrollBarEnabled = false
        addView(row)
    }

    fun show(kinds: List<CoreMobileDownloadKind>, chosen: CoreMobileDownloadKind?) {
        if (kinds != shown) {
            shown = kinds
            row.removeAllViews()
            for (kind in listOf(null) + kinds) row.addView(Chip(context, kind) { onChoose(kind) }, linear(WRAP, dp(48)))
        }
        for (chip in row.children) chip.isSelected = (chip as Chip).kind == chosen
    }

    private class Chip(context: Context, val kind: CoreMobileDownloadKind?, onClick: () -> Unit) : FrameLayout(context) {
        private val look = kind?.let(::look)
        private val icon = look?.let { context.symbol(it.symbol, 15f) }
        private val label = context.text(TextStyle.SUBHEADLINE, context.getString(look?.title ?: R.string.oa_browser_library_filter_all))
        private val pill = context.row {
            setPaddingRelative(dp(if (icon == null) 14 else 11), 0, dp(14), 0)
            icon?.let { addView(it, linear(dp(20), dp(20)).apply { marginEnd = dp(6) }) }
            addView(label, linear(WRAP))
        }

        init {
            // A finger gets 48 dp, the eye 34.
            addView(pill, frame(WRAP, dp(34), Gravity.CENTER).apply { setMargins(dp(4), 0, dp(4), 0) })
            checkId = "browser.downloads.kind.${kind?.name?.lowercase() ?: "all"}"
            contentDescription = label.text
            asButton()
            setOnClickListener { onClick() }
            PressFeedback(this, 0.96f)
            themed { paint(it) }
        }

        override fun setSelected(selected: Boolean) {
            super.setSelected(selected)
            paint(Palette.of(context))
        }

        private fun paint(palette: Palette) {
            pill.background = rounded(if (isSelected) palette.label else palette.groupedRow, dp(17f))
            label.setTextColor(if (isSelected) palette.groupedBackground else palette.label)
            icon?.imageTintList = look?.let { tintOf(it.color(palette)) }
        }
    }

    private class Look(val title: Int, val symbol: String, val color: (Palette) -> Int)

    private companion object {
        fun look(kind: CoreMobileDownloadKind) = when (kind) {
            CoreMobileDownloadKind.APP -> Look(R.string.oa_apps, "square.grid.2x2.fill") { it.green }
            CoreMobileDownloadKind.IMAGE -> Look(R.string.oa_browser_library_filter_images, "photo.fill") { it.teal }
            CoreMobileDownloadKind.VIDEO -> Look(R.string.oa_videos, "film.fill") { it.indigo }
            CoreMobileDownloadKind.AUDIO -> Look(R.string.oa_browser_library_download_kind_audio, "music.note") { it.purple }
            CoreMobileDownloadKind.PDF -> Look(R.string.oa_pdfs, "doc.richtext.fill") { it.red }
            CoreMobileDownloadKind.DOCUMENT -> Look(R.string.oa_browser_library_filter_documents, "doc.text.fill") { it.blue }
            CoreMobileDownloadKind.OTHER -> Look(R.string.oa_other, "doc.zipper") { it.orange }
        }
    }
}

/** A file's kind, name and state, with the transfer's line and buttons while it runs. */
@SuppressLint("ViewConstructor")
private class DownloadRow(
    context: Context, onClick: () -> Unit, private val onMenu: (View) -> Unit, onPause: () -> Unit, onCancel: () -> Unit,
) : LinearLayout(context) {
    private val icon = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }
    private val name = context.text(TextStyle.BODY).alongRow().apply {
        maxLines = 2
        ellipsize = TextUtils.TruncateAt.END
    }
    private var color: (Palette) -> Int = { it.blue }
    private var isFailed = false
    private val status = context.text(TextStyle.FOOTNOTE).alongRow()
    private val progress = ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
        max = 1000
        themed {
            val track = rounded(it.fill, dp(2f))
            val fill = ClipDrawable(rounded(it.blue, dp(2f)), Gravity.START, ClipDrawable.HORIZONTAL)
            progressDrawable = LayerDrawable(arrayOf(track, fill)).apply {
                setId(0, android.R.id.background)
                setId(1, android.R.id.progress)
            }
            indeterminateTintList = tintOf(it.blue)
        }
    }
    private val pause = context.symbolButton("pause.fill", 17f, "", color = { it.blue }) { onPause() }
    private val cancel = context.symbolButton("xmark.circle.fill", 20f, context.getString(R.string.oa_cancel), color = { it.secondaryLabel }) {
        onCancel()
    }
    private var shown: Status? = null

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(64)
        themed {
            background = pressable(it.pressed, rounded(-1, dp(12f)))
            paint(it)
        }
        addView(icon, linear(dp(30), dp(30)).apply { marginStart = dp(14) })
        addView(
            context.column {
                addView(name, linear())
                addView(progress, linear(MATCH, dp(4)).apply {
                    topMargin = dp(6)
                    bottomMargin = dp(3)
                })
                addView(status, linear().apply { topMargin = dp(2) })
            },
            linear(0, weight = 1f).apply {
                marginStart = dp(16)
                marginEnd = dp(8)
                topMargin = dp(10)
                bottomMargin = dp(10)
            },
        )
        addView(pause, linear(dp(48), dp(48)))
        addView(cancel, linear(dp(48), dp(48)).apply { marginEnd = dp(4) })
        setOnClickListener { onClick() }
        setOnLongClickListener {
            onMenu(it)
            true
        }
    }

    fun show(entry: Download) {
        val title = breakable(entry.fileName)
        if (name.text.toString() != title || shown == null) {
            name.text = title
            name.contentDescription = entry.fileName
            val (symbol, color) = kind(entry.mimeType, entry.fileName)
            icon.setImageDrawable(Symbols.drawable(context, symbol, 22f, SymbolWeight.REGULAR))
            this.color = color
        }
        val isRunning = entry.status == Status.DOWNLOADING || entry.status == Status.PAUSED
        progress.isVisible = isRunning || entry.status == Status.SAVING
        progress.isIndeterminate = entry.progress == null && entry.status != Status.PAUSED
        progress.progress = ((entry.progress ?: 0f) * progress.max).toInt()
        pause.isVisible = isRunning
        cancel.isVisible = isRunning
        setPaddingRelative(0, 0, if (isRunning) 0 else dp(8), 0)
        val isPaused = entry.status == Status.PAUSED
        if (isRunning && shown != entry.status) {
            pause.setImageDrawable(Symbols.drawable(context, if (isPaused) "play.fill" else "pause.fill", 17f, SymbolWeight.MEDIUM))
            pause.contentDescription = context.getString(if (isPaused) R.string.oa_resume else R.string.oa_browser_mini_player_pause)
        }
        isFailed = entry.status == Status.FAILED
        paint(Palette.of(context))
        status.text = when (entry.status) {
            Status.DOWNLOADING, Status.PAUSED -> DownloadService.progress(context, entry)
            Status.SAVING -> context.getString(R.string.oa_saving)
            Status.COMPLETED -> listOfNotNull(Formatter.formatShortFileSize(context, entry.receivedBytes), entry.host).joinToString(" · ")
            Status.CANCELLED -> context.getString(R.string.oa_cancelled)
            Status.FAILED -> entry.error ?: context.getString(R.string.oa_failed)
        }
        status.contentDescription =
            if (entry.status == Status.COMPLETED) "${context.getString(R.string.oa_completed)}, ${status.text}" else null
        isClickable = entry.status == Status.COMPLETED
        shown = entry.status
    }

    private fun paint(palette: Palette) {
        icon.imageTintList = tintOf(color(palette))
        status.setTextColor(if (isFailed) palette.red else palette.secondaryLabel)
    }

    private fun kind(mimeType: String, fileName: String): Pair<String, (Palette) -> Int> = when {
        fileName.substringAfterLast('.', "").lowercase() in ARCHIVES -> "doc.zipper" to { it.orange }
        mimeType == "application/pdf" -> "doc.richtext.fill" to { it.red }
        mimeType.startsWith("image/") -> "photo.fill" to { it.teal }
        mimeType.startsWith("video/") -> "film.fill" to { it.indigo }
        mimeType.startsWith("audio/") -> "music.note" to { it.purple }
        else -> "doc.text.fill" to { it.blue }
    }

    private companion object {
        val ARCHIVES = setOf("zip", "gz", "tgz", "bz2", "xz", "zst", "tar", "7z", "rar", "jar", "apk")
    }
}
