package com.levochkaa.openarc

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

class OpenArcApplication : Application() {
    /** For as long as the process lives. */
    val scope = MainScope()

    lateinit var services: Services
        private set

    override fun onCreate() {
        super.onCreate()
        // An engine's page and helper processes start this class too.
        if (getProcessName() != packageName) return
        val settings = Settings(this)
        val engine = createEngine(this, pageTexts())
        val searches = SiteSearches(settings)
        val secrets = KeystoreSecrets(this)
        val account = AccountStore(
            this, secrets, { ProfileDocument.shared(this) }, searches,
            eraseWebsiteData = { suspendCancellableCoroutine { done -> engine.clearWebsiteData { done.resume(Unit) } } },
        )
        services = Services(
            settings = settings,
            account = account,
            engine = engine,
            siteSearches = searches,
            ai = AiServices(this, settings, scope, GeminiNano(), MlKitTranslation(), secrets),
            privacy = Privacy(this, settings, engine, scope),
            sites = SiteChoices(settings, engine, scope),
            downloads = Downloads(this, engine.downloads, scope),
            favicons = Favicons(this),
            thumbnails = Thumbnails(this),
        )
        services.privacy.start()
        services.sites.start()
        Appearance.start(settings, scope)
        scope.launch { settings.alwaysSystemPlayer.flow.collect { engine.setElementFullscreenAllowed(!it) } }
        ProcessGlue(this, account).start()
    }

    private fun pageTexts() = PageTexts(
        normalPage = getString(R.string.view_normal_page),
        openInAnotherApp = getString(R.string.open_this_page_in_another_app),
        openInApp = { getString(R.string.open_this_page_in_arg, it) },
    )
}
