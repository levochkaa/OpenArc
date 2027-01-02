package com.levochkaa.openarc.engine.page

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import com.levochkaa.openarc.engine.AppLinks
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowApplicationPackageManager

/** Robolectric takes a sleeping app for a disabled one; the system shows it to who asks for such apps. */
@Implements(className = "android.app.ApplicationPackageManager")
class SleepingApps : ShadowApplicationPackageManager() {
    private fun all(flags: Int) =
        if (flags and PackageManager.MATCH_DISABLED_UNTIL_USED_COMPONENTS == 0) flags else flags or PackageManager.MATCH_DISABLED_COMPONENTS

    @Implementation
    override fun queryIntentActivities(intent: Intent, flags: Int): MutableList<ResolveInfo> = super.queryIntentActivities(intent, all(flags))

    @Implementation
    override fun resolveActivity(intent: Intent, flags: Int): ResolveInfo? = super.resolveActivity(intent, all(flags))
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36])
class OtherAppsTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val texts = PageTexts({ "Normal" }, { "Another app?" }, { "Open in $it?" })
    private val apps = OtherApps(activity, texts)
    private val dialogs = mutableListOf<PageDialog>()
    private val loaded = mutableListOf<String>()
    private val left = mutableListOf<String>()
    private var selectedId = "a"
    private var choice = AppLinks.OPEN_APP
    private val offers = mutableListOf<Pair<String, () -> Unit>>()

    private val questions = PageQuestions(activity, texts, object : PageQuestions.Owner {
        override val listener = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(PageEngine.Listener::class.java)) { _, method, args ->
            if (method.name == "onDialog") dialogs += args[0] as PageDialog
            @Suppress("UNCHECKED_CAST")
            if (method.name == "onAppLink") offers += args[1] as String to args[2] as () -> Unit
            null
        } as PageEngine.Listener
        override val appLinks get() = choice
        override fun isSelected(pageId: String) = pageId == selectedId
        override fun follow(id: String, url: String) {
            loaded += url
        }
        override fun onNoPageFollows(id: String) {
            left += id
        }
    })

    @Before
    fun failUnknownIntents() = shadowOf(activity.application).checkActivities(true)

    private fun install(name: String, scheme: String, host: String? = null) {
        val component = ComponentName("app.$name", "app.$name.Main")
        val packages = shadowOf(activity.packageManager)
        packages.addOrUpdateActivity(ActivityInfo().apply {
            packageName = component.packageName
            this.name = component.className
            nonLocalizedLabel = name
            exported = true
            applicationInfo = ApplicationInfo().apply { packageName = component.packageName }
        })
        packages.addIntentFilterForActivity(component, IntentFilter(Intent.ACTION_VIEW).apply {
            addCategory(Intent.CATEGORY_DEFAULT)
            addCategory(Intent.CATEGORY_BROWSABLE)
            addDataScheme(scheme)
            host?.let { addDataAuthority(it, null) }
        })
    }

    private val started: Intent? get() = shadowOf(activity).nextStartedActivity

    @Test
    fun `only a tap that leaves the site may leave the browser`() {
        val page = "https://a.com/x"
        assertTrue(OtherApps.mayLeave("https://b.com/", page, isUserAction = true, isMainFrame = true))
        assertTrue(OtherApps.mayLeave("https://b.com/", null, isUserAction = true, isMainFrame = true))
        assertFalse(OtherApps.mayLeave("https://A.com/y", page, isUserAction = true, isMainFrame = true))
        assertFalse(OtherApps.mayLeave("https://b.com/", page, isUserAction = false, isMainFrame = true))
        assertFalse(OtherApps.mayLeave("https://b.com/", page, isUserAction = true, isMainFrame = false))
        assertFalse(OtherApps.mayLeave("http://b.com/", page, isUserAction = true, isMainFrame = true))
    }

    @Test
    fun `a page cannot reach private parts of apps, files or the browser itself`() {
        install("maps", "geo")
        val url = "intent:1,2#Intent;scheme=geo;component=app.maps/.Secret;category=android.intent.category.LAUNCHER;" +
            "launchFlags=0x3;SEL;action=x;end"
        assertTrue(apps.open(url))
        val intent = checkNotNull(started)
        assertNull(intent.component)
        assertNull(intent.selector)
        assertEquals(setOf(Intent.CATEGORY_BROWSABLE), intent.categories)
        assertEquals(Intent.FLAG_ACTIVITY_NEW_TASK, intent.flags)
        assertFalse(apps.open("intent:///etc/hosts#Intent;scheme=file;end"))
        assertFalse(apps.open("intent://x#Intent;scheme=content;end"))
        assertFalse(apps.open("intent://x#Intent;scheme=geo;package=${activity.packageName};end"))
        assertNull(started)
    }

    @Test
    fun `an app is named and asked about, a tapped call is not`() {
        install("Dialer", "tel")
        install("Maps", "geo")
        questions.openInOtherApp("a", null, "geo:1,2", isUserAction = true)
        assertEquals("Open in Maps?", dialogs.single().message)
        assertNull(started)
        questions.answer(dialogs.single().id, PageDialogResponse.Accept())
        assertEquals("geo:1,2", started?.dataString)
        questions.openInOtherApp("a", null, "tel:1", isUserAction = true)
        assertEquals("tel:1", started?.dataString)
        questions.openInOtherApp("a", null, "tel:1", isUserAction = false)
        assertEquals("Open in Dialer?", dialogs.last().message)
        assertEquals(2, dialogs.size)
    }

    @Test
    fun `a link opens its app without a question only when links open in apps`() {
        install("Tube", "vnd.tube")
        fun opens(id: String = "a") = questions.openInOtherApp(id, null, "vnd.tube:1", isUserAction = true, isByPerson = true)
        assertTrue(opens())
        assertEquals("vnd.tube:1", started?.dataString)
        assertFalse("a tab in the background", opens("b"))
        assertTrue(dialogs.isEmpty())
        assertFalse(questions.openInOtherApp("a", null, "gone:1", isUserAction = true, isByPerson = true))
        assertTrue("no app takes it, so there is nothing to ask", dialogs.isEmpty())
        for (other in listOf(AppLinks.ASK, AppLinks.STAY)) {
            choice = other
            assertFalse(opens())
            questions.answer(dialogs.last().id, PageDialogResponse.Cancel)
        }
        assertEquals(2, dialogs.size)
        assertNull(started)
    }

    @Test
    fun `a page counts as left only once an app has its address`() {
        install("Chat", "tg")
        install("Dialer", "tel")
        // What t.me does by itself as soon as it has loaded.
        assertFalse("still asking", questions.openInOtherApp("a", null, "tg:resolve?domain=a", isUserAction = false))
        assertTrue(left.isEmpty())
        questions.answer(dialogs.single().id, PageDialogResponse.Accept())
        assertEquals("tg:resolve?domain=a", started?.dataString)
        assertEquals(listOf("a"), left)
        assertTrue(questions.openInOtherApp("a", null, "tel:1", isUserAction = true))
        assertEquals(listOf("a", "a"), left)
    }

    @Test
    fun `a refused address leaves no page behind, one with a page of its own does`() {
        install("Chat", "tg")
        questions.openInOtherApp("a", null, "tg:a", isUserAction = true)
        questions.answer(dialogs.single().id, PageDialogResponse.Cancel)
        assertEquals(1, left.size)
        assertFalse(questions.openInOtherApp("a", null, "intent://x#Intent;scheme=file;end", isUserAction = true))
        assertEquals(2, left.size)
        selectedId = "b"
        assertFalse(questions.openInOtherApp("a", null, "tg:a", isUserAction = false))
        assertEquals("nobody sees the question", 3, left.size)
        val url = "intent://x#Intent;scheme=game;S.browser_fallback_url=https%3A%2F%2Fg.com%2F;end"
        assertFalse(questions.openInOtherApp("a", null, url, isUserAction = true))
        assertEquals(listOf("https://g.com/"), loaded)
        assertEquals(3, left.size)
        selectedId = "a"
        val alert = questions.ask("a", PageDialog.Kind.Alert, "", "Hello") {}
        questions.answer(checkNotNull(alert), PageDialogResponse.Accept())
        assertEquals("an alert leads nowhere", 3, left.size)
    }

    @Test
    fun `two in a row ask once and the second stands in for the first`() {
        install("Store", "market")
        questions.openInOtherApp("a", null, "game://1", isUserAction = true)
        questions.cancel("a", keepsOpenApp = true)
        questions.openInOtherApp("a", null, "market://details?id=game", isUserAction = false)
        assertEquals("Another app?", dialogs.single().message)
        questions.answer(dialogs.single().id, PageDialogResponse.Accept())
        assertEquals("market://details?id=game", started?.dataString)
    }

    @Test
    fun `an address without its app goes to the page it brings`() {
        questions.openInOtherApp("a", null, "intent://x#Intent;scheme=game;package=app.game;S.browser_fallback_url=https%3A%2F%2Fg.com%2F;end", true)
        questions.openInOtherApp("a", null, "intent://b.com/x#Intent;scheme=https;end", true)
        questions.openInOtherApp("a", null, "intent://x#Intent;scheme=game;S.browser_fallback_url=javascript%3A1;end", true)
        assertEquals(listOf("https://g.com/", "https://b.com/x"), loaded)
        assertEquals(1, dialogs.size)
    }

    @Test
    fun `a tab in the background never asks`() {
        install("Maps", "geo")
        selectedId = "b"
        questions.openInOtherApp("a", null, "geo:1,2", isUserAction = true)
        assertFalse(questions.openLinkInApp("a", null, "https://b.com/", isUserAction = true, isMainFrame = true))
        assertTrue(dialogs.isEmpty())
        assertNull(started)
    }

    @Test
    @Config(sdk = [29])
    fun `a site's app takes its links, a browser does not`() {
        install("Browser", "https")
        assertFalse(questions.openLinkInApp("a", "https://a.com/", "https://b.com/", isUserAction = true, isMainFrame = true))
        assertNull(started)
        install("Tube", "https", "tube.com")
        shadowOf(activity.packageManager).setShouldShowActivityChooser(false)
        choice = AppLinks.STAY
        assertFalse(questions.openLinkInApp("a", "https://a.com/", "https://tube.com/1", isUserAction = true, isMainFrame = true))
    }

    @Test
    @Config(sdk = [36])
    fun `the system is told to leave browsers and choosers out`() {
        install("Tube", "https", "tube.com")
        assertTrue(questions.openLinkInApp("a", "https://a.com/", "https://tube.com/1", isUserAction = true, isMainFrame = true))
        val expected = Intent.FLAG_ACTIVITY_REQUIRE_NON_BROWSER or Intent.FLAG_ACTIVITY_REQUIRE_DEFAULT or Intent.FLAG_ACTIVITY_NEW_TASK
        assertEquals(expected, checkNotNull(started).flags)
    }

    @Test
    fun `an app passed over for the browser does not get the link back`() {
        install("Tube", "https", "tube.com")
        install("Maps", "https", "maps.com")
        shadowOf(activity.packageManager).setShouldShowActivityChooser(false)
        fun follows(url: String, sent: String) = questions.openLinkInApp("a", null, url, isUserAction = true, isMainFrame = true, sent)
        assertFalse(follows("https://tube.com/2", sent = "https://tube.com/1"))
        assertNull(started)
        assertTrue(follows("https://tube.com/2", sent = "https://short.com/1"))
        assertTrue(follows("https://tube.com/2", sent = "https://maps.com/1"))
    }

    @Test
    fun `asked each time, the site opens and its app is offered by name`() {
        choice = AppLinks.ASK
        install("Browser", "https")
        fun follows(url: String, isUserAction: Boolean = true) =
            questions.openLinkInApp("a", "https://a.com/", url, isUserAction, isMainFrame = true)
        assertFalse(follows("https://b.com/"))
        assertTrue("a browser is no site's app", offers.isEmpty())
        install("Tube", "https", "tube.com")
        shadowOf(activity.packageManager).setShouldShowActivityChooser(false)
        assertFalse(follows("https://tube.com/1", isUserAction = false))
        assertTrue(offers.isEmpty())
        assertFalse(follows("https://tube.com/1"))
        assertNull(started)
        assertEquals("Tube", offers.single().first)
        offers.single().second()
        assertEquals("https://tube.com/1", started?.dataString)
    }

    @Test
    @Config(sdk = [36], shadows = [SleepingApps::class])
    fun `a site's app the system put to sleep still gets its links`() {
        install("Browser", "https")
        install("Tube", "https", "tube.com")
        install("Tube", "https", "m.tube.com")
        fun apps(vararg sites: String) = OtherApps(activity, texts) { if (it == "app.Tube") sites.toSet() else emptySet() }
        fun set(state: Int) = activity.packageManager.setApplicationEnabledSetting("app.Tube", state, 0)
        set(PackageManager.COMPONENT_ENABLED_STATE_DISABLED_UNTIL_USED)
        assertEquals("Tube", apps("tube.com").webLinkApp("https://tube.com/1"))
        assertEquals("Tube", apps("*.tube.com").webLinkApp("https://m.tube.com/1"))
        assertNull("the person keeps its links in the browser", apps().webLinkApp("https://tube.com/1"))
        assertNull("another of its sites", apps("m.tube.com").webLinkApp("https://tube.com/1"))
        assertNull("no site of its own", apps("tube.com").webLinkApp("https://b.com/1"))
        set(PackageManager.COMPONENT_ENABLED_STATE_DISABLED_USER)
        assertNull("the person turned it off", apps("tube.com").webLinkApp("https://tube.com/1"))
    }

    @Test
    fun `a broken address is refused, not a crash`() {
        for (url in listOf("intent://x#Intent;i.a=b;end", "intent://x#Intent;launchFlags=zz;end", "intent://x#Intent;d.a=;end", "intent:#Intent;nonsense")) {
            assertFalse(url, apps.open(url))
            questions.openInOtherApp("a", null, url, isUserAction = true)
        }
        assertNull(started)
        assertTrue(loaded.isEmpty())
        assertTrue("there is nothing to ask about", dialogs.isEmpty())
    }

    @Test
    fun `the page goes back to the app that opened its window without a question, and to no other`() {
        install("client", "client-auth")
        install("other", "other-auth")
        questions.client = "app.client"
        assertTrue(questions.openInOtherApp("a", null, "client-auth:/callback?code=1", isUserAction = false))
        assertTrue(dialogs.isEmpty())
        assertEquals("client-auth:/callback?code=1", shadowOf(activity).nextStartedActivity.dataString)
        assertTrue(
            questions.openInOtherApp("a", null, "intent:/callback#Intent;scheme=client-auth;package=app.client;end", isUserAction = false),
        )
        assertTrue(dialogs.isEmpty())
        assertFalse(questions.openInOtherApp("a", null, "other-auth:/callback", isUserAction = false))
        assertEquals(1, dialogs.size)
    }
}
