package com.levochkaa.openarc.core

import uniffi.openarc_core.CoreContentBlocker
import uniffi.openarc_core.coreRequestBlocker

/** The core's blocker for an engine that calls C: it asks about each request on its own threads, past Java. */
object RequestFilter {
    /** What [address] answers from. */
    val blocker: CoreContentBlocker = coreRequestBlocker()

    /**
     * The C function `bool (void* context, const char* url, const char* sourceUrl, const char* documentUrl, int64_t
     * resourceType)`, with Chromium's numbers for the resource.
     */
    @JvmStatic
    external fun address(): Long
}
