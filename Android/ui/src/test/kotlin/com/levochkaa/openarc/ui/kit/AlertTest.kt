package com.levochkaa.openarc.ui.kit

import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import androidx.activity.ComponentActivity
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class AlertTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val window = WindowView(activity, emptyFlow()).also(activity::setContentView)

    @Test
    fun `a field without a hint is called by its question`() {
        Alert(
            activity, "New Space", fields = listOf(AlertField("", "Work", id = "browser.prompt.name"), AlertField("Password")),
            actions = listOf(AlertAction("Cancel", AlertAction.Role.CANCEL)),
        ).show()
        val (name, password) = fields(window)
        assertEquals("browser.prompt.name", name.checkId)
        assertEquals("New Space", name.createAccessibilityNodeInfo().hintText.toString())
        assertTrue("nothing new shows", name.hint.isNullOrEmpty())
        assertEquals("Password", password.createAccessibilityNodeInfo().hintText.toString())
    }

    @Test
    fun `what stands in for the glass lets nothing show through`() {
        val styles = with(GlassStyle) { listOf(barLight, barDark, panel, reading, menuLight, menuDark, menu(false), menu(true)) }
        for (style in styles) assertEquals("$style", 0xFF, style.solid ushr 24)
    }

    private fun fields(view: View): List<EditText> = when (view) {
        is EditText -> listOf(view)
        is ViewGroup -> List(view.childCount) { fields(view.getChildAt(it)) }.flatten()
        else -> emptyList()
    }
}
