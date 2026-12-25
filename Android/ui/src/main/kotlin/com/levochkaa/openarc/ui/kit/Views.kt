package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.content.ContextWrapper
import android.graphics.Outline
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.text.LineBreaker
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.view.AccessibilityDelegateCompat
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.R

const val MATCH = ViewGroup.LayoutParams.MATCH_PARENT
const val WRAP = ViewGroup.LayoutParams.WRAP_CONTENT

fun frame(width: Int = MATCH, height: Int = MATCH, gravity: Int = Gravity.NO_GRAVITY) =
    FrameLayout.LayoutParams(width, height, gravity)

fun linear(width: Int = MATCH, height: Int = WRAP, weight: Float = 0f) = LinearLayout.LayoutParams(width, height, weight)

fun Context.column(build: LinearLayout.() -> Unit = {}) = LinearLayout(this).apply {
    orientation = LinearLayout.VERTICAL
    build()
}

fun Context.row(build: LinearLayout.() -> Unit = {}) = LinearLayout(this).apply {
    orientation = LinearLayout.HORIZONTAL
    gravity = Gravity.CENTER_VERTICAL
    build()
}

fun Context.text(style: TextStyle, value: CharSequence = "", color: (Palette) -> Int = { it.label }) = TextView(this).apply {
    text = value
    textStyle(style)
    themed { setTextColor(color(it)) }
}

/** A glyph in [color], [size] points large. */
fun Context.symbol(
    name: String,
    size: Float,
    weight: SymbolWeight = SymbolWeight.REGULAR,
    color: (Palette) -> Int = { it.label },
) = ImageView(this).apply {
    scaleType = ImageView.ScaleType.CENTER
    setImageDrawable(Symbols.drawable(context, name, size, weight))
    themed { imageTintList = tintOf(color(it)) }
}

/** Lines of a text in the middle are of about one length, so none ends in a lone word. */
fun TextView.centered() = apply {
    gravity = Gravity.CENTER
    breakStrategy = LineBreaker.BREAK_STRATEGY_BALANCED
}

/** A file's name that may break after its marks and not in a word. */
fun breakable(name: String): String = name.replace(MARKS, "$0\u200B")

private val MARKS = Regex("[-_.](?=.)")

fun tintOf(color: Int) = android.content.res.ColorStateList.valueOf(color)

/** A symbol to press in a 48 dp target. [label] is read aloud. */
fun Context.symbolButton(
    name: String,
    size: Float,
    label: CharSequence,
    weight: SymbolWeight = SymbolWeight.MEDIUM,
    color: (Palette) -> Int = { it.label },
    onClick: (View) -> Unit,
) = symbol(name, size, weight, color).apply {
    minimumWidth = dp(48)
    minimumHeight = dp(48)
    contentDescription = label
    asButton()
    setOnClickListener(onClick)
    PressFeedback(this, 0.88f)
}

fun rounded(color: Int, radius: Float) = GradientDrawable().apply {
    setColor(color)
    cornerRadius = radius
}

/** [color] under the finger only, over what the view shows. */
fun pressable(pressed: Int, mask: GradientDrawable? = null): RippleDrawable =
    RippleDrawable(tintOf(pressed), null, mask ?: GradientDrawable().apply { setColor(-1) })

/**
 * What checks call the view in any language, `browser.newTab`: the iOS app's accessibility identifier of the same
 * control (docs/mobile-ui-checks.md).
 */
var View.checkId: String?
    get() = getTag(R.id.check_id) as? String
    set(value) = setTag(R.id.check_id, value)

/** Clips the view and its children to round corners; without [hasBottom] only to the upper ones. */
fun View.roundCorners(radius: Float, hasBottom: Boolean = true) {
    clipToOutline = true
    outlineProvider = object : ViewOutlineProvider() {
        override fun getOutline(view: View, outline: Outline) = outline.setRoundRect(
            0, 0, view.width, view.height + if (hasBottom) 0 else radius.toInt(), radius,
        )
    }
}

/** Keeps a finger from what lies behind. A screen reader does not stop at it, as it would at a button. */
fun View.blockTouches() {
    isClickable = true
    ViewCompat.setAccessibilityDelegate(
        this,
        object : AccessibilityDelegateCompat() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfoCompat) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.isClickable = false
                info.removeAction(AccessibilityActionCompat.ACTION_CLICK)
            }
        },
    )
}

/**
 * Adds [views] for a screen reader in this order. By itself Android puts the taller of two that overlap first, so a list
 * before the bar over it.
 */
fun ArrayList<View>.addForAccessibility(vararg views: View) {
    for (view in views) if (view.isVisible) {
        if (view.isImportantForAccessibility) add(view) else view.addChildrenForAccessibility(this)
    }
}

/** What only closes the thing over it is read after what is in that thing. */
fun ArrayList<View>.readLast(view: View) {
    if (remove(view)) add(view)
}

/** Reads as a button to TalkBack whatever its class is. */
fun View.asButton() {
    isClickable = true
    isFocusable = true
    ViewCompat.setAccessibilityDelegate(
        this,
        object : AccessibilityDelegateCompat() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfoCompat) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = android.widget.Button::class.java.name
            }
        },
    )
}

fun View.padding(horizontal: Int = 0, vertical: Int = 0) = setPaddingRelative(horizontal, vertical, horizontal, vertical)

val Context.activity: ComponentActivity
    get() {
        var context = this
        while (context !is ComponentActivity) context = (context as ContextWrapper).baseContext
        return context
    }
