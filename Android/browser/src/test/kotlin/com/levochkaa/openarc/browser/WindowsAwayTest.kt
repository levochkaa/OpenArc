package com.levochkaa.openarc.browser

import android.app.Activity
import android.app.Application
import androidx.test.core.app.ApplicationProvider
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class WindowsAwayTest {
    private fun pass() = ShadowLooper.idleMainLooper(1, TimeUnit.SECONDS)

    @Test
    fun `is told once the last window is gone, not while one is made again`() {
        var count = 0
        WindowsAway(ApplicationProvider.getApplicationContext<Application>()) { count++ }.start()
        val first = Robolectric.buildActivity(Activity::class.java).setup()
        val second = Robolectric.buildActivity(Activity::class.java).setup()
        first.pause().stop()
        pass()
        assertEquals(0, count)
        second.recreate()
        pass()
        assertEquals(0, count)
        second.pause().stop()
        assertEquals(0, count)
        pass()
        assertEquals(1, count)
        first.restart()
        first.stop()
        pass()
        assertEquals(2, count)
    }
}
