package com.levochkaa.openarc.engine.chromium

import android.animation.ObjectAnimator
import android.graphics.Bitmap
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import com.levochkaa.openarc.bridge.PageBridge
import com.levochkaa.openarc.engine.LinkPreview
import com.levochkaa.openarc.engine.page.OtherApps
import java.util.concurrent.CompletableFuture
import org.chromium.chrome.browser.content.WebContentsFactory
import org.chromium.chrome.browser.profiles.Profile
import org.chromium.chrome.browser.tab.Tab
import org.chromium.chrome.browser.tab.TabLaunchType
import org.chromium.chrome.browser.tabmodel.TabCreator
import org.chromium.components.thinwebview.ThinWebView
import org.chromium.components.thinwebview.ThinWebViewAttachParams
import org.chromium.components.thinwebview.ThinWebViewConstraints
import org.chromium.components.thinwebview.ThinWebViewFactory
import org.chromium.content_public.browser.LoadUrlParams
import org.chromium.content_public.browser.NavigationHandle
import org.chromium.content_public.browser.WebContents
import org.chromium.content_public.browser.WebContentsObserver
import org.chromium.ui.base.WindowAndroid

/**
 * A tab of Chrome's that is in no list of tabs yet, so no extension hears of it, drawn by a compositor of its own. Until
 * the browser takes it, it makes no sound, asks for nothing, opens no windows and downloads nothing. It is a tab from
 * the start because Chromium sets up filling in forms before a page loads or not at all.
 */
internal class ChromiumLinkPreview private constructor(
    private val owner: ChromiumPageEngine,
    private val window: WindowAndroid,
    contents: WebContents,
    internal val tab: Tab,
    private val joins: CompletableFuture<Boolean>,
    val url: String,
    val isPrivate: Boolean,
) : LinkPreview {
    private var picture: ThinWebView? = makePicture(asksPermissions = false)

    /** The page's document arrived and is not an error. */
    private var hasDocument = false
    private var hasPainted = false
    private var isOver = false

    private val observer = object : WebContentsObserver(contents) {
        override fun didFinishNavigationInPrimaryMainFrame(navigation: NavigationHandle) {
            if (navigation.hasCommitted()) hasDocument = !navigation.isErrorPage
        }

        override fun didFirstVisuallyNonEmptyPaint() {
            hasPainted = true
            // The view hands its opacity to the one with the picture, which only a call of `setAlpha` reaches.
            picture?.let { ObjectAnimator.ofFloat(it.view, View.ALPHA, HIDDEN, 1f).setDuration(150).start() }
        }

        override fun primaryMainFrameRenderProcessGone(terminationStatus: Int) {
            hasDocument = false
        }
    }

    override val view: View = checkNotNull(picture).view.apply {
        alpha = HIDDEN
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        (this as ViewGroup).descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
    }

    init {
        contents.isAudioMuted = true
        PageBridge.connect(contents, object : PageBridge.Client {
            override fun onMessage(message: String) = Unit

            override fun onDocument(url: String, pageUrl: String, isMainFrame: Boolean): String? =
                owner.engine.rules.hidingScript(url, pageUrl, isMainFrame)
        })
        // Chrome keeps the page of a tab awake then, though the tab is not on screen.
        tab.startOffscreenRendering()
        checkNotNull(picture).attach(contents)
    }

    /** Once the engine knows the tab for a preview's, so that nothing of the page's gets past. */
    fun load() {
        tab.loadUrl(LoadUrlParams(url))
    }

    /** Its own window: the activity's belongs to the compositor of the tabs. */
    private fun makePicture(asksPermissions: Boolean): ThinWebView = ThinWebViewFactory.create(
        owner.activity, ThinWebViewConstraints().apply { supportsOpacity = true }, checkNotNull(window.intentRequestTracker),
        asksPermissions,
    )

    /** The delegate stays the tab's: Chromium takes any tab's for one of its own class. */
    private fun ThinWebView.attach(contents: WebContents) =
        attachWebContents(contents, checkNotNull(tab.contentView), ThinWebViewAttachParams.Builder().build())

    /** Whether the preview goes nowhere from here: to another app, or to a site that opens in a private tab only. */
    fun refusesNavigation(url: String): Boolean =
        OtherApps.matches(url) || !isPrivate && owner.engine.opensPrivately(url)

    override fun picture(): Bitmap? {
        if (!hasDocument || !hasPainted) return null
        return (picture?.view as? ViewGroup)?.descendant<TextureView>()?.takeIf { it.isAvailable }?.bitmap
    }

    override fun keep(open: () -> Unit) = owner.keepPreview(this, open)

    /** Puts the tab among the others. Null when it has nothing worth keeping. */
    fun join(): Tab? {
        val contents = tab.webContents.takeIf { hasDocument && !isOver } ?: return null
        isOver = true
        observer.observe(null)
        dropPicture()
        // Chromium marked the page as one that never asks for permissions, and only another picture takes that back.
        makePicture(asksPermissions = true).run {
            attach(contents)
            destroy()
        }
        contents.isAudioMuted = false
        tab.stopOffscreenRendering()
        tab.updateAttachment(window, null)
        owner.onPreviewOver(this)
        joins.complete(true)
        return tab
    }

    override fun close() {
        if (isOver) return
        isOver = true
        observer.observe(null)
        dropPicture()
        tab.destroy()
        owner.onPreviewOver(this)
    }

    private fun dropPicture() {
        picture?.destroy()
        picture = null
    }

    companion object {
        /** Android makes no picture for a view with no opacity at all, and Chromium would have nowhere to draw. */
        private const val HIDDEN = 0.01f

        /** [profile] and [creator] are the ones of the page the link is on. */
        fun make(
            owner: ChromiumPageEngine, window: WindowAndroid, creator: TabCreator, profile: Profile, url: String, isPrivate: Boolean,
        ): ChromiumLinkPreview? {
            // With a process already, as a page's own window has, or Chrome would load the tab only once it is chosen.
            val contents = WebContentsFactory.createWebContents(profile, true, true)
            val joins = CompletableFuture<Boolean>()
            val tab = creator.createTabWithWebContents(null, false, contents, TabLaunchType.FROM_LONGPRESS_BACKGROUND, joins)
            if (tab == null) {
                contents.destroy()
                return null
            }
            return ChromiumLinkPreview(owner, window, contents, tab, joins, url, isPrivate)
        }
    }
}
