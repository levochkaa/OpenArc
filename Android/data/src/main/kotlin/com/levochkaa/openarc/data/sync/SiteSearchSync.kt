package com.levochkaa.openarc.data.sync

import android.content.SharedPreferences
import androidx.core.content.edit
import com.levochkaa.openarc.data.account.ServerClient
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.openarc_core.CoreAuthSession
import uniffi.openarc_core.CoreSiteSearch
import uniffi.openarc_core.coreSiteSearchApply
import uniffi.openarc_core.coreSiteSearchChanges
import uniffi.openarc_core.coreSiteSearchCustom
import uniffi.openarc_core.coreSiteSearchesRead
import uniffi.openarc_core.coreSiteSearchesWrite

/** The person's own site searches, read and written on the main thread. */
interface SiteSearchStorage {
    fun read(): List<CoreSiteSearch>

    fun write(sites: List<CoreSiteSearch>)
}

/** Keeps the custom site searches in step with the account, beside the main sync. */
class SiteSearchSync(private val storage: SiteSearchStorage, private val preferences: SharedPreferences) {
    suspend fun run(client: ServerClient, session: CoreAuthSession, isCurrent: () -> Boolean) {
        val owner = "${client.baseUrl}/${session.userId}"
        val sent = coreSiteSearchCustom(withContext(Dispatchers.Main) { listOf(owner) })
        val remote = try {
            client.syncSites(coreSiteSearchChanges(saved(REMOTE + owner), sent), session)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            return
        }
        // Checked on the store's thread, as every answer is.
        if (!isCurrent()) return
        withContext(Dispatchers.Main) {
            if (preferences.getString(OWNER, null) != owner) return@withContext
            val latest = storage.read()
            val updated = coreSiteSearchApply(sent, latest, remote)
            if (updated != latest) storage.write(updated)
            save(REMOTE + owner, remote)
        }
    }

    /** This account's list. Another account's is put away under its own name first. */
    private fun listOf(owner: String): List<CoreSiteSearch> {
        val current = storage.read()
        val last = preferences.getString(OWNER, null)
        if (last == owner) return current
        preferences.edit { putString(OWNER, owner) }
        if (last == null) return current
        val custom = coreSiteSearchCustom(current)
        save(LOCAL + last, custom)
        return coreSiteSearchApply(custom, current, saved(LOCAL + owner)).also(storage::write)
    }

    private fun saved(key: String): List<CoreSiteSearch> =
        preferences.getString(key, null)?.let { coreSiteSearchesRead(it.encodeToByteArray()) }.orEmpty()

    private fun save(key: String, sites: List<CoreSiteSearch>) =
        preferences.edit { putString(key, coreSiteSearchesWrite(sites).decodeToString()) }

    private companion object {
        const val OWNER = "BrowserSiteSearch.sync"
        const val LOCAL = "BrowserSiteSearch.sync.local."
        const val REMOTE = "BrowserSiteSearch.sync.remote."
    }
}
