package com.levochkaa.openarc.browser

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Takes web links from other apps and shows nothing itself. The browser's window has a task of its own, which a window
 * over another app must not be in, so the link is sorted before either opens.
 */
class LinkEntryActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // What the sender says of itself goes first in `referrer`; the system's own word is under it.
        intent.removeExtra(Intent.EXTRA_REFERRER)
        intent.removeExtra(Intent.EXTRA_REFERRER_NAME)
        LinkRequest.from(intent, referrer)?.let { startActivity(it.intent(this)) }
        finish()
    }
}
