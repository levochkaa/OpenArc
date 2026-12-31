package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.graphics.RectF
import android.view.View
import android.view.ViewGroup

/**
 * What rises out of the bar: search and the page menu. The shell owns the glass under it, its frame, the drag and the
 * page behind; the panel is only the contents, on a clear background, laid out from the top of [view]. The glass takes
 * part in nested scrolling, so a list at its top moves the panel by itself.
 */
interface BarPanel {
    val view: View

    /** New Tab's capsule as it stands in the bar, in [view]'s pixels with the panel closed; set before each opening. */
    fun setCapsule(frame: RectF, isBarDark: Boolean)

    /** The bar moved under the open panel, as on a turned or unfolded screen: the capsule closes to its new place. */
    fun moveCapsule(frame: RectF) {}

    /**
     * What the panel grows out of, set before [setCapsule]. On the floating bar the capsule [isBare]: it is the glass
     * itself. [title] is the address it shows in place of the plus, with a lock where it [isInsecure].
     */
    fun setSource(isBare: Boolean, title: String?, isInsecure: Boolean) {}

    /** How far the plus is from the middle of the closed capsule, in pixels. */
    fun setPlusShift(shift: Float) {}

    /**
     * How far the capsule has come off the floating bar's glass to its place in the panel, [seat] 0 to 1, and how much of
     * the panel's own [glass] shows. Runs before [setShare].
     */
    fun setLift(seat: Float, glass: Float) {}

    /** The capsule's middle from [view]'s top as it stands now; null where nothing goes along with it. */
    val capsuleMiddle: Float? get() = null

    /** The bar turned light or dark under the panel. */
    fun setBarDark(isDark: Boolean)

    /**
     * 0: only the capsule, in the bar's place at the panel's top; 1: the open panel. Runs every frame of the motion and
     * under a finger, so move and fade here and do not lay out.
     */
    fun setShare(share: Float)

    /** Whether a drag from this point of [view] moves the panel and not something in it. */
    fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean): Boolean

    /** The panel is gone: end what still runs in it. */
    fun onClosed()
}

/** What the search panel asks for; the shell sets it. */
interface SearchHost {
    fun submit(text: String, isPrivate: Boolean)

    /** An id of `Workspace.searchCandidates`. */
    fun openCandidate(id: String)

    fun startChat(question: String)

    /** The field became private, or ordinary again. */
    fun onIncognito() {}
}

/** What the shell lends the tab switcher to fly the page and the cards between the row and the bar's tab stack. */
interface SwitcherStage {
    /** Over the bar, the size of the window. */
    val flights: ViewGroup

    /** The page as it shows now, the size of the window or smaller by a whole share; null for a page never drawn. */
    val pagePicture: Bitmap?

    /** The bar is out of sight while the page follows the fingers. */
    val isBarHidden: Boolean get() = false

    /** The stack's front card (0) and back card (1), in the window. */
    fun stackCard(slot: Int): StackPose

    /** While a flying card stands in for one of the stack's. */
    fun hideStackCards(front: Boolean, back: Boolean)

    /** 0: the page's controls, 1: Spaces, New Tab and Settings. The material fades only over the row of cards. */
    fun setBarShare(share: Float, keepsMaterial: Boolean)

    /** The switcher is on its way back to this tab; the page's colors come with it. */
    fun willLand(tabId: String?)

    /** The person closed a tab in the switcher; [isArchived] when it was a regular one with a page. */
    fun didCloseTab(isArchived: Boolean) {}

    /** The switcher left the screen and the selected page shows. */
    fun didClose()
}

/** Where a card is: its middle in pixels, its size and its turn in degrees. */
class StackPose(val x: Float, val y: Float, val width: Float, val height: Float, val angle: Float, val radius: Float)
