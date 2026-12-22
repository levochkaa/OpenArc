package com.levochkaa.openarc.ui.spaces

import android.view.View
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** Runs [work] while the view is in a window, and again when it comes back to one. */
internal fun View.whileAttached(work: suspend CoroutineScope.() -> Unit) {
    val listener = object : View.OnAttachStateChangeListener {
        private var scope: CoroutineScope? = null

        override fun onViewAttachedToWindow(view: View) {
            scope = MainScope().also { it.launch(block = work) }
        }

        override fun onViewDetachedFromWindow(view: View) {
            scope?.cancel()
        }
    }
    addOnAttachStateChangeListener(listener)
    if (isAttachedToWindow) listener.onViewAttachedToWindow(this)
}
