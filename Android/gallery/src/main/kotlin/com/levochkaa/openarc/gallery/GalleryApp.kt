package com.levochkaa.openarc.gallery

import android.app.Activity
import android.app.Application
import android.graphics.Rect
import android.os.Bundle
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo

/** `--ei nodes 4000` logs after that many milliseconds what a screen reader meets, in its order, under the tag Nodes. */
class GalleryApp : Application(), Application.ActivityLifecycleCallbacks {
    override fun onCreate() {
        super.onCreate()
        registerActivityLifecycleCallbacks(this)
    }

    override fun onActivityPostResumed(activity: Activity) {
        val wait = activity.intent.getIntExtra("nodes", 0)
        val root = activity.window.decorView
        if (wait > 0) root.postDelayed({ log(root, isInControl = false) }, wait.toLong())
    }

    private fun log(view: View, isInControl: Boolean) {
        if (!view.isShown || view.width == 0) return
        val node = view.createAccessibilityNodeInfo()
        val provider = view.accessibilityNodeProvider
        val isStop = node.isClickable || node.isLongClickable || node.isScreenReaderFocusable || node.isFocusable && view !is ViewGroup
        if (isStop || !isInControl && (!node.text.isNullOrEmpty() || !node.contentDescription.isNullOrEmpty())) {
            write(node, if (isStop) label(view, node) else name(node), isStop)
        }
        if (provider != null) for (id in 0..300) {
            val child = runCatching { provider.createAccessibilityNodeInfo(id) }.getOrNull() ?: continue
            if (child.isVisibleToUser) write(child, name(child), isStop = true)
        }
        if (view is ViewGroup) for (child in children(view)) log(child, isInControl || isStop)
    }

    private fun children(view: ViewGroup) = ArrayList<View>().also(view::addChildrenForAccessibility)

    private fun name(node: AccessibilityNodeInfo) = (node.contentDescription ?: node.text ?: node.hintText ?: "").toString()

    private fun label(view: View, node: AccessibilityNodeInfo): String = name(node).ifEmpty {
        if (view !is ViewGroup) "" else children(view).filter { it.isShown }.map { it to it.createAccessibilityNodeInfo() }
            .filter { (_, child) -> !child.isClickable }.map { (child, node) -> label(child, node) }.filter { it.isNotEmpty() }.joinToString(", ")
    }

    private fun write(node: AccessibilityNodeInfo, label: String, isStop: Boolean) {
        val bounds = Rect().also(node::getBoundsInScreen)
        val density = resources.displayMetrics.density
        val marks = listOfNotNull(
            "heading".takeIf { node.isHeading },
            "checked".takeIf { @Suppress("DEPRECATION") node.isChecked },
            "selected".takeIf { node.isSelected },
            "off".takeIf { !node.isEnabled },
            node.stateDescription?.toString(),
        ) + node.actionList.mapNotNull { it.label?.toString() }
        val size = "${(bounds.width() / density).toInt()}x${(bounds.height() / density).toInt()}"
        Log.i("Nodes", "${if (isStop) "*" else " "} $size ${node.className?.toString()?.substringAfterLast('.')} \"$label\" $marks")
    }

    override fun onActivityCreated(activity: Activity, state: Bundle?) {
        if (activity.intent.getBooleanExtra("frames", false)) FrameLog(activity)
    }

    override fun onActivityStarted(activity: Activity) = Unit
    override fun onActivityResumed(activity: Activity) = Unit
    override fun onActivityPaused(activity: Activity) = Unit
    override fun onActivityStopped(activity: Activity) = Unit
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
    override fun onActivityDestroyed(activity: Activity) = Unit
}
