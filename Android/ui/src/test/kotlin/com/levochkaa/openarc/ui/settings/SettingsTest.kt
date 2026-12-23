package com.levochkaa.openarc.ui.settings

import android.app.Activity
import android.content.Context
import android.view.View
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.GlassLevel
import java.io.File
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SettingsTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()

    @Test
    fun `the languages are those the strings come in`() {
        val folder = File("../../Sources/BrowseriOS/Resources")
        val shipped = checkNotNull(folder.list()).filter { it.endsWith(".lproj") }.map { it.removeSuffix(".lproj") }
        assertEquals(shipped.sorted(), AppLanguage.tags.sorted())
    }

    @Test
    fun `a language is found by its own name, its English one or its tag`() {
        assertEquals("Русский", nativeName("ru"))
        for (query in listOf("рус", "Russ", "RU")) assertTrue(query, "ru" in AppLanguage.matching(context, query))
        assertFalse("de" in AppLanguage.matching(context, "Russ"))
        assertEquals("", AppLanguage.matching(context, "").first())
        assertEquals(AppLanguage.tags.size + 1, AppLanguage.matching(context, "").size)
        assertTrue(AppLanguage.matching(context, "zzzz").isEmpty())
    }

    @Test
    fun `a system's locale finds the nearest language of the app`() {
        val expected = mapOf(
            "en-US" to "en", "en-GB" to "en-GB", "en-IN" to "en", "zh-TW" to "zh-Hant", "zh-CN" to "zh-Hans", "pt-PT" to "pt-PT",
            "pt-BR" to "pt-BR", "es-MX" to "es-MX", "es-ES" to "es", "ru-RU" to "ru", "fr-CA" to "fr-CA", "is-IS" to "is-IS",
        )
        assertEquals(expected, expected.mapValues { (tag, _) -> AppLanguage.known(Locale.forLanguageTag(tag)) })
    }

    @Test
    fun `before Android 13 the activity's own resources change`() {
        val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        AppLanguage.force(activity, "ru")
        assertEquals("Настройки", activity.getString(R.string.oa_settings))
        assertEquals("Настройки", activity.applicationContext.getString(R.string.oa_settings))
        AppLanguage.force(activity, "ar")
        assertEquals(View.LAYOUT_DIRECTION_RTL, activity.resources.configuration.layoutDirection)
        AppLanguage.force(activity, "")
        assertEquals("Settings", activity.getString(R.string.oa_settings))
    }

    @Test
    fun `each project of the credits has its notice`() {
        val page = context.assets.open("Credits.html").bufferedReader().use { it.readText() }
        val notices = Notice.read(page)
        assertEquals(Regex("<h2>").findAll(page).count() + 1, notices.size)
        assertEquals("OpenArc", notices.first().name)
        assertTrue(notices.all { it.name.isNotBlank() && '<' !in it.name && Notice.text(it.html).isNotBlank() })
    }

    @Test
    fun `a license keeps its lines`() {
        assertEquals("MIT\nCopyright A & B", Notice.text("<pre>\nMIT\nCopyright A &amp; B\n</pre>").toString())
    }

    @Test
    fun `the glass choice never asks for more than the device draws`() {
        assertNull(Appearance.level("auto"))
        assertEquals(GlassLevel.best, Appearance.level("full"))
        assertTrue(checkNotNull(Appearance.level("simple")) >= GlassLevel.best)
        assertEquals(GlassLevel.SOLID, Appearance.level("off"))
    }

    @Test
    fun `names follow the app's language`() {
        val german = context.createConfigurationContext(
            android.content.res.Configuration(context.resources.configuration).apply { setLocale(Locale.GERMAN) },
        )
        assertEquals("Russisch", german.languageName("ru"))
    }
}
