package com.levochkaa.openarc.data.privacy

import android.content.Context
import android.util.AtomicFile
import android.util.Log
import com.levochkaa.openarc.engine.ContentBlockingRules.FilterList
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import java.io.File
import java.io.IOException
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request

/** What the last download of a main list left. Times are milliseconds since 1970. */
@Serializable
internal data class ListMetadata(
    val entityTag: String? = null,
    val lastModified: String? = null,
    val checkedAt: Long? = null,
    val downloadedAt: Long? = null,
) {
    /** Due once the authors' period has passed, or when the clock went back. */
    fun isDue(now: Long): Boolean = checkedAt == null || checkedAt > now || now - checkedAt >= PERIOD

    companion object {
        /** Four days, the period the lists ask for. */
        const val PERIOD = 4 * 24 * 60 * 60 * 1000L
    }
}

/** The filter lists on the disk and their downloads. Every call blocks: none belongs on the main thread. */
internal class ListFiles(
    private val context: Context,
    private val client: OkHttpClient,
    private val mainUrl: (MainList) -> String = MainList::url,
    private val extraUrl: (ExtraList) -> String = ExtraList::url,
) {
    private val folder = File(context.noBackupFilesDir, "filter-lists")
    /** Not in the cache, which the system empties: without the list the sites it names would open in ordinary tabs. */
    private val adultFile = File(folder, "extra-${ExtraList.ADULT.key}.txt")

    /** The app's copies change with the app alone. */
    private val appVersion by lazy {
        context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime.toString(36)
    }

    /** The last download of [list], else the app's copy; null when there is neither. */
    fun current(list: MainList): FilterList? {
        val download = File(folder, "${list.fileName}.txt")
        if (download.exists()) return rules(list.fileName, list.kind, download)
        val copy = File(folder, "${list.fileName}-app-$appVersion.txt")
        if (!copy.exists()) {
            removeAppCopies(list)
            try {
                write(copy, context.assets.open(list.asset).use { it.readBytes() })
            } catch (error: IOException) {
                Log.e(TAG, "Filter list ${list.asset} is missing", error)
                return null
            }
        }
        return rules(list.fileName, list.kind, copy)
    }

    fun current(list: ExtraList): FilterList? = file(list).takeIf { it.exists() }?.let { rules("extra-${list.key}", list.kind, it) }

    private fun rules(id: String, kind: Kind, file: File) =
        FilterList(id, kind, file.path, "${file.name} ${file.lastModified()} ${file.length()}")

    fun has(list: ExtraList): Boolean = file(list).exists()

    fun adultHosts(): HostSet? = try {
        if (!adultFile.exists()) {
            folder.mkdirs()
            File(context.cacheDir, "openarc-private-domains.txt").renameTo(adultFile)
        }
        HostSet(HostsFile.hosts(adultFile.readBytes())).takeIf { !it.isEmpty }
    } catch (_: IOException) {
        null
    }

    private fun file(list: ExtraList) = File(folder, "extra-${list.key}.txt")

    /** Throws [IOException] when the server gives no list; the last download stays. */
    fun download(list: ExtraList) {
        val request = Request.Builder().url(extraUrl(list)).build()
        val data = client.newCall(request).execute().use { response ->
            if (response.code != 200) throw IOException("${list.key} answered ${response.code}")
            response.body.bytes()
        }
        write(file(list), list.filters(data) ?: throw IOException("${list.key} is not a list"))
    }

    /** Downloads [list] when it is due or [force] says so; true when there is a new copy. */
    fun update(list: MainList, now: Long, force: Boolean): Boolean {
        val metadata = metadata(list)
        if (!force && !metadata.isDue(now)) return false
        val file = File(folder, "${list.fileName}.txt")
        val request = Request.Builder().url(mainUrl(list))
        if (file.exists()) {
            metadata.entityTag?.let { request.header("If-None-Match", it) }
            metadata.lastModified?.let { request.header("If-Modified-Since", it) }
        }
        return try {
            client.newCall(request.build()).execute().use { response ->
                when (response.code) {
                    200 -> {
                        val data = response.body.bytes()
                        if (!MainList.isList(data)) throw IOException("not a list")
                        write(file, data)
                        save(list, ListMetadata(response.header("ETag"), response.header("Last-Modified"), now, now))
                        removeAppCopies(list)
                        true
                    }
                    304 -> {
                        save(list, metadata.copy(checkedAt = now))
                        false
                    }
                    else -> throw IOException("the server answered ${response.code}")
                }
            }
        } catch (error: IOException) {
            Log.w(TAG, "Filter list ${list.fileName} is not updated: ${error.message}")
            false
        }
    }

    fun metadata(list: MainList): ListMetadata = try {
        json.decodeFromString(File(folder, "${list.fileName}.json").readText())
    } catch (_: IOException) {
        ListMetadata()
    } catch (_: IllegalArgumentException) {
        ListMetadata()
    }

    private fun save(list: MainList, metadata: ListMetadata) =
        write(File(folder, "${list.fileName}.json"), json.encodeToString(metadata).toByteArray())

    private fun removeAppCopies(list: MainList) {
        folder.listFiles { file -> file.name.startsWith("${list.fileName}-app-") }?.forEach(File::delete)
    }

    private fun write(file: File, data: ByteArray) {
        file.parentFile?.mkdirs()
        val target = AtomicFile(file)
        val stream = target.startWrite()
        try {
            stream.write(data)
            target.finishWrite(stream)
        } catch (error: IOException) {
            target.failWrite(stream)
            throw error
        }
    }

    private companion object {
        const val TAG = "OpenArc"
        val json = Json { ignoreUnknownKeys = true }
    }
}
