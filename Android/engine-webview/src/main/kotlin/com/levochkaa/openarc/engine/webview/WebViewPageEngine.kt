package com.levochkaa.openarc.engine.webview

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.net.Uri
import android.print.PrintManager
import android.view.View
import android.webkit.WebChromeClient
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult
import androidx.core.graphics.createBitmap
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.PageText
import com.levochkaa.openarc.engine.fillStrip
import com.levochkaa.openarc.engine.page.PageQuestions
import com.levochkaa.openarc.engine.page.PageTools
import com.levochkaa.openarc.engine.page.displayOrigin
import java.util.UUID
import kotlin.math.roundToInt
import uniffi.openarc_core.coreFaviconRankedUrls

/** One window's pages, each a WebView in [view]. */
internal class WebViewPageEngine(val engine: WebViewEngine, val activity: Activity) : PageEngine {
    private class PendingPermission(
        val request: PagePermissionRequest,
        /** WebView's own request, which it may take back. */
        val source: Any,
        val origin: String,
        /** Allowed for good before, so not asked now. */
        val known: Set<PagePermission>,
        val finish: (Set<PagePermission>) -> Unit,
    )

    override val view = PageHost(activity)
    override var listener: PageEngine.Listener? = null

    val tools = PageTools(
        engine.scripts,
        ::evaluate,
        { id, change -> pages[id]?.update(change) },
    )

    val questions = PageQuestions(
        activity,
        engine.texts,
        object : PageQuestions.Owner {
            override val listener get() = this@WebViewPageEngine.listener
            override val appLinks get() = engine.appLinks

            override fun isSelected(pageId: String) = selected?.id == pageId

            override fun follow(id: String, url: String) = load(id, url)
        },
    )

    private val pages = LinkedHashMap<String, WebPage>()
    private var selected: WebPage? = null
    var isDesktopByDefault = false
        private set
    private val pendingPermissions = HashMap<String, PendingPermission>()
    private var finding: WebView? = null
    private var fullscreen: Pair<WebPage, WebChromeClient.CustomViewCallback>? = null
    private var maximumInsets = PageInsets()
    private var onFiles: ((Array<Uri>?) -> Unit)? = null
    private val fileChooser: ActivityResultLauncher<Intent>? = (activity as? ComponentActivity)
        ?.activityResultRegistry?.register("openarc-files-${UUID.randomUUID()}", StartActivityForResult()) { result ->
            onFiles?.invoke(WebChromeClient.FileChooserParams.parseResult(result.resultCode, result.data))
            onFiles = null
        }

    /** What the bars cover at the bottom at most; the document ends above it. */
    val bottomInset get() = maxOf(maximumInsets.bottom, view.insets.bottom)

    fun evaluate(id: String, script: String, onResult: (String?) -> Unit) =
        pages[id]?.evaluate(script, onResult) ?: onResult(null)

    fun isSelected(page: WebPage) = selected === page

    fun emit(page: WebPage) {
        if (pages[page.id] === page) listener?.onState(page.id, page.state)
    }

    // Pages

    override fun createPage(id: String, url: String, isPrivate: Boolean) {
        if (id in pages) return
        val page = WebPage(this, id, isPrivate, url)
        pages[id] = page
        page.load(url)
    }

    override fun restorePage(id: String, url: String, title: String, state: ByteArray?) {
        if (id in pages) return
        val page = WebPage(this, id, isPrivate = false, url, title, state)
        pages[id] = page
        emit(page)
    }

    /** The page's window, for WebView to load what it asked for. */
    fun createPopup(opener: WebPage): WebView {
        val page = WebPage(this, UUID.randomUUID().toString(), opener.isPrivate, url = null)
        pages[page.id] = page
        val webView = page.create()
        listener?.onPopupCreated(page.id, null, opener.id, inBackground = false)
        return webView
    }

    override fun saveState(id: String): ByteArray? = pages[id]?.saveState()

    override fun isPrivate(id: String): Boolean = pages[id]?.isPrivate == true

    override fun select(id: String?) {
        val page = id?.let { pages[it] }
        if (page === selected) return
        stopFinding()
        exitFullscreen()
        selected?.let {
            cancelQuestions(it)
            view.setShown(it.webView, false)
        }
        view.pull(0f)
        selected = page
        page?.show()
        view.setShown(page?.webView, true)
    }

    override fun load(id: String, url: String) {
        pages[id]?.load(url)
    }

    override fun onSentByApp(id: String, url: String) {
        pages[id]?.links?.onSent(url)
    }

    override fun goBack(id: String) {
        pages[id]?.goBack()
    }

    override fun goForward(id: String) {
        pages[id]?.goForward()
    }

    override fun reload(id: String) {
        pages[id]?.reload()
    }

    override fun stop(id: String) {
        pages[id]?.stop()
    }

    override fun close(id: String) {
        val page = pages[id] ?: return
        if (selected === page) select(null)
        cancelQuestions(page)
        pages.remove(id)
        tools.onClosed(id)
        page.close()
    }

    fun closeByPage(page: WebPage) {
        // WebView still runs the page's script here.
        view.post {
            if (pages[page.id] !== page) return@post
            close(page.id)
            listener?.onClosed(page.id)
        }
    }

    override fun shutdown() {
        pages.keys.toList().forEach(::close)
        listener = null
        fileChooser?.unregister()
        engine.onShutdown(this)
    }

    fun applyDarkMode() = pages.values.forEach { it.applyDarkMode() }

    fun applySettings() = pages.values.forEach { it.applySettings() }

    fun clearHistory() = pages.values.forEach { it.clearHistory() }

    fun clearCache() = pages.values.firstNotNullOfOrNull { it.webView }?.clearCache(true)

    // Questions

    override fun setDialogsAllowed(allowed: Boolean) = questions.setAllowed(allowed, selected?.id)

    override fun answer(dialogId: String, response: PageDialogResponse) = questions.answer(dialogId, response)

    override fun answer(authenticationId: String, response: PageAuthenticationResponse) =
        questions.answer(authenticationId, response)

    /** The page left. [keepsOpenApp] as in [PageQuestions.cancel]. */
    fun cancelQuestions(page: WebPage, keepsOpenApp: Boolean = false) {
        questions.cancel(page.id, keepsOpenApp)
        pendingPermissions.values.filter { it.request.pageId == page.id }.forEach { finish(it, emptySet()) }
    }

    fun openInOtherApp(page: WebPage, url: String, isUserAction: Boolean, isByPerson: Boolean) {
        if (questions.openInOtherApp(page.id, page.state.url, url, isUserAction, isByPerson)) page.links.onLeft()
    }

    // Permissions

    fun askPermission(
        page: WebPage, source: Any, origin: String, permissions: Set<PagePermission>, finish: (Set<PagePermission>) -> Unit,
    ) {
        val remembered = engine.permissions(origin).filterKeys { it in permissions }
        val known = remembered.filterValues { it }.keys
        val asked = permissions - remembered.keys
        if (asked.isEmpty() || listener == null) return finish(known)
        val request = PagePermissionRequest(UUID.randomUUID().toString(), page.id, displayOrigin(origin), asked)
        pendingPermissions[request.id] = PendingPermission(request, source, origin, known, finish)
        listener?.onPermissionRequest(request)
    }

    override fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean) {
        val pending = pendingPermissions[requestId] ?: return
        if (remember && !isPrivate(pending.request.pageId)) {
            for (permission in pending.request.permissions) engine.setPermission(pending.origin, permission, permission in granted)
        }
        finish(pending, granted + pending.known)
    }

    fun cancelPermission(source: Any) {
        val pending = pendingPermissions.values.firstOrNull { it.source == source } ?: return
        pendingPermissions.remove(pending.request.id)
        listener?.onPermissionRequestGone(pending.request.id)
    }

    private fun finish(pending: PendingPermission, granted: Set<PagePermission>) {
        pendingPermissions.remove(pending.request.id)
        listener?.onPermissionRequestGone(pending.request.id)
        pending.finish(granted)
    }

    fun chooseFiles(params: WebChromeClient.FileChooserParams, onChosen: (Array<Uri>?) -> Unit): Boolean {
        val chooser = fileChooser ?: return false
        onFiles?.invoke(null)
        onFiles = onChosen
        try {
            chooser.launch(params.createIntent())
        } catch (_: ActivityNotFoundException) {
            onFiles = null
            onChosen(null)
        }
        return true
    }

    // The page on screen

    fun onScroll(page: WebPage, scroll: PageScroll) {
        if (isSelected(page)) listener?.onScroll(page.id, scroll)
    }

    fun onPull(page: WebPage, distance: Float, released: Boolean) {
        if (isSelected(page)) listener?.onPull(page.id, distance, released)
    }

    fun onPasswordField(page: WebPage) {
        listener?.onPasswordField(page.id)
    }

    fun onLongPress(hit: PageHit) {
        listener?.onLongPress(hit)
    }

    override fun setInsets(insets: PageInsets) {
        val bottom = bottomInset
        view.insets = insets
        if (bottom != bottomInset) selected?.applyBottomInset()
    }

    override fun setInsetRange(minimum: PageInsets, maximum: PageInsets) {
        val bottom = bottomInset
        maximumInsets = maximum
        if (bottom != bottomInset) pages.values.forEach { it.applyBottomInset() }
    }

    override fun setPullOffset(offset: Float) = view.pull(offset)

    fun enterFullscreen(page: WebPage, content: View, callback: WebChromeClient.CustomViewCallback) {
        if (!isSelected(page) || fullscreen != null) return callback.onCustomViewHidden()
        fullscreen = page to callback
        view.showFullscreen(content)
        listener?.onFullscreen(page.id, true)
    }

    fun leaveFullscreen(): Boolean {
        val (page, callback) = fullscreen ?: return false
        fullscreen = null
        view.showFullscreen(null)
        callback.onCustomViewHidden()
        listener?.onFullscreen(page.id, false)
        return true
    }

    override fun setClient(packageName: String?) {
        questions.client = packageName
    }

    override fun exitFullscreen(): Boolean = leaveFullscreen()

    /** WebView draws into a bitmap by software, which leaves out video and some WebGL. */
    override fun snapshot(id: String, area: Rect?, width: Int, completion: (Bitmap?) -> Unit) {
        val page = pages[id]
        val webView = page?.webView
        val source = area ?: Rect(0, 0, view.width, view.height)
        if (webView == null || page.state.error != null || webView.width == 0 || source.isEmpty || width <= 0) {
            return completion(null)
        }
        val scale = width.toFloat() / source.width()
        val bitmap = createBitmap(width, (source.height() * scale).roundToInt().coerceAtLeast(1))
        val canvas = Canvas(bitmap)
        // The strip above the page is the browser's own, in this color.
        canvas.drawColor(page.state.statusColor ?: Color.WHITE)
        canvas.scale(scale, scale)
        canvas.translate((webView.left - source.left).toFloat(), (webView.top - source.top).toFloat())
        canvas.clipRect(0, 0, webView.width, webView.height)
        canvas.translate(-webView.scrollX.toFloat(), -webView.scrollY.toFloat())
        webView.isVerticalScrollBarEnabled = false
        webView.draw(canvas)
        webView.isVerticalScrollBarEnabled = true
        if (page.state.statusColor == null) {
            val dp = view.resources.displayMetrics.density * scale
            bitmap.fillStrip(top = ((webView.top - source.top) * scale).roundToInt(), depth = (16 * dp).roundToInt())
        }
        completion(bitmap)
    }

    override fun print(id: String) {
        val page = pages[id] ?: return
        val name = page.state.title.ifEmpty { page.state.url.orEmpty() }
        val adapter = page.webView?.createPrintDocumentAdapter(name) ?: return
        (activity.getSystemService(Context.PRINT_SERVICE) as? PrintManager)?.print(name, adapter, null)
    }

    // Find on Page

    override fun find(id: String, query: String, onResult: (current: Int, total: Int, isFinal: Boolean) -> Unit) {
        val webView = pages[id]?.webView ?: return onResult(0, 0, true)
        finding = webView
        webView.setFindListener { active, total, isFinal -> onResult(if (total == 0) 0 else active + 1, total, isFinal) }
        webView.findAllAsync(query)
    }

    override fun findNext(forward: Boolean) {
        finding?.findNext(forward)
    }

    override fun stopFinding() {
        finding?.setFindListener(null)
        finding?.clearMatches()
        finding = null
    }

    // Settings and text of one page

    override fun isZoomedIn(id: String): Boolean = pages[id]?.isZoomedIn != false

    override fun leavesPinch(id: String): Boolean = pages[id]?.state?.leavesPinch == true

    override fun textZoom(id: String): Float = pages[id]?.textZoom ?: 1f

    override fun setTextZoom(id: String, zoom: Float) {
        pages[id]?.setTextZoom(zoom)
    }

    override fun prefersDesktopSite(id: String): Boolean = pages[id]?.prefersDesktop == true

    override fun setDesktopSitesByDefault(isDefault: Boolean) {
        if (isDesktopByDefault == isDefault) return
        isDesktopByDefault = isDefault
        pages.values.forEach { it.applySettings() }
    }

    override fun setPrefersDesktopSite(id: String, prefersDesktop: Boolean) {
        pages[id]?.setPrefersDesktop(prefersDesktop)
    }

    override fun webApp(id: String, completion: (String?) -> Unit) {
        val page = pages[id]
        if (page == null || page.state.isLoading || page.state.error != null) return completion(null)
        tools.webApp(id, completion)
    }

    override fun iconUrls(id: String, completion: (List<String>) -> Unit) {
        val page = pages[id]
        if (page?.webView == null || page.state.isLoading || page.state.error != null) return completion(emptyList())
        tools.icons(id) { rows -> completion(coreFaviconRankedUrls(rows, page.state.url)) }
    }

    override fun setReading(id: String, isReading: Boolean) {
        val state = pages[id]?.state ?: return
        if (state.isReading == isReading) return
        tools.setReading(id, isReading, engine.texts.normalPage(), state.url?.let(WebPage::host).orEmpty())
    }

    override fun pageText(id: String, completion: (PageText?) -> Unit) = tools.pageText(id, completion)

    override fun applyTranslation(id: String, start: Int, texts: List<String>) = tools.applyTranslation(id, start, texts)

    override fun restoreOriginalText(id: String) = tools.restoreOriginalText(id)

    override fun readableText(id: String, limit: Int, completion: (String?) -> Unit) = tools.readableText(id, limit, completion)
}
