package com.levochkaa.openarc.ui

import com.levochkaa.openarc.data.Account
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.ai.AiServices
import com.levochkaa.openarc.data.search.SiteSearches
import com.levochkaa.openarc.engine.BrowserEngine

/** What the process shares with every window and screen. The app makes it once; the gallery fills it with made-up parts. */
class Services(
    val settings: Settings,
    val account: Account,
    val engine: BrowserEngine,
    val siteSearches: SiteSearches,
    val ai: AiServices,
)
