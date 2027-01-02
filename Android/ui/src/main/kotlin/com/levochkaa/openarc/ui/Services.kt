package com.levochkaa.openarc.ui

import com.levochkaa.openarc.data.Account
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.ai.AiServices
import com.levochkaa.openarc.data.downloads.Downloads
import com.levochkaa.openarc.data.privacy.Privacy
import com.levochkaa.openarc.data.privacy.SiteChoices
import com.levochkaa.openarc.data.search.SiteSearches
import com.levochkaa.openarc.data.tips.TipJar
import com.levochkaa.openarc.data.updates.AppUpdates
import com.levochkaa.openarc.data.updates.UsageMarks
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.ui.switcher.Favicons
import com.levochkaa.openarc.ui.switcher.Thumbnails

/** What the process shares with every window and screen. The app makes it once; the gallery fills it with made-up parts. */
class Services(
    val settings: Settings,
    val account: Account,
    val engine: BrowserEngine,
    val siteSearches: SiteSearches,
    val ai: AiServices,
    val privacy: Privacy,
    val sites: SiteChoices,
    val downloads: Downloads,
    val updates: AppUpdates,
    val usageMarks: UsageMarks,
    val tips: TipJar,
    val favicons: Favicons,
    val thumbnails: Thumbnails,
)
