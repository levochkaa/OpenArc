package com.levochkaa.openarc.data.downloads

import kotlinx.coroutines.flow.StateFlow

/** What [DownloadService] keeps alive and shows while any of it is active. */
interface Transfers {
    val entries: StateFlow<List<Download>>

    fun cancel(id: String)
}
