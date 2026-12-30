package com.levochkaa.openarc.browser

import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.webapp.WebApp
import com.levochkaa.openarc.engine.PageDisplay
import com.levochkaa.openarc.ui.system.WebAppIcons
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class SiteWindowsTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val whole = WebApp("app-1", "Example", "https://a.com/", "https://a.com/", PageDisplay.STANDALONE)
    private val mail = WebApp("app-2", "Mail", "https://a.com/mail/", "https://a.com/mail/", PageDisplay.STANDALONE)

    private fun pin(app: WebApp) {
        val shortcut = ShortcutInfo.Builder(context, WebAppIcons.SHORTCUT + app.id).setShortLabel(app.name).setIntent(app.intent(context)).build()
        context.getSystemService(ShortcutManager::class.java).requestPinShortcut(shortcut, null)
    }

    private fun opened(url: String, isOwn: Boolean = true): Intent {
        SiteWindows(context).open(url, isOwn)
        return shadowOf(context as Application).nextStartedActivity
    }

    @Test
    fun `a site's notification leads to its app`() {
        assertEquals("nothing is installed", "https://a.com/mail/7", opened("https://a.com/mail/7").dataString)
        pin(whole)
        pin(mail)
        val intent = opened("https://a.com/mail/7")
        assertEquals(mail, WebApp.from(intent))
        assertEquals("https://a.com/mail/7", WebApp.page(intent))
        assertEquals(whole, WebApp.from(opened("https://a.com/calendar")))
    }

    @Test
    fun `other addresses are tabs`() {
        pin(whole)
        for ((url, isOwn) in listOf("https://b.com/" to true, "https://a.com/" to false)) {
            val intent = opened(url, isOwn)
            assertEquals("com.levochkaa.openarc.MainActivity", intent.component?.className)
            assertEquals(url, intent.dataString)
        }
    }
}
