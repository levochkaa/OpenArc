package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.util.TypedValue
import android.view.View
import kotlin.math.roundToInt

/** The design's points are Android's dp. */
fun Context.dp(value: Float): Float = value * resources.displayMetrics.density

fun Context.dp(value: Int): Int = (value * resources.displayMetrics.density).roundToInt()

fun View.dp(value: Float): Float = context.dp(value)

fun View.dp(value: Int): Int = context.dp(value)

/** Text sizes follow the person's font size, as `TextView.setTextSize` does. */
fun Context.sp(value: Float): Float = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, value, resources.displayMetrics)

fun lerp(from: Float, to: Float, share: Float): Float = from + (to - from) * share

val View.isRtl: Boolean get() = layoutDirection == View.LAYOUT_DIRECTION_RTL
