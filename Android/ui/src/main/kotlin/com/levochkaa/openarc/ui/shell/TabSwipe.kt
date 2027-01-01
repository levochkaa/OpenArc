package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.view.Choreographer
import android.view.View
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min

/**
 * One swipe from the open tab toward another. Along the bar the page follows the finger, and past a threshold it snaps
 * into a row with the other tab's card, which the finger then carries. Up from the tab stack the page shrinks onto the
 * bar while the stack's front card comes out under the finger. The system's Back drives the first one too, when it is
 * about to close the tab.
 */
internal class TabSwipe(
    private val geometry: SwipeGeometry,
    private val kind: Kind,
    /** 1 toward the previous tab, which comes from the left; -1 toward the next. */
    val direction: Int,
    private val outgoing: PageCard,
    /** Null past either end of the row: the page only gives a little. */
    val incoming: PageCard?,
    private val dp: Float,
    private val cards: CardLayer,
    /** Over the bar. */
    private val flights: CardLayer,
    private val haptics: View,
    /** How much of the finger's way the page goes: less while the finger pulls New Tab. */
    private val give: Float = 1f,
    /** Where the swipe before this one left the page's card, which goes on from there under the finger. */
    from: CardPose? = null,
    private val onRow: () -> Unit,
) {
    enum class Kind { SIDEWAYS, UP, BACK }

    var isRow = false
        private set
    var isSettling = false
        private set

    /** The page's picture came after the swipe began. */
    fun setPicture(picture: Bitmap) {
        outgoing.picture = picture
        cards.invalidate()
    }

    // Where the finger is.
    private var travel = 0f
    private var lift = 0f
    private var fingerX = 0f
    private var fingerY = 0f
    private var startX = 0f
    private var startY = 0f

    private val follower = Follower(FOLLOW)

    /** Where the page stands beside its place. */
    val shift: Float get() = follower.position

    // Where the cards head, and where a snap between the row and the page caught them.
    private val outTarget = CardPose()
    private val inTarget = CardPose()
    private val outFrom = CardPose()
    private val inFrom = CardPose()
    private val snap = SpringValue(1f) {}

    private var lastFrame = 0L
    private var isRunning = false
    private val frame = Choreographer.FrameCallback(::step)

    /** The card another swipe has taken over. */
    private var taken: PageCard? = null

    init {
        incoming?.let { card ->
            (if (kind == Kind.UP) flights else cards).show(card)
            geometry.source(card.pose, direction)
        }
        cards.show(outgoing)
        geometry.full(outgoing.pose)
        if (kind == Kind.UP) incoming?.let { geometry.stack(it.pose, isBack = false) }
        from?.let {
            outgoing.pose.set(it)
            outFrom.set(it)
            incoming?.let { card -> inFrom.set(card.pose) }
            snap.snapTo(0f)
            snap.animateTo(1f, Spring(0.2f), threshold = 0.001f)
            start()
        }
    }

    fun move(x: Float, y: Float, dx: Float, dy: Float) {
        if (isSettling) return
        fingerX = x
        fingerY = y
        startX = x - dx
        startY = y - dy
        when (kind) {
            Kind.SIDEWAYS -> {
                val along = dx * direction
                travel = if (along < 0) -Motion.rubberBand(-along, geometry.width * 0.12f) * direction else dx * give
            }
            Kind.BACK -> {
                val along = if (incoming == null) Motion.rubberBand(dx * direction, geometry.width * 0.12f) else dx * direction
                travel = along * direction
                follower.position = travel
            }
            Kind.UP -> {
                val up = max(-dy, 0f)
                val whole = SwipeRules.UP_TRAVEL * dp
                lift = if (up <= whole) up / whole else 1 + Motion.rubberBand(up - whole, 60 * dp) / whole
            }
        }
        start()
    }

    private fun start() {
        if (isRunning) return
        isRunning = true
        lastFrame = 0
        Choreographer.getInstance().postFrameCallback(frame)
    }

    /** One frame under the finger: the page trails it a little, so the row feels like it has weight. */
    private fun step(now: Long) {
        if (!isRunning) return
        val time = if (lastFrame == 0L) 1 / 120f else min((now - lastFrame) / 1e9f, 1 / 30f)
        lastFrame = now
        if (kind == Kind.UP) stepUp(time) else stepSideways(time)
        cards.invalidate()
        flights.invalidate()
        Choreographer.getInstance().postFrameCallback(frame)
    }

    private fun stepSideways(time: Float) {
        if (kind == Kind.SIDEWAYS) follower.step(travel, time)
        val now = follower.position
        val along = now * direction
        val isBack = kind == Kind.BACK
        val threshold = (if (isBack) SwipeRules.BACK_THRESHOLD else SwipeRules.ROW_THRESHOLD) * dp
        val isRow = incoming != null && along >= threshold
        if (isRow != this.isRow) {
            this.isRow = isRow
            outFrom.set(outgoing.pose)
            incoming?.let { inFrom.set(it.pose) }
            if (isRow) inFrom.alpha = 1f
            snap.snapTo(0f)
            snap.animateTo(1f, Spring(if (isBack) 0.25f else 0.3f), threshold = 0.001f)
            Haptics.light(haptics)
            onRow()
        }
        if (isRow) {
            geometry.row(outTarget, inTarget, now, direction, if (isBack) SwipeRules.BACK_TRAIL else 0f)
        } else {
            val shift = if (isBack) max(along, 0f) * SwipeRules.BACK_RESISTANCE * direction else now
            geometry.full(outTarget, shift, if (isBack) max(along, 0f) / (20 * dp) else abs(now) / threshold)
            geometry.source(inTarget, direction)
        }
        outgoing.pose.blend(outFrom, outTarget, snap.value)
        incoming?.pose?.blend(inFrom, inTarget, snap.value)
    }

    private fun stepUp(time: Float) {
        geometry.lifted(outTarget, lift)
        outgoing.pose.blend(outFrom, outTarget, snap.value)
        val card = incoming ?: return
        geometry.pulled(inTarget, min(lift, 1f), fingerX, fingerY, startX, startY)
        val pose = card.pose
        // The pulled card trails the finger.
        pose.blend(pose, inTarget, 1 - exp(-time / PULL_LAG))
    }

    /** Whether a swipe let go here moves to the other tab. Velocities are pixels a second. */
    fun lands(dx: Float, dy: Float, velocityX: Float, velocityY: Float): Boolean = incoming != null && when (kind) {
        Kind.UP -> SwipeRules.landsUp(-dy / dp, velocityY / dp)
        else -> SwipeRules.landsSideways(dx * direction / dp, velocityX * direction / dp, geometry.width / dp)
    }

    /**
     * The other tab's card grows to the screen. Toward the previous tab the row carries the page off to the right;
     * otherwise it drops into the stack over the bar, onto the card it now is there ([isBackCard]) or, where the stack
     * does not show it ([staysHidden]), out of sight.
     */
    fun land(isBackCard: Boolean, staysHidden: Boolean, onEnd: () -> Unit) {
        val card = incoming ?: return cancel(onEnd)
        val dropsIntoStack = kind == Kind.UP || direction < 0
        capture()
        flights.remove(card)
        cards.show(card)
        geometry.full(inTarget)
        inFrom.alpha = 1f
        val leaves: Boolean
        if (dropsIntoStack) {
            cards.remove(outgoing)
            flights.show(outgoing)
            geometry.stack(outTarget, isBackCard, alpha = if (staysHidden) 0f else 1f)
            leaves = false
        } else {
            geometry.gone(outTarget)
            leaves = true
            // Gone within a couple of frames, so the other tab grows over the backdrop and not over this page.
            animate(0.05f, Curves.easeIn) { if (outgoing !== taken) outgoing.pose.blend(outFrom, outTarget, it) }
        }
        settle(Spring(if (kind == Kind.UP) 0.3f else 0.2f), onEnd) { share ->
            if (card !== taken) card.pose.blend(inFrom, inTarget, share)
            if (!leaves) outgoing.pose.blend(outFrom, outTarget, share)
        }
    }

    /** The page grows back and the other tab's card goes where it came from. */
    fun cancel(onEnd: () -> Unit) {
        capture()
        geometry.full(outTarget)
        if (kind == Kind.UP) geometry.stack(inTarget, isBack = false) else geometry.source(inTarget, direction)
        if (kind != Kind.UP && !isRow) inTarget.alpha = 0f
        val spring = when {
            kind == Kind.UP -> Spring(0.3f, 0.15f)
            incoming == null -> Spring(0.28f, 0.1f)
            else -> Spring(0.32f, 0.15f)
        }
        settle(spring, onEnd) { share ->
            if (outgoing !== taken) outgoing.pose.blend(outFrom, outTarget, share)
            incoming?.pose?.blend(inFrom, inTarget, share)
        }
    }

    private fun capture() {
        isSettling = true
        isRunning = false
        snap.stop()
        Choreographer.getInstance().removeFrameCallback(frame)
        outFrom.set(outgoing.pose)
        incoming?.let { inFrom.set(it.pose) }
    }

    private var settling: SpringValue? = null

    private fun settle(spring: Spring, onEnd: () -> Unit, place: (Float) -> Unit) {
        val share = SpringValue(0f) {
            place(it)
            cards.invalidate()
            flights.invalidate()
        }
        settling = share
        share.animateTo(1f, spring, threshold = 0.0005f, onEnd = onEnd)
    }

    /** Ends at once, as when the window changes its size under it. */
    fun abandon() {
        capture()
        settling?.stop()
    }

    /**
     * The next swipe begins while the cards are on their way: it takes the page's card, [keepsIncoming] telling which,
     * and the other one goes on by itself.
     */
    fun handOver(keepsIncoming: Boolean): PageCard? {
        val card = (if (keepsIncoming) incoming else outgoing) ?: return null
        taken = card
        cards.remove(card)
        flights.remove(card)
        return card
    }

    /** Takes off what is left after [handOver]. */
    fun clearRest() {
        for (card in listOfNotNull(outgoing, incoming)) {
            if (card === taken) continue
            cards.remove(card)
            flights.remove(card)
        }
    }

    /** Takes the cards off the screen, the other tab's only when [keepsIncoming] is false. */
    fun clear(keepsIncoming: Boolean) {
        cards.remove(outgoing)
        flights.remove(outgoing)
        val card = incoming ?: return
        flights.remove(card)
        if (!keepsIncoming) cards.remove(card)
    }

    private companion object {
        /** Per second: how closely the page follows a finger along the bar. */
        const val FOLLOW = 14f
        const val PULL_LAG = 0.12f
    }
}
