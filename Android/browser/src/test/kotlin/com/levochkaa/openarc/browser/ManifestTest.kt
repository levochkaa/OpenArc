package com.levochkaa.openarc.browser

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.pm.ShortcutManager
import android.graphics.drawable.AdaptiveIconDrawable
import android.net.Uri
import android.view.View
import android.widget.FrameLayout
import androidx.browser.customtabs.CustomTabsIntent
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.workspace.AppLink
import com.levochkaa.openarc.data.webapp.WebApp
import com.levochkaa.openarc.engine.PageDisplay
import com.levochkaa.openarc.ui.settings.AppIcons
import com.levochkaa.openarc.ui.system.SearchWidget
import com.levochkaa.openarc.ui.system.Shortcuts
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** What the phone reads in the manifest and what the app makes of what comes in. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class ManifestTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val packages = context.packageManager

    private fun activities(intent: Intent) =
        packages.queryIntentActivities(intent.setPackage(context.packageName), PackageManager.MATCH_DEFAULT_ONLY).map { it.activityInfo }

    private val entries: List<String>
        get() = packages.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setPackage(context.packageName), 0)
            .map { it.activityInfo.name.substringAfterLast('.') }

    @Test
    fun `it can be the phone's browser`() {
        for (scheme in listOf("http", "https")) {
            val any = Intent(Intent.ACTION_VIEW, Uri.fromParts(scheme, "", null)).addCategory(Intent.CATEGORY_BROWSABLE)
            assertEquals(1, activities(any).size)
            val typed = Intent(Intent.ACTION_VIEW).addCategory(Intent.CATEGORY_BROWSABLE).setDataAndType(Uri.parse("$scheme://a.com/"), "text/html")
            assertEquals(1, activities(typed).size)
        }
        val fromPage = Intent(Intent.ACTION_VIEW, AppLink.SEARCH.uri).addCategory(Intent.CATEGORY_BROWSABLE)
        assertTrue("a page must not drive the browser", activities(fromPage).isEmpty())
    }

    @Test
    fun `it opens files of the types a tab shows, but not for a page`() {
        val file = Uri.parse("content://com.other/1")
        for (type in listOf("text/html", "text/plain", "application/pdf", "image/png", "image/svg+xml")) {
            val open = Intent(Intent.ACTION_VIEW).setDataAndType(file, type)
            assertEquals(type, 1, activities(open).size)
            val request = AppRequest.from(open) as AppRequest.File
            assertEquals(file to type, request.uri to request.type)
            assertTrue(activities(Intent(open).addCategory(Intent.CATEGORY_BROWSABLE)).isEmpty())
        }
        assertTrue(activities(Intent(Intent.ACTION_VIEW).setDataAndType(file, "application/zip")).isEmpty())
        assertTrue(activities(Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse("file:///sdcard/a.html"), "text/html")).isEmpty())
    }

    @Test
    fun `one icon at a time stands in the launcher and keeps the shortcuts`() {
        val icons = AppIcons(context)
        assertEquals(AppIcons.TITLES.size, icons.all.size)
        assertEquals(listOf("AppIconOriginal"), entries)
        assertEquals("Original", icons.current?.key)

        Shortcuts.publish(context)
        val shortcuts = context.getSystemService(ShortcutManager::class.java)
        assertEquals(setOf("search", "voice-search", "app-icon"), shortcuts.dynamicShortcuts.map { it.id }.toSet())

        val neon = icons.all.first { it.key == "Neon" }
        icons.choose(neon)
        assertEquals("Neon", icons.current?.key)
        // The launcher waits until the app is off the screen.
        assertEquals(listOf("AppIconOriginal"), entries)
        // Another process may be the one that sees it leave.
        assertEquals("Neon", AppIcons(context).current?.key)
        AppIcons(context).applyChosen()
        assertEquals(listOf("AppIconNeon"), entries)
        assertEquals(setOf(neon.name), shortcuts.dynamicShortcuts.map { it.activity }.toSet())
        assertEquals(3, shortcuts.dynamicShortcuts.size)
    }

    @Test
    fun `the widget opens the browser whatever icon is chosen`() {
        for (key in listOf("Original", "Neon")) {
            val icons = AppIcons(context)
            icons.choose(icons.all.first { it.key == key })
            AppIcons(context).applyChosen()
            val parent = FrameLayout(context)
            val widget = SearchWidget.views(context, 340).apply(context, parent)
            widget.findViewById<View>(android.R.id.background).performClick()
            val intent = shadowOf(context as Application).nextStartedActivity
            // An alias goes with its icon, and a widget on the Home Screen keeps the intent it was made with.
            assertEquals("com.levochkaa.openarc.MainActivity", intent.component?.className)
            assertEquals(Intent.ACTION_MAIN, intent.action)
        }
    }

    @Test
    fun `an app on the home screen has a window no other app can open`() {
        val app = WebApp("app-0123456789abcdef", "Mail", "https://a.com/", "https://a.com/", PageDisplay.STANDALONE)
        val window = checkNotNull(packages.resolveActivity(app.intent(context), 0)).activityInfo
        assertEquals(WebApp.ACTIVITY, window.name)
        assertFalse(window.exported)
        assertEquals(ActivityInfo.DOCUMENT_LAUNCH_INTO_EXISTING, window.documentLaunchMode)
        val browser = packages.getActivityInfo(ComponentName(context, "com.levochkaa.openarc.MainActivity"), 0)
        assertNotEquals("its task is not the browser's", browser.taskAffinity, window.taskAffinity)
    }

    @Test
    fun `other apps find its windows for their links`() {
        val service = Intent("android.support.customtabs.action.CustomTabsService").setPackage(context.packageName)
        assertTrue(packages.queryIntentServices(service, 0).single().serviceInfo.exported)

        val plain = Intent(Intent.ACTION_VIEW, Uri.parse("https://a.com/x?y#z"))
        val entry = activities(Intent(plain).addCategory(Intent.CATEGORY_BROWSABLE)).single()
        val browser = packages.getActivityInfo(ComponentName(context, "com.levochkaa.openarc.MainActivity"), 0)
        assertNotEquals("a link's window must not land among the browser's", browser.taskAffinity, entry.taskAffinity)

        val app = Uri.parse("android-app://com.other")
        val tab = checkNotNull(LinkRequest.from(plain, app)).intent(context)
        assertEquals(browser.name, tab.component?.className)
        assertEquals("https://a.com/x?y#z" to false, (AppRequest.from(tab) as AppRequest.Link).let { it.url to it.isForBrowser })
        val named = checkNotNull(LinkRequest.from(Intent(plain).setPackage(context.packageName), app)).intent(context)
        assertTrue((AppRequest.from(named) as AppRequest.Link).isForBrowser)
        assertTrue(tab.flags and Intent.FLAG_ACTIVITY_NEW_TASK != 0)

        val window = checkNotNull(LinkRequest.from(CustomTabsIntent.Builder().build().intent.setData(plain.data), app)).intent(context)
        val info = checkNotNull(packages.resolveActivity(window, 0)).activityInfo
        assertEquals("com.levochkaa.openarc.LinkActivity", info.name)
        assertFalse(info.exported)
        assertEquals("https://a.com/x?y#z", window.dataString)
        assertEquals("com.other", LinkRequest.client(window))
        assertEquals("closing it leads back to the app", 0, window.flags and Intent.FLAG_ACTIVITY_NEW_TASK)

        val optedOut = CustomTabsIntent.setAlwaysUseBrowserUI(CustomTabsIntent.Builder().build().intent).setData(plain.data)
        assertFalse(checkNotNull(LinkRequest.from(optedOut, null)).isOverApp)
        assertNull(LinkRequest.from(Intent(Intent.ACTION_VIEW, Uri.parse("file:///etc/hosts")), app))
    }

    @Test
    fun `an app's window has a name and an icon of its own`() {
        // Asked as Samsung's launcher asks: the window is no entry of the launcher.
        val window = ComponentName(context, WebApp.ACTIVITY)
        val info = packages.getActivityInfo(window, 0)
        assertEquals("Web App", info.loadLabel(packages).toString())
        assertNotEquals(info.applicationInfo.icon, info.iconResource)
        assertTrue(packages.getDrawable(context.packageName, info.iconResource, null) is AdaptiveIconDrawable)
    }

    @Test
    fun `each link of the widget and the shortcuts is known`() {
        for (link in AppLink.entries) {
            val request = AppRequest.from(Intent(Intent.ACTION_VIEW, link.uri)) as AppRequest.Action
            assertEquals(link, request.link)
        }
        assertEquals(AppLink.NEW_TAB, AppLink.from(Uri.parse("OPENARC://New-Tab")))
        assertNull(AppRequest.from(Intent(Intent.ACTION_VIEW, Uri.parse("openarc://other"))))
        assertNull(AppRequest.from(Intent(Intent.ACTION_VIEW, Uri.parse("file:///etc/hosts"))))
        assertNull(AppRequest.from(Intent(Intent.ACTION_MAIN)))
        val link = Intent(Intent.ACTION_VIEW, Uri.parse("https://a.com/"))
        assertEquals("https://a.com/" to false, (AppRequest.from(link) as AppRequest.Link).let { it.url to it.isForBrowser })
        assertTrue((AppRequest.from(link.setPackage("com.levochkaa.openarc")) as AppRequest.Link).isForBrowser)
        val shared = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, "A page https://a.com/x")
        assertEquals("https://a.com/x", (AppRequest.from(shared) as AppRequest.Search).text)
    }
}
