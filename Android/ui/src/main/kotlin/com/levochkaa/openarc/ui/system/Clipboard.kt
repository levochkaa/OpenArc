package com.levochkaa.openarc.ui.system

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import com.levochkaa.openarc.ui.Messages
import com.levochkaa.openarc.ui.R

/** Copies for the person and says so where the system does not. */
object Clipboard {
    /**
     * Android 13 and up show what was copied, but a maker may take that out, as Xiaomi does, and no call tells. These
     * makers keep it or show a message of their own; anywhere else two messages are better than none.
     */
    private val announcing = setOf("google", "samsung", "motorola", "sony", "nothing", "fairphone", "hmd global")

    private val isAnnounced: Boolean
        get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && Build.MANUFACTURER.lowercase() in announcing

    fun copyLink(context: Context, url: String, messages: Messages, title: String? = null) {
        copy(context, url, title)
        if (!isAnnounced) messages.toast(context.getString(R.string.oa_copied_url), "link")
    }

    fun copy(context: Context, text: String, label: String? = null) =
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(label, text))
}
