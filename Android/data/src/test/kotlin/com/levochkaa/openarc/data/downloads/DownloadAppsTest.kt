package com.levochkaa.openarc.data.downloads

import android.app.Application
import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.downloads.DownloadApps.App
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36])
class DownloadAppsTest {
    private val context: Application = ApplicationProvider.getApplicationContext()
    private val packages = shadowOf(context.packageManager)
    private val apps = DownloadApps(context)
    private val report = Download("1", "report.pdf", "https://example.com/report.pdf", Download.Status.DOWNLOADING)

    /** A screen that takes web addresses: of files of [type], or of any page without one. */
    private fun install(app: String, screen: String, type: String?, isExported: Boolean = true, id: String = "app.$app"): String {
        val component = ComponentName(id, "$id.$screen")
        packages.addOrUpdateActivity(ActivityInfo().apply {
            packageName = id
            name = component.className
            nonLocalizedLabel = screen
            exported = isExported
            applicationInfo = ApplicationInfo().apply {
                packageName = id
                nonLocalizedLabel = app
            }
        })
        packages.addIntentFilterForActivity(component, IntentFilter(Intent.ACTION_VIEW).apply {
            addCategory(Intent.CATEGORY_DEFAULT)
            addCategory(Intent.CATEGORY_BROWSABLE)
            addDataScheme("http")
            addDataScheme("https")
            type?.let(::addDataType)
        })
        return component.flattenToString()
    }

    @Test
    fun `download managers are listed by name, browsers and players are not`() {
        val zed = install("Zed", "Add", "*/*")
        install("Zed", "Browser", null)
        val alpha = install("alpha", "Add", "application/*")
        install("Firefox", "Main", null)
        install("Player", "Video", "video/*")
        install("Hidden", "Add", "*/*", isExported = false)
        install("OpenArc", "Main", "*/*", id = context.packageName)
        assertEquals(listOf(App(alpha, "alpha"), App(zed, "Zed")), apps.all())
    }

    @Test
    fun `an app's screens are told apart when several take files`() {
        install("Zed", "Add", "*/*")
        install("Zed", "Queue", "*/*")
        assertEquals(setOf("Add", "Queue"), apps.all().map { it.part }.toSet())
    }

    @Test
    fun `the choice counts while its app is on the device`() {
        val zed = install("Zed", "Add", "*/*")
        assertEquals("Zed", apps.chosen(zed)?.name)
        assertNull(apps.chosen(DownloadApps.OPENARC))
        packages.removeActivity(checkNotNull(ComponentName.unflattenFromString(zed)))
        assertNull(apps.chosen(zed))
    }

    @Test
    fun `the app gets the file's address and type`() {
        val zed = checkNotNull(apps.chosen(install("Zed", "Add", "*/*")))
        val intent = checkNotNull(apps.intent(report, zed))
        assertEquals("https://example.com/report.pdf", intent.dataString)
        assertEquals("application/pdf", intent.type)
        assertEquals(zed.id, intent.component?.flattenToString())
        assertTrue(apps.open(intent))
        assertEquals(zed.id, shadowOf(context).nextStartedActivity.component?.flattenToString())
    }

    @Test
    fun `a file of a type the app does not name goes as any file`() {
        val zed = checkNotNull(apps.chosen(install("Zed", "Add", "application/octet-stream")))
        assertEquals("application/octet-stream", apps.intent(report, zed)?.type)
    }

    @Test
    fun `private files and those a page made stay in the browser`() {
        val zed = checkNotNull(apps.chosen(install("Zed", "Add", "*/*")))
        assertNull(apps.intent(report.copy(isPrivate = true), zed))
        assertNull(apps.intent(report.copy(isGenerated = true), zed))
        assertNull(apps.intent(report.copy(sourceUrl = null), zed))
    }

    @Test
    fun `an app that has gone since is not opened`() {
        val zed = install("Zed", "Add", "*/*")
        val intent = checkNotNull(apps.intent(report, checkNotNull(apps.chosen(zed))))
        packages.removeActivity(checkNotNull(ComponentName.unflattenFromString(zed)))
        shadowOf(context).checkActivities(true)
        assertFalse(apps.open(intent))
    }
}
