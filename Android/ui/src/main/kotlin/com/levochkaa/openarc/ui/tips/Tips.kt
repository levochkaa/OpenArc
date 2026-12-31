package com.levochkaa.openarc.ui.tips

import android.content.SharedPreferences
import android.graphics.Rect
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import androidx.core.content.edit
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.shell.BarView
import com.levochkaa.openarc.ui.shell.FloatingBarLayout
import kotlin.math.roundToInt

/** What teaches the bar's gestures, each shown once, in this order. */
internal enum class Tip(
    val title: Int,
    /** The line under the title; its argument is where [symbol] shows. */
    val subtitle: Int,
    val symbol: String?,
    val target: Target,
) {
    SWITCH(R.string.oa_swipe_the_bar_to_switch_tabs, R.string.oa_swipe_the_arg_sideways_for_your_last_tab, "plus", Target.NEW_TAB),
    SEARCH(R.string.oa_search_from_anywhere, R.string.oa_swipe_up_on_the_bar_or_tap_the_arg, "plus", Target.NEW_TAB),
    PIN(R.string.oa_pin_your_favorite_sites_for_quick_access, R.string.oa_tap_the_arg_to_pin_the_page, "pin", Target.MORE),
    VOICE(R.string.oa_ask_about_the_page_out_loud, R.string.oa_hold_the_arg_and_speak, "plus", Target.NEW_TAB),

    /** The system's Back does what a swipe from the page's edge does elsewhere. */
    BACK(R.string.oa_back_from_anywhere, R.string.oa_swipe_in_from_either_side_of_the_screen_or_press_back, null, Target.EDGE),
    SPACES(R.string.oa_switch_between_your_spaces, R.string.oa_hold_the_arg_to_see_every_space, "square.on.square", Target.TAB_STACK),
    ;

    /** What gets the ring and the glow; the window's edge has only the glow. */
    enum class Target { NEW_TAB, MORE, TAB_STACK, EDGE }

    companion object {
        /** Pages that finish loading between one tip and the next. */
        const val PAGES_BETWEEN = 2

        /** The tip due after [shown] of them and [pages] loaded pages since the last one closed. */
        fun next(shown: Int, pages: Int): Tip? = if (pages >= PAGES_BETWEEN) entries.getOrNull(shown) else null
    }
}

/** A window's tips: the next one after a page has loaded, gone as soon as the person does anything else. */
internal class Tips(
    private val preferences: SharedPreferences,
    private val layer: FrameLayout,
    private val bar: BarView,
    /** The tab whose web page is in front, with the whole bar under it and nothing open; null at any other time. */
    private val page: () -> String?,
) {
    private var pages = Tip.PAGES_BETWEEN
    private var shown: TipView? = null
    private var shownOver: String? = null

    /** While a tip shows, every frame looks whether it still belongs there. */
    private val follow = ViewTreeObserver.OnPreDrawListener {
        if (page() != shownOver) close() else place()
        true
    }

    fun pageLoaded() {
        if (shown != null) return
        pages++
        val count = preferences.getInt(SHOWN, 0)
        val tip = Tip.next(count, pages) ?: return
        shownOver = page() ?: return
        preferences.edit { putInt(SHOWN, count + 1) }
        val view = TipView(layer.context, tip, ::close)
        shown = view
        layer.addView(view.glow, layer.indexOfChild(bar), frame())
        // Over the bar's material and under its first control.
        bar.addView(view.barGlow, 1)
        layer.addView(view, layer.indexOfChild(bar) + 1, frame())
        place()
        layer.viewTreeObserver.addOnPreDrawListener(follow)
        view.present()
    }

    private val capsule = Rect()

    private fun place() {
        val view = shown ?: return
        val left = bar.left
        val top = (bar.top + bar.translationY).roundToInt()
        bar.capsule(capsule)
        capsule.offset(left, top)
        fun radius(docked: Float) = bar.dp(if (bar.isFloating) FloatingBarLayout.SIDE / 2 else docked)
        val target = when (view.tip.target) {
            Tip.Target.NEW_TAB ->
                if (bar.hasAddress) around(bar.newTab.left + bar.newTab.width / 2 + left, capsule.centerY(), radius(BarView.ROUND_SIDE / 2)) else capsule
            Tip.Target.MORE -> around(bar.more.left + bar.more.width / 2 + left, capsule.centerY(), radius(BarView.ROUND_SIDE / 2))
            Tip.Target.TAB_STACK -> around(bar.tabStack.left + bar.tabStack.width / 2 + left, capsule.centerY(), radius(26f))
            Tip.Target.EDGE -> null
        }
        view.place(target, capsule.centerY(), Rect(left, top, left + bar.width, top + bar.height), bar.isFloating)
    }

    private fun around(x: Int, y: Int, radius: Float) = radius.roundToInt().let { Rect(x - it, y - it, x + it, y + it) }

    private fun close() {
        val view = shown ?: return
        shown = null
        shownOver = null
        pages = 0
        // The observer of a view that left the window is another one.
        layer.viewTreeObserver.removeOnPreDrawListener(follow)
        view.dismiss()
    }

    private companion object {
        const val SHOWN = "BrowserMobileTips.shown"
    }
}
