package com.levochkaa.openarc.browser

import android.app.Application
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
import com.levochkaa.openarc.deviceai.GeminiNano
import com.levochkaa.openarc.deviceai.MlKitTranslation
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.page.PageTexts
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Services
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
        val account = AccountStore(
            app, secrets, { ProfileDocument.shared(app) }, searches,
            eraseWebsiteData = { suspendCancellableCoroutine { done -> engine.clearWebsiteData { done.resume(Unit) } } },
        )
        services = Services(
            settings = settings,
            account = account,
            engine = engine,
            siteSearches = searches,
            ai = AiServices(app, settings, scope, GeminiNano(), MlKitTranslation(), secrets),
            privacy = Privacy(app, settings, engine, scope),
            sites = SiteChoices(settings, engine, scope),
            downloads = Downloads(app, engine.downloads, scope),
            favicons = Favicons(app),
            thumbnails = Thumbnails(app),
        )
        services.privacy.start()
        services.sites.start()
        Appearance.start(settings, scope)
        scope.launch { settings.alwaysSystemPlayer.flow.collect { engine.setElementFullscreenAllowed(!it) } }
        scope.launch { settings.opensAppLinksInApps.flow.collect(engine::setAppLinksAllowed) }
        ProcessGlue(app, account).start()
    }

    private fun Application.pageTexts() = PageTexts(
        normalPage = getString(R.string.oa_view_normal_page),
        openInAnotherApp = getString(R.string.oa_open_this_page_in_another_app),
        openInApp = { getString(R.string.oa_open_this_page_in_arg, it) },
    )
}
