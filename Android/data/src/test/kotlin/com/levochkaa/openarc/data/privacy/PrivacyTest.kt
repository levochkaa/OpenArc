package com.levochkaa.openarc.data.privacy

import android.app.Activity
import android.content.Context
import android.os.Looper
import androidx.core.content.edit
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.engine.AdaptiveDarkMode
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import com.levochkaa.openarc.engine.EngineCapability
import com.levochkaa.openarc.engine.EngineDownloads
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PagePermission
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class PrivacyTest {
    private val server = MockWebServer()
    private val main = MainScope()
    private val engine = RecordingEngine()
    private val settings = Settings(ApplicationProvider.getApplicationContext<Context>())
    private var answer = { _: String -> MockResponse.Builder().code(500).build() }
    private var now = ListFilesTest.NOW

    @Before
    fun start() {
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest) = answer(request.url.encodedPath.drop(1))
        }
        server.start()
        // The one extra list that is on from the start has a test of its own.
        settings.preferences.edit { putBoolean(ExtraList.ANNOYANCES.settingKey, false) }
    }

    @After
    fun stop() {
        main.cancel()
        server.close()
    }

    private fun privacy(languages: List<String> = listOf("en-US")) =
        Privacy(settings, engine, main, ListFilesTest.files(server), { languages }, { now })

    private fun waitUntil(what: String, condition: () -> Boolean) {
        val end = System.nanoTime() + 20_000_000_000
        while (true) {
            shadowOf(Looper.getMainLooper()).idle()
            if (condition()) return
            if (System.nanoTime() > end) fail("Timed out: $what")
            Thread.sleep(5)
        }
    }

    private val ids get() = engine.rules?.lists?.map { it.id }

    @Test
    fun `everything is blocked from the first launch with the app's own lists`() {
        val privacy = privacy()
        assertEquals(MAIN_KINDS, privacy.state.value.blocked)
        privacy.start()
        waitUntil("the lists") { ids == listOf("ads", "trackers", "cookieBanners") }
        assertNull(privacy.state.value.updatedAt)
        assertTrue(engine.isHttpsOnly == true && engine.blocksPopups == true && engine.isDeviceHidden == false)
        assertEquals(0, server.requestCount)
    }

    @Test
    fun `hiding the device reaches the engine at once and at the next launch`() {
        privacy().start()
        settings.hidesDevice.value = true
        waitUntil("the switch") { engine.isDeviceHidden == true }
        assertTrue(Settings(ApplicationProvider.getApplicationContext<Context>()).hidesDevice.value)
    }

    @Test
    fun `the list against popups on pages is on until the person turns it off`() {
        settings.preferences.edit { remove(ExtraList.ANNOYANCES.settingKey) }
        val privacy = privacy()
        assertEquals(setOf(ExtraList.ANNOYANCES), privacy.state.value.extras)
        privacy.setExtra(ExtraList.ANNOYANCES, false)
        assertTrue(privacy().state.value.extras.isEmpty())
    }

    @Test
    fun `a switch and a site's exception reach the engine and the next launch`() {
        val privacy = privacy()
        privacy.start()
        privacy.setBlocks(Kind.COOKIE_BANNERS, false)
        privacy.setBlocks(Kind.ADS, false, "https://www.news.example/story")
        waitUntil("the rules") { ids == listOf("ads", "trackers") && engine.rules?.allowedSitesByKind?.isNotEmpty() == true }
        assertEquals(mapOf(Kind.ADS to setOf("news.example")), engine.rules?.allowedSitesByKind)
        assertFalse(privacy.blocks(Kind.ADS, "https://m.news.example/"))
        assertTrue(privacy.blocks(Kind.TRACKERS, "https://news.example/"))
        assertFalse(privacy.blocks(Kind.COOKIE_BANNERS, "https://other.example/"))

        val next = privacy()
        assertEquals(setOf(Kind.ADS, Kind.TRACKERS), next.state.value.blocked)
        assertEquals(mapOf("news.example" to setOf(Kind.ADS)), next.state.value.exceptions)
        next.removeException("news.example")
        assertTrue(next.blocks(Kind.ADS, "https://news.example/"))
        assertTrue(next.state.value.exceptions.isEmpty())
    }

    @Test
    fun `a site lets popups and widgets through by itself`() {
        val privacy = privacy()
        privacy.setExtra(ExtraList.ANNOYANCES, true)
        val page = "https://www.shop.example/a"
        assertTrue(privacy.blocks(Kind.ANNOYANCES, page))
        privacy.setBlocks(Kind.ANNOYANCES, false, page)
        assertFalse(privacy.blocks(Kind.ANNOYANCES, page))
        assertTrue(privacy.blocks(Kind.ADS, page) && privacy.blocks(Kind.ANNOYANCES, "https://other.example/"))
        assertEquals(mapOf("shop.example" to setOf(Kind.ANNOYANCES)), privacy().state.value.exceptions)
        privacy.setBlocks(Kind.ADS, false, "https://news.example/")
        assertTrue(privacy.blocks(Kind.ANNOYANCES, "https://news.example/"))
        privacy.setBlocks(Kind.ANNOYANCES, true, page)
        assertTrue(privacy.blocks(Kind.ANNOYANCES, page))
        privacy.setExtra(ExtraList.ANNOYANCES, false)
        assertFalse(privacy.blocks(Kind.ANNOYANCES, page))
    }

    @Test
    fun `a site opens windows by itself`() {
        val privacy = privacy()
        privacy.start()
        val page = "https://www.shop.example/a"
        waitUntil("the switch") { engine.popupSites == emptySet<String>() }
        assertTrue(privacy.blocks(Kind.POPUPS, page))
        privacy.setBlocks(Kind.POPUPS, false, page)
        waitUntil("the site") { engine.popupSites == setOf("shop.example") && engine.blocksPopups == true }
        assertFalse(privacy.blocks(Kind.POPUPS, page))
        assertTrue(privacy.blocks(Kind.POPUPS, "https://other.example/") && privacy.blocks(Kind.ADS, page))
        privacy.removeException("shop.example")
        waitUntil("no site") { engine.popupSites == emptySet<String>() }
        privacy.setBlocks(Kind.POPUPS, false)
        waitUntil("the switch off") { engine.blocksPopups == false }
        assertFalse(privacy.blocks(Kind.POPUPS, page))
    }

    @Test
    fun `an extra list downloads when it is turned on and goes at once when turned off`() {
        answer = { MockResponse.Builder().body("! list\n" + "||x.example^\n".repeat(200)).build() }
        val privacy = privacy()
        privacy.start()
        privacy.setExtra(ExtraList.TRACKING, true)
        assertEquals(setOf(ExtraList.TRACKING), privacy.state.value.loading)
        assertFalse(privacy.state.value.canUpdate)
        waitUntil("the extra list") { "extra-tracking" in ids.orEmpty() && !privacy.state.value.isUpdating }
        assertEquals(Kind.TRACKERS, engine.rules?.lists?.last()?.kind)
        privacy.setExtra(ExtraList.TRACKING, false)
        waitUntil("the list to go") { "extra-tracking" !in ids.orEmpty() }
    }

    @Test
    fun `an extra list is renewed at a launch a day later`() {
        answer = { MockResponse.Builder().body("! list\n" + "||x.example^\n".repeat(200)).build() }
        privacy().apply { start(); setExtra(ExtraList.DNS, true) }.also { waitUntil("the list") { !it.state.value.isUpdating } }
        now += 60 * 60 * 1000
        privacy().apply { start() }.also { waitUntil("the saved list") { !it.state.value.isUpdating && "extra-dns" in ids.orEmpty() } }
        assertEquals(1, server.requestCount)
        now += 24 * 60 * 60 * 1000
        privacy().apply { start() }.also { waitUntil("the new list") { !it.state.value.isUpdating && server.requestCount == 2 } }
    }

    @Test
    fun `a failed download says so until the switch turns again`() {
        val privacy = privacy()
        privacy.start()
        privacy.setExtra(ExtraList.SCAMS, true)
        waitUntil("the failure") { privacy.state.value.failed == setOf(ExtraList.SCAMS) }
        assertTrue(ExtraList.SCAMS in privacy.state.value.extras)
        privacy.setExtra(ExtraList.SCAMS, false)
        assertTrue(privacy.state.value.failed.isEmpty())
    }

    @Test
    fun `updating now downloads the lists in use`() {
        answer = { MockResponse.Builder().body(ListFilesTest.LIST).build() }
        val privacy = privacy(listOf("ru-RU"))
        privacy.start()
        privacy.setBlocks(Kind.TRACKERS, false)
        privacy.updateNow()
        waitUntil("the date") { privacy.state.value.updatedAt == now && !privacy.state.value.isUpdating }
        assertEquals(listOf("ads", "ads-ruadlist", "cookieBanners"), ids)
        assertEquals(3, server.requestCount)
    }

    private fun launched(privacy: Privacy) {
        val waiting = CoroutineScope(Dispatchers.Main).launch { privacy.awaitPrivateSites() }
        waitUntil("the sites") { waiting.isCompleted }
    }

    @Test
    fun `a launch waits for the adult sites it has`() {
        answer = { MockResponse.Builder().body(ListFilesTest.HOSTS).build() }
        launched(privacy().apply { start() })
        privacy().run {
            start()
            setExtra(ExtraList.ADULT, true)
            waitUntil("the hosts") { opensPrivately("https://bet.example/") && !state.value.isUpdating }
        }
        val relaunched = privacy().apply { start() }
        launched(relaunched)
        assertTrue(relaunched.opensPrivately("https://bet.example/"))
    }

    @Test
    fun `adult sites open privately only while their switch is on`() {
        answer = { MockResponse.Builder().body(ListFilesTest.HOSTS).build() }
        val privacy = privacy()
        privacy.start()
        assertFalse(privacy.opensPrivately("https://bet.example/"))
        privacy.setExtra(ExtraList.ADULT, true)
        waitUntil("the hosts") { privacy.opensPrivately("https://www.bet.example/page") }
        assertTrue(engine.isPrivateSite("https://bet.example/"))
        assertFalse(privacy.opensPrivately("https://example.com/?bet.example"))
        waitUntil("the end") { !privacy.state.value.isUpdating }
        assertTrue("it blocks nothing", ids.orEmpty().none { it.startsWith("extra") })
        privacy.setExtra(ExtraList.ADULT, false)
        assertFalse(privacy.opensPrivately("https://bet.example/"))
    }

    @Test
    fun `a value of another version falls back to blocking`() {
        settings.preferences.edit { putString("browser.settings.contentBlocking", "not json") }
        assertEquals(MAIN_KINDS, privacy().state.value.blocked)
    }

    @Test
    fun `a site's own dark mode and bar`() {
        val sites = SiteChoices(settings, engine, main)
        sites.start()
        val page = "https://www.news.example/story"
        assertFalse(sites.isDarkModeOn(page))
        sites.setDarkMode(true, page)
        assertTrue("on for one site turns it on for all", sites.darkMode.value)
        sites.setDarkMode(false, page)
        assertTrue(sites.isDarkModeOn("https://other.example/"))
        waitUntil("the engine") { engine.darkMode == AdaptiveDarkMode(true, setOf("news.example")) }

        assertTrue(sites.collapsesBar(page))
        sites.setCollapsesBar(false, page)
        assertFalse(SiteChoices(Settings(ApplicationProvider.getApplicationContext<Context>()), engine, main).collapsesBar("https://news.example/"))
    }

    private companion object {
        val MAIN_KINDS = setOf(Kind.ADS, Kind.TRACKERS, Kind.COOKIE_BANNERS)
    }
}

private class RecordingEngine : BrowserEngine {
    var rules: ContentBlockingRules? = null
    var darkMode: AdaptiveDarkMode? = null
    var isHttpsOnly: Boolean? = null
    var isDeviceHidden: Boolean? = null
    var blocksPopups: Boolean? = null
    var popupSites: Set<String>? = null
    var isPrivateSite: (String) -> Boolean = { false }

    override val capabilities = emptySet<EngineCapability>()
    override val versionName = ""
    override val downloads: EngineDownloads get() = throw UnsupportedOperationException()
    override val extensions: EngineExtensions? = null

    override fun createPageEngine(activity: Activity): PageEngine = throw UnsupportedOperationException()

    override fun setContentBlocking(rules: ContentBlockingRules) {
        this.rules = rules
    }

    override fun setAdaptiveDarkMode(settings: AdaptiveDarkMode) {
        darkMode = settings
    }


    override fun setHttpsOnly(isOn: Boolean) {
        isHttpsOnly = isOn
    }

    override fun setDeviceHidden(isHidden: Boolean) {
        isDeviceHidden = isHidden
    }

    override fun setPopupsBlocked(isOn: Boolean, allowedSites: Set<String>) {
        blocksPopups = isOn
        popupSites = allowedSites
    }

    override fun setPrivateSites(matches: (url: String) -> Boolean) {
        isPrivateSite = matches
    }

    override fun clearWebsiteData(completion: () -> Unit) = completion()

    override fun permissions(origin: String) = emptyMap<PagePermission, Boolean>()

    override fun setPermission(origin: String, permission: PagePermission, allowed: Boolean?) = Unit
}
