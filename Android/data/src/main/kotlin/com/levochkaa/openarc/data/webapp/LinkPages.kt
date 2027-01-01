package com.levochkaa.openarc.data.webapp

import com.levochkaa.openarc.engine.PageEngine

/** The pages of the window another app opens over itself for a link, and over the first the ones it opened, such as a sign-in. */
class LinkPages(engine: PageEngine) : SitePages(engine) {
    fun open(url: String) = start(url)
}
