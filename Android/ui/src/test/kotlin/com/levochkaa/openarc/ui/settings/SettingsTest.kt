package com.levochkaa.openarc.ui.settings

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.ui.kit.GlassLevel
import java.io.File
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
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
