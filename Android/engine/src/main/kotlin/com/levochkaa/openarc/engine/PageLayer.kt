package com.levochkaa.openarc.engine

import android.graphics.Canvas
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

    /** The picture changed. */
    var onPicture: () -> Unit
}
