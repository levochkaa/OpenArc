package com.levochkaa.openarc.data.profile

import android.net.Uri
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.files.OpenedFiles
import java.util.UUID

/** Which addresses a tab may have. Sync can bring any string. */
internal object TabAddress {
    private val webSchemes = setOf("http", "https")

    fun isWeb(url: String): Boolean {
        val uri = Uri.parse(url)
        return uri.scheme?.lowercase() in webSchemes && !uri.host.isNullOrEmpty()
    }

    /** An address the engine may load: the web, a blank page, a page of an installed extension or a file opened here. */
    fun isLoadable(url: String): Boolean =
        isWeb(url) || url.equals(Tab.BLANK_URL, ignoreCase = true) || isExtension(url) || OpenedFiles.isFile(url)

    fun isExtension(url: String): Boolean {
        val uri = Uri.parse(url)
        return uri.scheme == "chrome-extension" && !uri.host.isNullOrEmpty()
    }

    /** Chrome's own page of extensions, whose place Settings take here. */
    fun isExtensionSettings(url: String): Boolean = Uri.parse(url).let { it.scheme == "chrome" && it.host == "extensions" }

    /** The extension [isExtensionSettings] shows; null when it lists them all. */
    fun shownExtension(url: String): String? = Uri.parse(url).getQueryParameter("id")

    fun isChat(url: String): Boolean = chatId(url) != null

    fun chatId(url: String): String? = url.removePrefix(Tab.CHAT_PREFIX).takeIf { it != url && isUuid(it) }

    /** Whether other devices can open it, so the synced tab list takes it. */
    fun isShared(url: String): Boolean = !isChat(url) && !isExtension(url) && !OpenedFiles.isFile(url)

    private fun isUuid(text: String): Boolean =
        text.length == 36 && runCatching { UUID.fromString(text) }.isSuccess
}
