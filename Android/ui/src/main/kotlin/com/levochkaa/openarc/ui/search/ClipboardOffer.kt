package com.levochkaa.openarc.ui.search

import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.view.textclassifier.TextClassifier

/**
 * What was copied a moment ago, as a row over an empty field. Only the clip's description is read until the person taps
 * the row: Android tells them each time an app reads the clip itself.
 */
internal class ClipboardOffer private constructor(private val clipboard: ClipboardManager, private val copiedAt: Long, val isLink: Boolean) {
    /** The copied text; the system says that it was read. */
    fun read(context: Context): String? {
        usedAt = copiedAt
        val clip = clipboard.primaryClip ?: return null
        return if (clip.itemCount == 0) null else clip.getItemAt(0).coerceToText(context).toString().trim().ifEmpty { null }
    }

    companion object {
        private const val FRESH = 10 * 60_000L

        /** When the clip that was already opened from the row was copied. */
        private var usedAt = -1L

        fun find(context: Context, now: Long = System.currentTimeMillis()): ClipboardOffer? {
            val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return null
            // Null as well while the window has no focus.
            val clip = clipboard.primaryClipDescription ?: return null
            if (!clip.hasMimeType("text/*") || isSecret(clip)) return null
            // 0 says that the time is not known.
            if (clip.timestamp == usedAt || clip.timestamp != 0L && now - clip.timestamp > FRESH) return null
            return ClipboardOffer(clipboard, clip.timestamp, isLink(clip))
        }

        private fun isSecret(clip: ClipDescription) = clip.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true

        private fun isLink(clip: ClipDescription): Boolean =
            clip.hasMimeType(ClipDescription.MIMETYPE_TEXT_URILIST) || Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
                clip.classificationStatus == ClipDescription.CLASSIFICATION_COMPLETE &&
                clip.getConfidenceScore(TextClassifier.TYPE_URL) > 0.7f
    }
}
