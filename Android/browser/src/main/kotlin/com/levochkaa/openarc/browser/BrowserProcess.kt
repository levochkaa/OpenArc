package com.levochkaa.openarc.browser

import android.app.Application
import android.content.ComponentCallbacks2
import android.content.res.Configuration
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.account.AccountStore
import com.levochkaa.openarc.data.ai.AiServices
import com.levochkaa.openarc.data.ai.KeystoreSecrets
import com.levochkaa.openarc.data.downloads.Downloads
import com.levochkaa.openarc.data.privacy.Privacy
import com.levochkaa.openarc.data.privacy.SiteChoices
import com.levochkaa.openarc.data.profile.ProfileDocument
import com.levochkaa.openarc.data.search.SiteSearches
import com.levochkaa.openarc.data.sync.ProcessGlue
import com.levochkaa.openarc.data.updates.AppUpdates
import com.levochkaa.openarc.data.updates.UsageMarks
import com.levochkaa.openarc.deviceai.GeminiNano
import com.levochkaa.openarc.deviceai.MlKitTranslation
import com.levochkaa.openarc.engine.AppLinks
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.page.PageTexts
import com.levochkaa.openarc.playbilling.PlayTipJar
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.settings.AppIcons
import com.levochkaa.openarc.ui.settings.Appearance
import com.levochkaa.openarc.ui.switcher.Favicons
import com.levochkaa.openarc.ui.switcher.Thumbnails
import kotlin.coroutines.resume
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine

/**
 * What lives as long as the app's process: the engine, the profile and everything the windows share. An app creates one
 * in its [Application] and brings the engine.
 */
class BrowserProcess(app: Application, createEngine: (PageTexts) -> BrowserEngine) {
    val scope = MainScope()
    val services: Services

    init {
        val settings = Settings(app)
        val engine = createEngine(app.pageTexts())
        val searches = SiteSearches(settings)
        val secrets = KeystoreSecrets(app)
        val favicons = Favicons(app)
        val thumbnails = Thumbnails(app)
        val account = AccountStore(
            app, secrets, { ProfileDocument.shared(app) }, searches,
            eraseWebsiteData = {
                favicons.clear()
                thumbnails.clear()
                suspendCancellableCoroutine { done -> engine.clearWebsiteData { done.resume(Unit) } }
            },
        )
        val tips = PlayTipJar(app, scope)
        services = Services(
            settings = settings,
            account = account,
            engine = engine,
            siteSearches = searches,
            ai = AiServices(app, settings, scope, GeminiNano(app), MlKitTranslation(app), secrets),
            privacy = Privacy(app, settings, engine, scope),
            sites = SiteChoices(settings, engine, scope),
            downloads = Downloads(app, engine.downloads, scope),
            updates = AppUpdates(app, settings, scope),
            usageMarks = UsageMarks(app, settings, scope),
            tips = tips,
            favicons = favicons,
            thumbnails = thumbnails,
        )
        engine.setSiteOpener(SiteWindows(app)::open)
        services.privacy.start()
        services.sites.start()
        services.updates.start()
        tips.start()
        Appearance.start(settings, scope)
        scope.launch { settings.appLinks.flow.collect { engine.setAppLinks(AppLinks.of(it)) } }
        scope.launch { settings.smoothScrolling.flow.collect(engine::setSmoothScrolling) }
        ProcessGlue(app, account).start()
        WindowsAway(app) {
            thumbnails.trimMemory(isAlmostOut = false)
            AppIcons(app).applyChosen()
        }.start()
        app.registerComponentCallbacks(object : ComponentCallbacks2 {
            override fun onTrimMemory(level: Int) {
                if (level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND) thumbnails.trimMemory(isAlmostOut = true)
            }

            override fun onConfigurationChanged(newConfig: Configuration) = Unit

            @Deprecated("Deprecated in Java")
            override fun onLowMemory() = Unit
        })
    }

    private fun Application.pageTexts() = PageTexts(
        normalPage = { getString(R.string.oa_view_normal_page) },
        openInAnotherApp = { getString(R.string.oa_open_this_page_in_another_app) },
        openInApp = { getString(R.string.oa_open_this_page_in_arg, it) },
    )
}
