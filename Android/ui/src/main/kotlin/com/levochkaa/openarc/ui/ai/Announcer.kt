package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.widget.TextView

/** Says a finished answer to a screen reader once. It draws nothing, and is empty the rest of the time. */
@SuppressLint("AppCompatCustomView")
internal class Announcer(context: Context) : TextView(context) {
    private val clear = Runnable { text = "" }

    init {
        // A reader skips views that are hidden or transparent, so only the letters are.
        setTextColor(Color.TRANSPARENT)
        accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
    }

    fun say(words: String) {
        text = words.take(LIMIT)
        removeCallbacks(clear)
        postDelayed(clear, 3000)
    }

    private companion object {
        /** A minute of speech; the rest is there to read. */
        const val LIMIT = 1000
    }
}
