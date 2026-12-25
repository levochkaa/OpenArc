package com.levochkaa.openarc.check

import android.view.View
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.data.WorkspaceState
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.checkId
import java.lang.reflect.Proxy
import kotlinx.coroutines.flow.MutableStateFlow
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.shadows.ShadowLooper

@RunWith(RobolectricTestRunner::class)
class CheckTreeTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java)
        .also { it.get().setTheme(android.R.style.Theme_Material_NoActionBar) }.setup().get()
    private val content = FrameLayout(activity).also(activity::setContentView)
    private val page = View(activity)
    private val engine = fake<PageEngine>("getView" to page)
    private val tree = CheckTree(fake<Workspace>("getEngine" to engine, "getState" to MutableStateFlow(WorkspaceState())))
    private val hands = CheckHands(activity, tree) { it() }

    private inline fun <reified T> fake(vararg answers: Pair<String, Any>): T {
        val known = answers.toMap()
        return Proxy.newProxyInstance(T::class.java.classLoader, arrayOf(T::class.java)) { _, method, _ -> known[method.name] } as T
    }

    private fun <V : View> V.put(x: Int, y: Int, width: Int = 100, height: Int = 40): V {
        content.addView(this, FrameLayout.LayoutParams(width, height).apply { setMargins(x, y, 0, 0) })
        return this
    }

    private fun button(name: String, id: String? = null) = TextView(activity).apply {
        text = name
        checkId = id
        setOnClickListener { text = "$name!" }
    }

    private fun controls(): List<JSONObject> {
        ShadowLooper.idleMainLooper()
        val listed = tree.read().getJSONArray("windows").getJSONObject(0).getJSONArray("controls")
        return List(listed.length(), listed::getJSONObject)
    }

    private fun tap(control: JSONObject) = hands.touch(JSONObject().put("fingers", JSONArray().put(JSONArray().put(control["point"]))))

    @Test
    fun `lists what a person can tap, with its name, id and states`() {
        button("Done", "sheet.done").put(0, 0)
        button("Later").put(0, 50).isEnabled = false
        button("Hidden").put(0, 100).visibility = View.INVISIBLE
        View(activity).apply { setOnClickListener { } }.put(0, 150)
        val (done, later, unnamed) = controls()
        assertEquals("button Done sheet.done", "${done["role"]} ${done["name"]} ${done["id"]}")
        assertTrue(done.getBoolean("acts"))
        assertEquals("""["disabled"]""", later["states"].toString())
        assertFalse(unnamed.has("name"))
        assertEquals(3, controls().size)
    }

    @Test
    fun `a finger lands on the control or is told what covers it`() {
        val under = button("Under").put(0, 0)
        val beside = button("Beside").put(0, 50)
        tap(controls().first())
        ShadowLooper.idleMainLooper()
        assertEquals("Under!", under.text)
        val sheet = button("Sheet", "a.sheet").put(0, 0, width = 200)
        val (covered, free) = controls()
        assertFalse(covered.has("point"))
        assertEquals("a.sheet", covered["over"])
        assertTrue(free.has("point"))
        content.removeView(sheet)
        // Half covered, it is still taken where it shows.
        button("Half").put(0, 50, width = 60)
        tap(controls()[1])
        ShadowLooper.idleMainLooper()
        assertEquals("Beside!", beside.text)
    }

    @Test
    fun `a field takes text in place of its own`() {
        val field = EditText(activity).put(0, 0, width = 300, height = 80)
        field.setText("old")
        field.requestFocus()
        val listed = controls().single()
        assertEquals("textbox old", "${listed["role"]} ${listed["value"]}")
        hands.fill(field, "new")
        assertEquals("new", field.text.toString())
        hands.press("Backspace", emptyList())
        assertEquals("ne", field.text.toString())
    }

    @Test
    fun `tells while something moves`() {
        assertFalse(tree.read().has("moving"))
        Motion.note(this, true)
        assertTrue(tree.read().has("moving"))
        Motion.note(this, false)
    }
}
