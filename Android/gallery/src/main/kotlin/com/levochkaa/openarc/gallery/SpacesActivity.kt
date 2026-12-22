package com.levochkaa.openarc.gallery

import android.os.Bundle
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.spaces.AccountScreen
import com.levochkaa.openarc.ui.spaces.ArchiveScreen
import com.levochkaa.openarc.ui.spaces.DownloadsScreen
import com.levochkaa.openarc.ui.spaces.SpacesScreen

/** `--es show spaces|archive|downloads|account`; without it the window has a button for each. */
class SpacesActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        FakeShell.start(this) { shell ->
            val screen = when (intent.getStringExtra("show")) {
                "archive" -> ArchiveScreen(this, shell)
                "downloads" -> DownloadsScreen(this, shell)
                "account" -> AccountScreen(this, shell)
                else -> SpacesScreen(this, shell)
            }
            Sheet.show(this, screen)
        }
    }
}
