package com.levochkaa.openarc.check

import android.graphics.Matrix
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inspector.WindowInspector
import android.webkit.WebView
import android.widget.EdgeEffect
import android.widget.EditText
import android.widget.TextView
import androidx.core.graphics.Insets
import androidx.core.view.AccessibilityDelegateCompat
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.customview.widget.ExploreByTouchHelper
import androidx.recyclerview.widget.RecyclerView
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.checkId
import java.lang.ref.WeakReference
import java.util.WeakHashMap
import org.json.JSONArray
import org.json.JSONObject

/**
 * The interface as `script/mobile_ui.sh` reads it: each window's controls with their roles, names, ids, values and
 * states, where they are, and whether a finger there reaches them. It goes over the views themselves, so TalkBack need
 * not run, and takes what they tell TalkBack.
 */
internal class CheckTree(private val workspace: Workspace) {
    /** A view, or a part it draws itself and tells TalkBack of under [part]. */
    private class Control(
        val view: View,
        val part: Int?,
        val depth: Int,
        val role: String,
        val name: String,
        val id: String,
        val value: String?,
        val states: List<String>,
        val acts: Boolean,
        val frame: RectF,
        val visible: RectF?,
    )

    private val numbers = WeakHashMap<View, Int>()
    private val partNumbers = HashMap<Pair<Int, Int>, Int>()
    private var last = 0

    /** What the last reading listed, by number. */
    private var listed = HashMap<Int, WeakReference<View>>()
    private val controls = mutableListOf<Control>()

    /** The list on its way, if one is: it takes the next finger to stop, and no row under it does. */
    private var moving: String? = null

    /** Where the page's scrolling was at the last reading: WebView tells of a fling only by its steps. */
    private var pageScroll: Pair<View, Int>? = null

    /** The windows, the front one first. */
    fun roots(): List<View> = WindowInspector.getGlobalWindowViews().filter { it.isShown && it.isAttachedToWindow }.asReversed()

    /** The page in sight. */
    fun page(): View? {
        fun find(view: View): View? = when {
            !view.isShown -> null
            view is WebView -> view
            view is ViewGroup -> (view.childCount - 1 downTo 0).firstNotNullOfOrNull { find(view.getChildAt(it)) }
            else -> null
        }
        return find(workspace.engine.view)
    }

    fun read(): JSONObject {
        val roots = roots()
        listed = HashMap()
        moving = if (Motion.isRunning) "an animation" else null
        val density = roots.firstOrNull()?.resources?.displayMetrics?.density ?: 1f
        val windows = JSONArray()
        for (root in roots) {
            controls.clear()
            val place = place(root)
            walk(root, 0, Matrix().apply { setTranslate(place.left, place.top) }, RectF(place), null, 1f)
            if (controls.isEmpty()) continue
            windows.put(
                JSONObject().put("key", number(root)).put("title", "").put("frame", place.json(density))
                    .put("controls", JSONArray(controls.map { describe(it, roots, density) })),
            )
        }
        val screen = roots.lastOrNull()?.let(::place) ?: RectF()
        val answer = JSONObject().put("windows", windows).put("active", roots.any { it.hasWindowFocus() })
            .put("width", screen.width() / density).put("height", screen.height() / density)
        page()?.let {
            answer.put("page", place(it).json(density))
            val scroll = it to it.scrollY
            if (pageScroll?.first === it && pageScroll != scroll) moving = moving ?: "browser.page"
            pageScroll = scroll
        }
        moving?.let { answer.put("moving", it) }
        keyboard(roots)?.let { answer.put("keyboard", it.json(density)) }
        return answer
    }

    /** The view of a control the last reading listed. */
    fun view(number: Int): View = listed[number]?.get()?.takeIf { it.isAttachedToWindow } ?: throw CheckProblem("The control is gone.")

    fun reveal(number: Int) {
        val view = view(number)
        view.requestRectangleOnScreen(Rect(0, 0, view.width, view.height), true)
    }

    private fun keyboard(roots: List<View>): RectF? {
        for (root in roots) {
            val insets = root.rootWindowInsets ?: continue
            val height = if (android.os.Build.VERSION.SDK_INT >= 30) {
                if (insets.isVisible(WindowInsets.Type.ime())) insets.getInsets(WindowInsets.Type.ime()).bottom else 0
            } else {
                ViewCompat.getRootWindowInsets(root)?.getInsets(androidx.core.view.WindowInsetsCompat.Type.ime())
                    .let { it ?: Insets.NONE }.bottom
            }
            if (height > 0) return place(root).apply { top = bottom - height }
        }
        return null
    }

    // Views

    private fun walk(view: View, depth: Int, toScreen: Matrix, clip: RectF, inside: Control?, alpha: Float) {
        val shownAlpha = alpha * view.alpha * view.transitionAlpha
        if (view.visibility != View.VISIBLE || shownAlpha < 0.01f) return
        if (view is RecyclerView && (view.scrollState != RecyclerView.SCROLL_STATE_IDLE || view.isStretched())) moving = describe(view)
        val frame = RectF(0f, 0f, view.width.toFloat(), view.height.toFloat()).also(toScreen::mapRect)
        val visible = RectF(frame).takeIf { it.intersect(clip) }
        val control = control(view, depth, frame, visible, inside)
        if (control != null) controls += control
        if (view === workspace.engine.view || view is WebView || view is TextView) return
        val next = if (control == null) depth else depth + 1
        val holder = control?.takeIf { it.acts } ?: inside
        parts(view, next, toScreen, clip)
        if (view !is ViewGroup) return
        val inner = if (view.clipChildren || view.clipToOutline) visible ?: return else clip
        for (child in children(view)) {
            val place = Matrix(toScreen)
            place.preTranslate(child.left - view.scrollX.toFloat(), child.top - view.scrollY.toFloat())
            place.preConcat(child.matrix)
            walk(child, next, place, inner, holder, shownAlpha)
        }
    }

    /** The views in [group] as a person reads them: a list keeps its rows in no order. */
    private fun children(group: ViewGroup): List<View> {
        val views = List(group.childCount, group::getChildAt)
        return if (group is RecyclerView) views.sortedWith(compareBy(View::getTop, View::getLeft)) else views
    }

    private fun control(view: View, depth: Int, frame: RectF, visible: RectF?, inside: Control?): Control? {
        val isPage = view === workspace.engine.view
        val id = view.checkId ?: if (isPage) "browser.page" else ""
        if (isPage) {
            val tab = workspace.state.value.selectedTab ?: return null
            if (tab.isBlank) return null
            return Control(view, null, depth, "group", tab.title, id, tab.url, emptyList(), false, frame, visible)
        }
        val info = view.createAccessibilityNodeInfo()
        val acts = info.isClickable || info.isLongClickable || info.isCheckable || view is EditText
        if (inside != null && !acts && id.isEmpty()) return null
        // TalkBack passes it by: something else says what it does.
        if (id.isEmpty() && view.importantForAccessibility == View.IMPORTANT_FOR_ACCESSIBILITY_NO) return null
        val role = role(view, info, acts, id) ?: return null
        val name = name(view, info, acts)
        if (role == "label" && name.isEmpty() && id.isEmpty()) return null
        val value = if (view is EditText) (if (info.isPassword) "••••" else view.text.toString()) else info.stateDescriptionText()
        return Control(view, null, depth, role, name, id, value, states(info, view.isFocused), acts, frame, visible)
    }

    private fun role(view: View, info: AccessibilityNodeInfo, acts: Boolean, id: String): String? {
        val kind = info.className?.toString().orEmpty().substringAfterLast('.')
        return when {
            info.paneTitle != null -> "dialog"
            view is EditText -> "textbox"
            info.isHeading -> "heading"
            kind == "Switch" || kind == "ToggleButton" -> "switch"
            kind == "CheckBox" -> "checkbox"
            kind == "RadioButton" -> "radio"
            kind == "SeekBar" -> "slider"
            view is RecyclerView -> "table"
            // A row's view is made for the list, whatever else it is.
            acts && view.parent is RecyclerView -> "row"
            acts -> "button"
            view is TextView -> "label"
            !info.contentDescription.isNullOrEmpty() -> if (kind == "ImageView") "image" else "label"
            info.isScrollable -> "scrollview"
            id.isNotEmpty() -> "group"
            else -> null
        }
    }

    private fun name(view: View, info: AccessibilityNodeInfo, acts: Boolean): String {
        info.paneTitle?.let { return it.toString() }
        info.contentDescription?.takeIf(CharSequence::isNotEmpty)?.let { return it.toString() }
        if (view is EditText) return info.hintText?.toString().orEmpty()
        if (view is TextView) return view.text.toString()
        return if (acts) texts(view).joinToString(", ") else ""
    }

    /** The labels in a view that no control of its own holds. */
    private fun texts(view: View): List<String> = when {
        view.visibility != View.VISIBLE || view.alpha < 0.01f -> emptyList()
        view is TextView -> listOf(view.text.toString()).filter(String::isNotEmpty)
        view is ViewGroup -> List(view.childCount, view::getChildAt).filterNot(View::isClickable).flatMap(::texts)
        else -> emptyList()
    }

    private fun states(info: AccessibilityNodeInfo, isFocused: Boolean) = buildList {
        @Suppress("DEPRECATION") // The newer one is of Android 16.
        if (info.isCheckable && info.isChecked) add("checked")
        if (info.isSelected) add("selected")
        if (!info.isEnabled) add("disabled")
        if (isFocused) add("focused")
    }

    private fun AccessibilityNodeInfo.stateDescriptionText(): String? =
        if (android.os.Build.VERSION.SDK_INT >= 30) stateDescription?.toString()?.takeIf(String::isNotEmpty) else null

    /** What a view draws by itself and lists for TalkBack, such as the cards of the tab switcher. */
    private fun parts(view: View, depth: Int, toScreen: Matrix, clip: RectF) {
        val helper = ViewCompat.getAccessibilityDelegate(view) as? ExploreByTouchHelper ?: return
        val ids = mutableListOf<Int>()
        helper.tell("getVisibleVirtualViews", List::class.java, ids)
        for (part in ids) {
            val info = AccessibilityNodeInfoCompat.obtain()
            helper.tell("onPopulateNodeForVirtualView", Int::class.java, part, AccessibilityNodeInfoCompat::class.java, info)
            @Suppress("DEPRECATION") // The helper asks its views for them in the parent.
            val bounds = Rect().also(info::getBoundsInParent)
            val frame = RectF(bounds).also(toScreen::mapRect)
            controls += Control(
                view, part, depth, if (info.isClickable || info.actionList.isNotEmpty()) "button" else "label",
                info.contentDescription?.toString() ?: info.text?.toString().orEmpty(), info.uniqueId.orEmpty(),
                info.stateDescription?.toString()?.takeIf(String::isNotEmpty),
                if (info.isSelected) listOf("selected") else emptyList(), info.actionList.isNotEmpty(), frame,
                RectF(frame).takeIf { it.intersect(clip) },
            )
        }
    }

    /** Calls what the helper keeps for its subclasses. */
    private fun AccessibilityDelegateCompat.tell(name: String, vararg typesAndValues: Any) {
        val pairs = typesAndValues.toList()
        val (types, values) = if (pairs.size == 2) {
            listOf(pairs[0] as Class<*>) to listOf(pairs[1])
        } else {
            listOf(pairs[0] as Class<*>, pairs[2] as Class<*>) to listOf(pairs[1], pairs[3])
        }
        val method = ExploreByTouchHelper::class.java.getDeclaredMethod(name, *types.toTypedArray())
        method.isAccessible = true
        method.invoke(this, *values.toTypedArray())
    }

    // Where it is

    private fun place(view: View): RectF {
        val corner = IntArray(2).also(view::getLocationOnScreen)
        return RectF(0f, 0f, view.width.toFloat(), view.height.toFloat()).apply { offset(corner[0].toFloat(), corner[1].toFloat()) }
    }

    private fun describe(control: Control, roots: List<View>, density: Float): JSONObject {
        val key = control.part?.let { part ->
            partNumbers.getOrPut(number(control.view) to part) { ++last }
        } ?: number(control.view)
        listed[key] = WeakReference(control.view)
        val line = JSONObject().put("key", key).put("depth", control.depth).put("role", control.role)
            .put("frame", control.frame.json(density))
        if (control.name.isNotEmpty()) line.put("name", control.name)
        if (control.id.isNotEmpty()) line.put("id", control.id)
        control.value?.let { line.put("value", it) }
        if (control.states.isNotEmpty()) line.put("states", JSONArray(control.states))
        if (control.acts) line.put("acts", true)
        val visible = control.visible?.takeIf { it.width() >= 1 && it.height() >= 1 } ?: return line
        line.put("visible", visible.json(density))
        // The middle, else another place on it that nothing covers, as a person would find.
        for ((index, share) in SHARES.withIndex()) {
            val point = PointF(visible.left + visible.width() * share.first, visible.top + visible.height() * share.second)
            if (control.part != null && partAt(control.view, point) != control.part) continue
            val taker = taker(point, roots)
            if (taker == null || taker.isIn(control.view) || control.view.isIn(taker) || !taker.isOver(control.view)) {
                line.put("point", JSONArray(listOf(point.x / density, point.y / density)))
                break
            }
            if (index == 0) line.put("over", describe(taker))
            if (!control.acts) break
        }
        return line
    }

    /** The part of its own drawing a view finds under a point of the screen. */
    private fun partAt(view: View, point: PointF): Int? {
        val helper = ViewCompat.getAccessibilityDelegate(view) as? ExploreByTouchHelper ?: return null
        val corner = IntArray(2).also(view::getLocationOnScreen)
        val method = ExploreByTouchHelper::class.java.getDeclaredMethod("getVirtualViewAt", FLOAT, FLOAT)
        method.isAccessible = true
        return method.invoke(helper, point.x - corner[0], point.y - corner[1]) as? Int
    }

    private fun number(view: View): Int = numbers.getOrPut(view) { ++last }

    private fun View.isIn(other: View): Boolean {
        var view: Any? = this
        while (view is View) {
            if (view === other) return true
            view = view.parent
        }
        return false
    }

    /** Whether it is drawn after [other], which is in another branch. */
    private fun View.isOver(other: View): Boolean {
        val branches = HashMap<View, View>()
        var view = other
        while (true) {
            val parent = view.parent as? ViewGroup ?: break
            branches[parent] = view
            view = parent
        }
        view = this
        while (true) {
            val parent = view.parent as? ViewGroup ?: return true
            val beside = branches[parent]
            if (beside != null) return compareValuesBy(view, beside, { it.z }, { parent.indexOfChild(it) }) > 0
            view = parent
        }
    }

    /** Pulled past an end, a list lets go by itself, and until then takes a finger as one that holds it. */
    private fun RecyclerView.isStretched(): Boolean = GLOWS.any { (it.get(this) as? EdgeEffect)?.isFinished == false }

    /** The view that takes a finger put down at a point of the screen, as the system looks for it. */
    private fun taker(point: PointF, roots: List<View>): View? {
        for (root in roots) {
            val parameters = root.layoutParams as? WindowManager.LayoutParams
            if (parameters != null && parameters.flags and WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE != 0) continue
            val place = place(root)
            if (!place.contains(point.x, point.y)) continue
            return taker(root, floatArrayOf(point.x - place.left, point.y - place.top))
        }
        return null
    }

    private fun taker(view: View, at: FloatArray): View? {
        if (view is ViewGroup && view !== workspace.engine.view) {
            val children = List(view.childCount, view::getChildAt).withIndex().sortedWith(compareBy({ it.value.z }, { it.index }))
            for ((_, child) in children.asReversed()) {
                if (child.visibility != View.VISIBLE) continue
                val inside = floatArrayOf(at[0] + view.scrollX - child.left, at[1] + view.scrollY - child.top)
                val back = Matrix()
                if (!child.matrix.isIdentity && child.matrix.invert(back)) back.mapPoints(inside)
                if (inside[0] < 0 || inside[1] < 0 || inside[0] >= child.width || inside[1] >= child.height) continue
                taker(child, inside)?.let { return it }
            }
        }
        val takes = view.isClickable || view.isLongClickable || view === workspace.engine.view && view.isShown || view is RecyclerView
        return view.takeIf { takes }
    }

    /** The nearest view around [view] that has a name or an id, for a refusal. */
    private fun describe(view: View): String {
        var outer: Any? = view
        while (outer is View) {
            outer.checkId?.let { return it }
            if (outer === workspace.engine.view) return "browser.page"
            if (outer.isClickable) {
                val name = name(outer, outer.createAccessibilityNodeInfo(), true)
                if (name.isNotEmpty()) return "\"$name\""
            }
            outer = outer.parent
        }
        return view.javaClass.simpleName
    }

    private fun RectF.json(density: Float) = JSONArray(listOf(left, top, width(), height()).map { it / density })

    private companion object {
        val FLOAT: Class<*> = Float::class.javaPrimitiveType!!
        val GLOWS = listOf("mTopGlow", "mBottomGlow").map { name ->
            RecyclerView::class.java.getDeclaredField(name).apply { isAccessible = true }
        }

        val SHARES = listOf(
            0.5f to 0.5f, 0.5f to 0.2f, 0.5f to 0.8f, 0.2f to 0.5f, 0.8f to 0.5f, 0.15f to 0.15f, 0.85f to 0.15f,
            0.15f to 0.85f, 0.85f to 0.85f,
        )
    }
}
