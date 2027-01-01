package com.levochkaa.openarc.engine

import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Rect
import android.view.View

/**
 * A page the system shows in a layer of its own under the window, so its frames wait for none of the window's. The
 * window has a hole in its place, and what sees through to the page there takes a small picture of it instead.
 */
interface PageLayer {
    /** The page's place in the window. Areas and drawing are in its pixels. */
    val view: View

    /** Glass shows this part of the page. It stays true to the page until the next [onPicture], and has to be asked for again. */
    fun want(area: Rect)

    /** Draws what there is of the picture at the page's size. */
    fun draw(canvas: Canvas, paint: Paint)

    /** Where the layer shows through, somewhere in [view]; null before there is one. */
    val hole: View?

    /**
     * Puts the layer where [canvas] is now: the corner of its [hole], at its size. Nothing of it is seen on the canvas. The
     * window does this once in a frame, and [view] itself never, as glass draws that again: the system moves the layer for
     * each place it is drawn at, on threads of its own, and two at once crash Android 13.
     */
    fun place(canvas: Canvas)

    /** The picture changed. */
    var onPicture: () -> Unit
}

/** From this view's pixels to those of [ancestor]; null when it is in another tree. */
fun View.placeIn(ancestor: View): Matrix? {
    val place = Matrix()
    var view = this
    while (view !== ancestor) {
        place.postConcat(view.matrix)
        place.postTranslate(view.left.toFloat(), view.top.toFloat())
        view = view.parent as? View ?: return null
    }
    return place
}
