package com.levochkaa.openarc.gallery

import android.os.Bundle
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.data.SyncState
import com.levochkaa.openarc.data.downloads.Downloads
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.spaces.AccountScreen
import com.levochkaa.openarc.ui.spaces.ArchiveScreen
import com.levochkaa.openarc.ui.spaces.DownloadsScreen
import com.levochkaa.openarc.ui.spaces.SpacesScreen
import kotlinx.coroutines.flow.update

/**
 * `--es show spaces|archive|downloads|account`, and `--es state` with `empty`, `many` (Spaces), `error` (archive, account),
 * `slow` (archive), `locked` or a [SyncState] in lowercase.
 */
class SpacesActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        FakeShell.start(this) { shell ->
            val state = intent.getStringExtra("state")
            shell.workspace.failsArchive = state == "error"
            if (state == "slow") shell.workspace.archiveDelay = 2f
            if (state == "locked") shell.workspace.isLocked = true
            if (state == "many") for (name in listOf("Travel", "School", "Music", "House", "Garden", "Money", "Sport", "Recipes")) {
                shell.workspace.createSpace(name, "star")
            }
            SyncState.entries.find { it.name.lowercase() == state }?.let { sync ->
                shell.account.state.update { it.copy(email = "lee@example.com", userId = "user", sync = sync, lastSync = System.currentTimeMillis()) }
            }
            if (state == "error") shell.account.nextError = "The sync server did not answer. Try again."
            val screen = when (intent.getStringExtra("show")) {
                "archive" -> ArchiveScreen(this, shell)
                "downloads" -> DownloadsScreen(this, shell)
                "account" -> AccountScreen(this, shell)
                else -> SpacesScreen(this, shell)
            }
            Sheet.show(this, screen)
            if (screen is DownloadsScreen && state != "empty") startDownloads(shell.services.downloads)
        }
    }

    /** Files of every kind; the last ones run, stop, or fail. */
    private fun startDownloads(downloads: Downloads) {
        if (downloads.entries.value.isNotEmpty()) return
        val sites = listOf(
            "example.com/holiday.zip", "example.com/invoice-2026-11.pdf", "photos.example.com/IMG_2041.jpg", "video.example.com/talk.mp4",
            "music.example.com/song.mp3", "example.com/a-rather-long-name-of-a-spreadsheet-with-numbers-for-the-last-quarter.xlsx",
            "example.com/fail.dmg", "example.com/unknown.bin", "releases.example.com/system-image.iso",
        )
        downloads.addWindow { _, answer -> answer(true) }
        for (site in sites) downloads.start("https://$site")
        // Long enough to look at.
        downloads.entries.value.first().let { downloads.pause(it.id) }
    }
}
