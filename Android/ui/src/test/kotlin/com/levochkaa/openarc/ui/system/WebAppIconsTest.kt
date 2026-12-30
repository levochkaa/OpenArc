package com.levochkaa.openarc.ui.system

import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import androidx.core.graphics.createBitmap
import androidx.test.core.app.ApplicationProvider
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class WebAppIconsTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val icons = WebAppIcons(context)

    @Test
    fun `an icon goes after its app has left the home screen`() = runBlocking {
        val (pinned, removed, new) = listOf("app-0000000000000001", "app-0000000000000002", "app-0000000000000003")
        for (id in listOf(pinned, removed, new)) icons.save(id, createBitmap(4, 4))
        for (id in listOf(pinned, removed)) File(context.filesDir, "WebApps/$id.png").setLastModified(1_000)
        val shortcut = ShortcutInfo.Builder(context, WebAppIcons.SHORTCUT + pinned).setShortLabel("A").setIntent(Intent(Intent.ACTION_VIEW)).build()
        context.getSystemService(ShortcutManager::class.java).requestPinShortcut(shortcut, null)
        icons.clean()
        assertNotNull(icons.read(pinned))
        assertNull(icons.read(removed))
        assertNotNull("the launcher may still be asking", icons.read(new))
    }

    @Test
    fun `an id from outside names no other file`() {
        File(context.filesDir, "secret.png").writeBytes(ByteArray(1))
        assertNull(icons.read("../secret"))
    }
}
