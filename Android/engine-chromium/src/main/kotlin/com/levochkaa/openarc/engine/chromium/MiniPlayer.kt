package com.levochkaa.openarc.engine.chromium

import android.app.PictureInPictureParams
import android.os.Build
import android.os.SystemClock
import android.util.Rational
import com.levochkaa.openarc.bridge.PageBridge
import org.chromium.chrome.browser.ZoomController
import org.chromium.chrome.browser.media.PictureInPicture
import org.chromium.content_public.browser.MediaSession
import org.chromium.content_public.browser.MediaSessionObserver
import org.chromium.content_public.browser.WebContents
import org.chromium.content_public.browser.WebContentsObserver

/**
 * A video goes on in a small window when the person leaves the app while it plays in its place on the page. The window
 * is the browser's own, so the video fills the page for as long as it is small. A video in fullscreen is Chromium's:
 * its FullscreenVideoPictureInPictureController does the same for it.
 */
internal class MiniPlayer(private val activity: ChromiumActivity) {
    /** What plays in a page. Kept for every page: a video may go on while another tab is open. */
    private inner class Watch(private val contents: WebContents) : WebContentsObserver(contents) {
        /** Players with a picture that play now, by Chromium's number. */
        private val videos = HashSet<Int>()

        /** Sound plays: a video without it is part of the page's looks. */
        private var isAudible = false
        private var session: MediaSessionObserver? = null

        val isPlaying get() = videos.isNotEmpty() && isAudible

        override fun mediaStartedPlaying(id: Int, hasAudio: Boolean, hasVideo: Boolean) {
            if (hasVideo) videos += id
            observeSession()
            update()
        }

        override fun mediaStoppedPlaying(id: Int) {
            videos -= id
            update()
        }

        /** Chromium takes its own offer back when a video leaves fullscreen, and ours with it. */
        override fun hasEffectivelyFullscreenVideoChange(isFullscreen: Boolean) {
            if (contents !== this@MiniPlayer.contents) return
            isOffered = false
            activity.window.decorView.post(::update)
            if (isFullscreen) activity.window.decorView.postDelayed(::fit, FIT_TIME)
        }

        override fun webContentsDestroyed() {
            session?.stopObserving()
            watches -= contents
        }

        private fun observeSession() {
            if (session != null) return
            val found = MediaSession.fromWebContents(contents) ?: return
            session = object : MediaSessionObserver(found) {
                override fun mediaSessionStateChanged(isControllable: Boolean, isSuspended: Boolean) {
                    isAudible = isControllable && !isSuspended
                    update()
                }

                override fun mediaSessionDestroyed() {
                    session = null
                    isAudible = false
                    update()
                }
            }
        }
    }

    private val watches = HashMap<WebContents, Watch>()

    /** The page on the screen. */
    private var contents: WebContents? = null

    /** The page whose video fills it because the window is small. */
    private var alone: WebContents? = null

    /** The person had not zoomed into it. */
    private var isAloneWhole = false
    private var isOffered = false

    /** Nothing of the browser's covers the page. */
    var isAllowed = true
        set(value) {
            if (field == value) return
            field = value
            update()
        }
    private var ownLaunch = -LAUNCH_TIME

    private val canEnter: Boolean
        get() {
            val contents = contents?.takeIf { !it.isDestroyed } ?: return false
            return isAllowed && watches[contents]?.isPlaying == true && !contents.hasActiveEffectivelyFullscreenVideo() &&
                PictureInPicture.isEnabled(activity)
        }

    fun watch(contents: WebContents) {
        if (contents !in watches) watches[contents] = Watch(contents)
    }

    fun show(contents: WebContents?) {
        this.contents = contents
        update()
    }

    /** From Android 13 the system makes the window small by itself, in one movement with the way home. */
    private fun update() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val isOffered = canEnter
        if (isOffered == this.isOffered || alone != null) return
        this.isOffered = isOffered
        // Fullscreen is Chromium's to offer.
        if (!isOffered && contents?.isDestroyed == false && contents?.hasActiveEffectivelyFullscreenVideo() == true) return
        set(PictureInPictureParams.Builder().setAspectRatio(USUAL).setAutoEnterEnabled(isOffered))
    }

    /** The window takes the video's own shape. */
    private fun fit() {
        val size = contents?.takeIf { !it.isDestroyed }?.fullscreenVideoSize ?: return
        if (size.isEmpty) return
        val ratio = Rational(size.width(), size.height())
        val shape = if (ratio.toFloat() > WIDEST.toFloat()) WIDEST else if (ratio.toFloat() < TALLEST.toFloat()) TALLEST else ratio
        val builder = PictureInPictureParams.Builder().setAspectRatio(shape)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) builder.setAutoEnterEnabled(PictureInPicture.isEnabled(activity))
        set(builder)
    }

    private fun set(builder: PictureInPictureParams.Builder) {
        try {
            activity.setPictureInPictureParams(builder.build())
        } catch (_: IllegalStateException) {
            // The device has no small windows.
        }
    }

    /** The app starts another screen: that is not the person leaving it. */
    fun launches() {
        ownLaunch = SystemClock.uptimeMillis()
    }

    fun leave() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU || activity.isInPictureInPictureMode || !canEnter) return
        if (SystemClock.uptimeMillis() - ownLaunch < LAUNCH_TIME) return
        try {
            activity.enterPictureInPictureMode(PictureInPictureParams.Builder().setAspectRatio(USUAL).build())
        } catch (_: IllegalStateException) {
            // Another window of the app is small already, or the device has none.
        }
    }

    fun modeChanged(isSmall: Boolean) {
        val contents = contents?.takeIf { !it.isDestroyed }
        if (isSmall) {
            if (contents == null || contents.hasActiveEffectivelyFullscreenVideo()) return
            alone = contents
            isAloneWhole = !contents.isZoomedIn
            PageBridge.showVideoAlone(contents, true)
        } else {
            alone?.takeIf { !it.isDestroyed }?.let {
                PageBridge.showVideoAlone(it, false)
                if (isAloneWhole) for (time in WHOLE_TIMES) activity.window.decorView.postDelayed({ showWhole(it) }, time)
            }
            alone = null
            isOffered = false
            update()
        }
    }

    /** A page wider than the small window comes back zoomed in, and Chromium keeps that over a reload. */
    private fun showWhole(contents: WebContents) {
        if (contents.isDestroyed || alone != null || !contents.isZoomedIn) return
        ZoomController.zoomResetVisual(contents)
    }

    private companion object {
        val USUAL = Rational(16, 9)

        /** What Android takes. */
        val WIDEST = Rational(239, 100)
        val TALLEST = Rational(100, 239)

        /** Chromium offers the window half a second into fullscreen, with no shape for it. */
        const val FIT_TIME = 700L
        const val LAUNCH_TIME = 1_000L

        /** The page lays itself out again in steps: the window grows, then the video leaves fullscreen. */
        val WHOLE_TIMES = longArrayOf(150, 400, 800)
    }
}
