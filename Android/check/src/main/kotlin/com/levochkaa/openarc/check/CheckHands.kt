package com.levochkaa.openarc.check

import android.os.SystemClock
import android.text.InputType
import android.view.InputDevice
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.MotionEvent.PointerCoords
import android.view.MotionEvent.PointerProperties
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.activity.ComponentActivity
import org.json.JSONArray
import org.json.JSONObject

/** Fingers and keys for a check: the events the system would send the front window under them. */
internal class CheckHands(
    private val activity: ComponentActivity,
    private val tree: CheckTree,
    private val onMain: (() -> Unit) -> Unit,
) {
    private class Place(val x: Float, val y: Float)

    /** Takes seconds and dp, as [CheckTree] tells them. Called off the main thread, which draws between the events. */
    fun touch(parameters: JSONObject) {
        val density = activity.resources.displayMetrics.density
        val paths = parameters.getJSONArray("fingers").arrays().map { path ->
            path.arrays().map { Place(it.getDouble(0).toFloat() * density, it.getDouble(1).toFloat() * density) }
        }
        if (paths.isEmpty() || paths.any(List<Place>::isEmpty)) throw CheckProblem("No fingers.")
        val hold = parameters.optDouble("hold", 0.0)
        val duration = parameters.optDouble("duration", 0.25)
        repeat(parameters.optDouble("count", 1.0).toInt().coerceAtLeast(1)) { tap ->
            // Two taps count as one double tap within 0.3 s, and not within 0.04 s.
            if (tap > 0) SystemClock.sleep(80)
            play(paths, hold, duration)
        }
    }

    private fun play(paths: List<List<Place>>, hold: Double, duration: Double) {
        val start = SystemClock.uptimeMillis()
        lateinit var root: View
        onMain {
            val first = paths[0][0]
            root = tree.roots().firstOrNull {
                val corner = IntArray(2).also(it::getLocationOnScreen)
                first.x >= corner[0] && first.y >= corner[1] && first.x < corner[0] + it.width && first.y < corner[1] + it.height
            } ?: throw CheckProblem("The finger is off the screen.")
        }
        fun send(action: Int, fingers: Int, progress: Double) = onMain {
            val corner = IntArray(2).also(root::getLocationOnScreen)
            val event = event(action, start, paths.take(fingers).map { place(it, progress) }, corner)
            root.dispatchTouchEvent(event)
            event.recycle()
        }
        send(MotionEvent.ACTION_DOWN, 1, 0.0)
        for (finger in 1 until paths.size) {
            send(MotionEvent.ACTION_POINTER_DOWN or (finger shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), finger + 1, 0.0)
        }
        SystemClock.sleep(maxOf((hold * 1000).toLong(), 40))
        if (paths.any { it.size > 1 }) {
            val moving = SystemClock.uptimeMillis()
            val steps = maxOf(2, (duration * 60).toInt())
            for (step in 1..steps) {
                val due = moving + (duration * 1000 * step / steps).toLong()
                SystemClock.sleep((due - SystemClock.uptimeMillis()).coerceAtLeast(0))
                send(MotionEvent.ACTION_MOVE, paths.size, step.toDouble() / steps)
            }
        }
        for (finger in paths.lastIndex downTo 1) {
            send(MotionEvent.ACTION_POINTER_UP or (finger shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), finger + 1, 1.0)
        }
        send(MotionEvent.ACTION_UP, 1, 1.0)
    }

    private fun event(action: Int, start: Long, places: List<Place>, corner: IntArray): MotionEvent {
        val properties = Array(places.size) { PointerProperties().apply { id = it; toolType = MotionEvent.TOOL_TYPE_FINGER } }
        val coordinates = Array(places.size) {
            PointerCoords().apply {
                x = places[it].x
                y = places[it].y
                pressure = 1f
                size = 0.1f
            }
        }
        val event = MotionEvent.obtain(
            start, SystemClock.uptimeMillis(), action, places.size, properties, coordinates, 0, 0, 1f, 1f, 0, 0,
            InputDevice.SOURCE_TOUCHSCREEN, 0,
        )
        // Raw places stay those of the screen, the others are the window's.
        event.offsetLocation(-corner[0].toFloat(), -corner[1].toFloat())
        return event
    }

    /** The point [progress] (0 to 1) of the way along a path, every part of it taking the same time. */
    private fun place(path: List<Place>, progress: Double): Place {
        if (path.size == 1) return path[0]
        val position = progress * path.lastIndex
        val index = position.toInt().coerceAtMost(path.size - 2)
        val share = (position - index).toFloat()
        val (from, to) = path[index] to path[index + 1]
        return Place(from.x + (to.x - from.x) * share, from.y + (to.y - from.y) * share)
    }

    /** With a field focused, a letter, Enter and Backspace are the on-screen keyboard's. */
    fun press(key: String, modifiers: List<String>) = onMain {
        val name = key.lowercase()
        when {
            name == "back" -> activity.onBackPressedDispatcher.onBackPressed()
            modifiers.isEmpty() && type(name, key) -> {}
            else -> strike(name, modifiers)
        }
    }

    private fun type(name: String, key: String): Boolean {
        val (connection, editor) = connection(focused()) ?: return false
        when (name) {
            "enter" -> {
                val action = editor.imeOptions and EditorInfo.IME_MASK_ACTION
                val isLines = editor.inputType and InputType.TYPE_TEXT_FLAG_MULTI_LINE != 0
                if (isLines && editor.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0) {
                    connection.commitText("\n", 1)
                } else {
                    connection.performEditorAction(action)
                }
            }
            "backspace" -> connection.deleteSurroundingText(1, 0)
            "space" -> connection.commitText(" ", 1)
            else -> if (key.length == 1) connection.commitText(key, 1) else return false
        }
        return true
    }

    private fun strike(name: String, modifiers: List<String>) {
        val code = KeyEvent.keyCodeFromString(NAMES[name] ?: "KEYCODE_${name.uppercase()}")
        if (code == KeyEvent.KEYCODE_UNKNOWN) throw CheckProblem("$name is no key.")
        val meta = modifiers.fold(0) { all, modifier ->
            all or (MODIFIERS[modifier.lowercase()] ?: throw CheckProblem("$modifier is not a modifier: use Shift, Control, Alt or Meta."))
        }
        val root = tree.roots().firstOrNull(View::hasWindowFocus) ?: tree.roots().firstOrNull() ?: return
        val now = SystemClock.uptimeMillis()
        val input = activity.getSystemService(InputMethodManager::class.java)
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
            val keyboard = KeyCharacterMap.VIRTUAL_KEYBOARD
            // The whole way of a key: the views' own dispatchKeyEvent leaves out who waits for the ones nobody took.
            input.dispatchKeyEventFromInputMethod(
                root, KeyEvent(now, now, action, code, 0, meta, keyboard, 0, 0, InputDevice.SOURCE_KEYBOARD),
            )
        }
    }

    /** Puts [text] in place of what the focused field in [view] holds, as a keyboard's suggestion does. */
    fun fill(view: View, text: String) {
        val field = view.findFocus() ?: throw CheckProblem("It takes no text: nothing in it has the keyboard.")
        val (connection, _) = connection(field) ?: throw CheckProblem("It takes no text.")
        connection.beginBatchEdit()
        connection.performContextMenuAction(android.R.id.selectAll)
        connection.commitText(text, 1)
        connection.endBatchEdit()
    }

    private fun focused(): View? = tree.roots().firstNotNullOfOrNull { it.findFocus() }

    private fun connection(view: View?): Pair<InputConnection, EditorInfo>? {
        if (view?.onCheckIsTextEditor() != true) return null
        val editor = EditorInfo()
        return view.onCreateInputConnection(editor)?.let { it to editor }
    }

    private fun JSONArray.arrays(): List<JSONArray> = List(length(), ::getJSONArray)

    private companion object {
        val NAMES = mapOf(
            "backspace" to "KEYCODE_DEL", "delete" to "KEYCODE_FORWARD_DEL", "arrowleft" to "KEYCODE_DPAD_LEFT",
            "arrowright" to "KEYCODE_DPAD_RIGHT", "arrowup" to "KEYCODE_DPAD_UP", "arrowdown" to "KEYCODE_DPAD_DOWN",
            "-" to "KEYCODE_MINUS", "=" to "KEYCODE_EQUALS", "," to "KEYCODE_COMMA", "." to "KEYCODE_PERIOD",
            "/" to "KEYCODE_SLASH",
        )
        val MODIFIERS = mapOf(
            "shift" to (KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON),
            "control" to (KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON), "ctrl" to (KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON),
            "alt" to (KeyEvent.META_ALT_ON or KeyEvent.META_ALT_LEFT_ON), "meta" to (KeyEvent.META_META_ON or KeyEvent.META_META_LEFT_ON),
        )
    }
}
