package com.levochkaa.openarc.data.profile

import android.content.Context
import androidx.core.content.edit

/**
 * The tabs of this device that stay at the start of the switcher and open when the others close, the first pinned first.
 * They stay out of the synced list, whose records the server takes only with the fields it knows.
 */
internal class PinnedTabs(context: Context) {
    private val preferences = context.getSharedPreferences("MobileTabs", Context.MODE_PRIVATE)

    var ids: List<String> = preferences.getString(KEY, null)?.split('\n')?.filter(String::isNotEmpty).orEmpty()
        private set

    /** Where tabs that closed while pinned stood, by archive entry, so Undo pins them again. */
    private val closed = HashMap<String, Int>()

    fun pin(id: String) = save(ids - id + id)

    fun unpin(id: String) = save(ids - id)

    fun close(id: String, archiveId: String?) {
        val index = ids.indexOf(id)
        if (index < 0) return
        if (archiveId != null) closed[archiveId] = index
        unpin(id)
    }

    fun restore(archiveId: String, id: String) {
        val index = closed.remove(archiveId) ?: return
        save(ids.toMutableList().apply { add(index.coerceAtMost(size), id) })
    }

    /** Forgets tabs that are no longer there. */
    fun keep(tabIds: Set<String>) = save(ids.filter(tabIds::contains))

    private fun save(next: List<String>) {
        if (next == ids) return
        ids = next
        preferences.edit { putString(KEY, next.joinToString("\n")) }
    }

    private companion object {
        const val KEY = "pinned"
    }
}
