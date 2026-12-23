package com.levochkaa.openarc.ui.extensions

import android.app.Application
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.view.children
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.WindowView
import java.lang.reflect.Proxy
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class ExtensionInstallerTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val window = WindowView(activity, emptyFlow()).also(activity::setContentView)
    private val none = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(EngineExtensions::class.java)) { _, method, _ ->
        error("nothing to ask the engine: ${method.name}")
    } as EngineExtensions

    private fun texts(view: View): List<String> = when (view) {
        is TextView -> listOf(view.text.toString())
        is ViewGroup -> view.children.flatMap(::texts).toList()
        else -> emptyList()
    }

    @Test
    fun `without an app that picks files the person is told, and can try again`() {
        val installer = ExtensionInstaller(activity, none)
        val application = shadowOf(ApplicationProvider.getApplicationContext<Application>())
        application.checkActivities(true)
        val reason = activity.getString(R.string.oa_no_app_on_this_device_can_open_the_file)
        for (attempt in 1..2) {
            installer.pickFile()
            assertFalse(installer.isBusy)
            assertEquals(attempt, texts(window).count { it == reason })
        }

        application.checkActivities(false)
        installer.pickFile()
        assertNotNull(shadowOf(activity).nextStartedActivityForResult)
    }
}
