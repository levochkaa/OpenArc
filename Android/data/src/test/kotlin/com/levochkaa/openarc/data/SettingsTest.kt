package com.levochkaa.openarc.data

import android.content.Context
import androidx.core.content.edit
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.engine.AppLinks
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SettingsTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val appLinks get() = AppLinks.of(Settings(context).appLinks.value)

    @Test
    fun `where app links open outlives the flag it was`() {
        assertEquals(AppLinks.OPEN_APP, appLinks)
        Settings(context).preferences.edit { putBoolean("BrowserMobileSettings.opensAppLinksInApps", false) }
        assertEquals(AppLinks.STAY, appLinks)
        Settings(context).appLinks.value = AppLinks.ASK.id
        assertEquals(AppLinks.ASK, appLinks)
    }

    @Test
    fun `a foldable's pages take the whole screen until the person turns that off`() {
        assertTrue(Settings(context).fullWidth.value)
        Settings(context).fullWidth.value = false
        assertFalse(Settings(context).fullWidth.value)
    }
}
