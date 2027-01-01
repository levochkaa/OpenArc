package com.levochkaa.openarc.ui.switcher

import android.graphics.Rect
import android.os.Bundle
import android.view.KeyEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.widget.Button
import android.widget.GridView
import android.widget.HorizontalScrollView
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import androidx.customview.widget.ExploreByTouchHelper
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.isRtl

/** The cards for a screen reader and the keyboard: each is a button that reads its title, with Close Tab as its action. */
internal class TabAccess(private val switcher: TabSwitcher) : ExploreByTouchHelper(switcher) {
    private val bounds = Rect()

    /** One place toward the right of the window. */
    private val forward: Int get() = if (switcher.isRtl) -1 else 1

    private fun card(number: Int): TabCard? = switcher.tabs.firstOrNull { it.number == number }

    fun isFocused(card: TabCard): Boolean = card.number == keyboardFocusedVirtualViewId && switcher.isFocused && !switcher.isInTouchMode

    override fun getVirtualViewAt(x: Float, y: Float): Int = switcher.cardAt(x, y)?.number ?: HOST_ID

    override fun getVisibleVirtualViews(ids: MutableList<Int>) {
        for ((index, card) in switcher.tabs.withIndex()) {
            switcher.bounds(card, bounds)
            if (switcher.isInReach(index) && bounds.intersect(0, 0, switcher.width, switcher.height)) ids += card.number
        }
    }

    override fun onPopulateNodeForVirtualView(number: Int, node: AccessibilityNodeInfoCompat) {
        val card = card(number)
        if (card == null) {
            // It closed after the list was read.
            node.contentDescription = ""
            @Suppress("DEPRECATION")
            node.setBoundsInParent(Rect(0, 0, 1, 1))
            return
        }
        val context = switcher.context
        node.className = Button::class.java.name
        node.uniqueId = "browser.tabCard.${card.id}"
        node.contentDescription =
            if (card.entry.isPrivate) context.getString(R.string.oa_arg_incognito, card.entry.title) else card.entry.title
        if (card.entry.isPinned) node.stateDescription = context.getString(R.string.oa_pinned)
        node.isFocusable = true
        node.addAction(AccessibilityActionCompat.ACTION_CLICK)
        if (switcher.isGrid) node.addAction(AccessibilityActionCompat.ACTION_LONG_CLICK)
        node.addAction(AccessibilityActionCompat(R.id.tab_close, context.getString(R.string.oa_close_tab)))
        if (switcher.canMove(card, -forward)) node.addAction(AccessibilityActionCompat(R.id.tab_move_left, context.getString(R.string.oa_move_left)))
        if (switcher.canMove(card, forward)) node.addAction(AccessibilityActionCompat(R.id.tab_move_right, context.getString(R.string.oa_move_right)))
        switcher.bounds(card, bounds)
        @Suppress("DEPRECATION") // The helper asks for them in the parent.
        node.setBoundsInParent(bounds)
    }

    override fun onPopulateNodeForHost(node: AccessibilityNodeInfoCompat) {
        if (switcher.canScroll(1)) node.addAction(AccessibilityActionCompat.ACTION_SCROLL_FORWARD)
        if (switcher.canScroll(-1)) node.addAction(AccessibilityActionCompat.ACTION_SCROLL_BACKWARD)
        node.isScrollable = switcher.canScroll(1) || switcher.canScroll(-1)
        // TalkBack scrolls on to the cards out of view only in what it knows for a list.
        node.className = if (switcher.isGrid) GridView::class.java.name else HorizontalScrollView::class.java.name
    }

    override fun onPerformActionForVirtualView(number: Int, action: Int, arguments: Bundle?): Boolean {
        val card = card(number)?.takeIf { switcher.takesTouches } ?: return false
        when (action) {
            AccessibilityNodeInfoCompat.ACTION_CLICK -> switcher.close(card.id)
            AccessibilityNodeInfoCompat.ACTION_LONG_CLICK -> if (switcher.isGrid) switcher.showMenu(card) else return false
            R.id.tab_close -> switcher.requestClose(card.id)
            R.id.tab_move_left -> return switcher.moveBy(card, -forward)
            R.id.tab_move_right -> return switcher.moveBy(card, forward)
            else -> return false
        }
        return true
    }

    override fun onVirtualViewKeyboardFocusChanged(number: Int, hasFocus: Boolean) {
        if (hasFocus) switcher.tabs.indexOfFirst { it.number == number }.takeIf { it >= 0 }?.let(switcher::reveal)
        switcher.changed()
    }

    /** The scroll came to rest: other cards are in view now. */
    fun scrolled() {
        invalidateRoot()
        switcher.sendAccessibilityEvent(AccessibilityEvent.TYPE_VIEW_SCROLLED)
    }

    /** Arrows go from card to card, also to the ones out of view. */
    fun onKey(event: KeyEvent): Boolean {
        val focused = switcher.tabs.indexOfFirst { it.number == keyboardFocusedVirtualViewId }
        val isDown = event.action == KeyEvent.ACTION_DOWN
        val by = when (event.keyCode) {
            KeyEvent.KEYCODE_DPAD_LEFT -> -forward
            KeyEvent.KEYCODE_DPAD_RIGHT -> forward
            KeyEvent.KEYCODE_DPAD_UP -> if (switcher.isGrid) -switcher.grid.columns else return false
            KeyEvent.KEYCODE_DPAD_DOWN -> if (switcher.isGrid) switcher.grid.columns else return false
            KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_FORWARD_DEL -> {
                val card = switcher.tabs.getOrNull(focused) ?: return false
                if (isDown && event.repeatCount == 0) {
                    switcher.requestClose(card.id)
                    // The one that takes its place goes on.
                    switcher.tabs.getOrNull(focused.coerceAtMost(switcher.tabs.lastIndex))?.let { requestKeyboardFocusForVirtualView(it.number) }
                }
                return true
            }
            KeyEvent.KEYCODE_MENU -> {
                val card = switcher.tabs.getOrNull(focused)?.takeIf { switcher.isGrid } ?: return false
                if (isDown && event.repeatCount == 0) switcher.showMenu(card)
                return true
            }
            else -> return false
        }
        if (event.hasNoModifiers().not()) return false
        val next = if (focused < 0) switcher.focusedIndex() else focused + by
        // Past the first and the last card the focus may leave for the bar.
        val card = switcher.tabs.getOrNull(next) ?: return false
        if (isDown) requestKeyboardFocusForVirtualView(card.number)
        return true
    }
}
