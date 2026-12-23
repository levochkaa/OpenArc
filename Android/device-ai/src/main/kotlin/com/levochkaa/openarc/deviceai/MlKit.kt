package com.levochkaa.openarc.deviceai

import android.content.Context
import com.google.mlkit.common.sdkinternal.MlKitContext

/**
 * Starts ML Kit before its first use. Its own provider would do that at every start of the app, and Chromium's build
 * leaves the provider out of the manifest.
 */
internal fun startMlKit(context: Context) {
    MlKitContext.initializeIfNeeded(context)
}
