package com.levochkaa.openarc.engine.webview

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.net.Uri
import android.net.http.SslError
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.os.Parcel
import android.os.SystemClock
import android.view.View
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.HttpAuthHandler
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.SslErrorHandler
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.net.toUri
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.page.LinkChain
import com.levochkaa.openarc.engine.page.OtherApps
import com.levochkaa.openarc.engine.page.PageScripts
import com.levochkaa.openarc.engine.page.displayOrigin
import org.json.JSONObject

/** One tab's page. Its WebView exists from the first load on, so a restored tab costs nothing until it shows. */
internal class WebPage(
    private val owner: WebViewPageEngine,
    val id: String,
    val isPrivate: Boolean,
    url: String?,
    title: String = "",
    private var savedState: ByteArray? = null,
) : PageWebView.Events {
    var state = PageState(url, title = title)
        private set
    var webView: PageWebView? = null
        private set
    var textZoom = 1f
        private set
    private var desktopChoice: Boolean? = null
    val prefersDesktop: Boolean get() = desktopChoice ?: owner.isDesktopByDefault

    private var documentUrl: String? = null

    /** What led the page to where it is going. */
    val links = LinkChain()

    /** The document that requests belong to. They can come before [documentUrl] changes. Set on WebView's network threads too. */
    @Volatile private var requestingUrl: String? = null

    /** The address whose load failed. WebView may commit its own error page for it before or after it says so. */
    private var failedUrl: String? = null
    private var needsReload = false
    private var lastCrash = 0L

    /** Wrong passwords given to a server since the page last changed. */
    private val authenticationFailures = HashMap<String, Int>()

    fun update(change: PageState.() -> PageState) {
        val next = state.change()
        if (next == state) return
        val changesReader = next.isReading != state.isReading
        state = next
        owner.emit(this)
        // The reader is a document of its own, with none of the page's styles.
        if (changesReader) applyBottomInset()
    }

    // Loading

    fun load(url: String) {
        if (OtherApps.matches(url)) return owner.openInOtherApp(this, url, isUserAction = false, isByPerson = false)
        if (OtherApps.scheme(url) !in LOADABLE) {
            return update { copy(error = PageError(PageError.Kind.UNSUPPORTED)) }
        }
        val view = webView ?: create().also(::restore)
        begin(url)
        view.loadUrl(url)
    }

    /** The page comes on screen. */
    fun show() {
        val url = state.url
        if (webView == null) {
            if (!restore(create()) && url != null) load(url)
        } else if (needsReload) {
            reload()
        }
    }

    fun goBack() = webView?.takeIf { it.canGoBack() }?.let {
        begin(it.copyBackForwardList().run { getItemAtIndex(currentIndex - 1) }.url)
        it.goBack()
    }

    fun goForward() = webView?.takeIf { it.canGoForward() }?.let {
        begin(it.copyBackForwardList().run { getItemAtIndex(currentIndex + 1) }.url)
        it.goForward()
    }

    fun reload() {
        val url = failedUrl ?: state.url ?: return
        val view = webView ?: return show()
        needsReload = false
        // A failed address may never have entered the history.
        if (view.url != url) return load(url)
        begin(url)
        view.reload()
    }

    fun stop() {
        webView?.stopLoading()
        update { copy(isLoading = false) }
    }

    private fun begin(url: String) {
        failedUrl = null
        links.onLoad()
        owner.cancelQuestions(this)
        update { copy(url = url, title = if (url == this.url) title else "", isLoading = true, progress = 0f, error = null) }
    }

    fun saveState(): ByteArray? {
        if (isPrivate) return null
        val view = webView ?: return savedState
        val bundle = Bundle()
        return if (view.saveState(bundle) == null) null else bundle.toBytes()
    }

    private fun restore(view: WebView): Boolean {
        val bundle = savedState?.toBundle()
        savedState = null
        return bundle != null && view.restoreState(bundle) != null
    }

    fun close() {
        val view = webView ?: return
        webView = null
        destroy(view)
    }

    private fun destroy(view: PageWebView) {
        owner.view.removeView(view)
        view.destroy()
        if (isPrivate) owner.engine.privateProfile.close()
    }

    // The WebView

    /** Makes the page's WebView; a popup's is filled by its opener. */
    @SuppressLint("SetJavaScriptEnabled")
    fun create(): PageWebView {
        val view = PageWebView(owner.activity, this)
        if (isPrivate) owner.engine.privateProfile.open(view)
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            useWideViewPort = true
            loadWithOverviewMode = true
            builtInZoomControls = true
            displayZoomControls = false
            // Popups come through onCreateWindow.
            setSupportMultipleWindows(true)
            // Local files are how this engine is checked without a network.
            allowFileAccess = true
        }
        if (!isPrivate) CookieManager.getInstance().setAcceptThirdPartyCookies(view, true)
        if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            WebViewCompat.addWebMessageListener(view, PageScripts.CHANNEL, setOf("*")) { _, message, _, isMainFrame, _ ->
                message.data?.takeIf { isMainFrame }?.let(::onMessage)
            }
        }
        view.webViewClient = PageClient()
        view.webChromeClient = PageChromeClient()
        view.setDownloadListener { url, _, disposition, mimeType, _ ->
            requestingUrl = documentUrl
            download(url, disposition, mimeType)
        }
        view.setOnLongClickListener { onLongPress() }
        webView = view
        applySettings()
        owner.view.addPage(view, isShown = owner.isSelected(this))
        return view
    }

    fun applySettings() {
        val settings = webView?.settings ?: return
        val agents = owner.engine.userAgents
        settings.userAgentString = if (prefersDesktop) agents.desktop else agents.mobile
        settings.textZoom = (textZoom * 100).toInt()
        settings.javaScriptCanOpenWindowsAutomatically = owner.engine.opensWindowsSomewhere
        applyDarkMode()
    }

    @Suppress("DEPRECATION") // The replacement counts the scale itself and not whether it can still shrink.
    val isZoomedIn: Boolean get() = webView?.canZoomOut() == true

    fun setTextZoom(zoom: Float) {
        textZoom = zoom
        applySettings()
    }

    fun setPrefersDesktop(prefersDesktop: Boolean) {
        if (this.prefersDesktop == prefersDesktop) return
        desktopChoice = prefersDesktop
        applySettings()
        if (webView != null) reload()
    }

    /** WebView darkens only while the app's theme is dark, and leaves pages that have a dark theme alone. */
    fun applyDarkMode() {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)) return
        val mode = owner.engine.darkMode
        val host = (documentUrl ?: state.url)?.let(::host)
        webView?.let { WebSettingsCompat.setAlgorithmicDarkeningAllowed(it.settings, mode.isOn && host !in mode.exceptions) }
    }

    /** WebView cannot be told what covers it, so the document ends above the bar by a style. */
    fun applyBottomInset() {
        val view = webView ?: return
        val pixels = owner.bottomInset / view.resources.displayMetrics.density
        evaluate("document.documentElement.style.setProperty('padding-bottom', '${pixels}px', 'important')") {}
        evaluate("document.documentElement.style.setProperty('box-sizing', 'border-box')") {}
    }

    fun evaluate(script: String, onResult: (String?) -> Unit) {
        val view = webView ?: return onResult(null)
        view.evaluateJavascript(script, onResult)
    }

    override fun onPasswordField() = owner.onPasswordField(this)

    override fun onScroll() {
        webView?.let { owner.onScroll(this, it.pageScroll) }
    }

    override fun onPull(distance: Float, released: Boolean) = owner.onPull(this, distance, released)

    private fun onMessage(message: String) {
        // A file the page made itself; see [download].
        val file = message.takeIf { it.startsWith("{\"file\"") }?.let { JSONObject(it).optString("file") }
        if (file == null) return owner.tools.onMessage(id, message)
        if (file.startsWith("data:")) owner.engine.downloads.start(file, state.url, null, isPrivate)
    }

    private fun download(url: String, disposition: String?, mimeType: String?) {
        // The page stays as it was.
        update { copy(url = webView?.url ?: this.url, title = webView?.title.orEmpty(), isLoading = false) }
        if (OtherApps.scheme(url) == "blob") {
            // Only the page can read its own blob.
            return evaluate(
                "fetch(${JSONObject.quote(url)}).then(r => r.blob()).then(blob => { const reader = new FileReader(); " +
                    "reader.onload = () => ${PageScripts.CHANNEL}.postMessage(JSON.stringify({ file: reader.result })); " +
                    "reader.readAsDataURL(blob); })",
            ) {}
        }
        val name = if (OtherApps.scheme(url) == "data") null else fileName(url, disposition, mimeType)
        owner.engine.downloads.start(url, state.url, name, isPrivate)
    }

    private fun onLongPress(): Boolean {
        val view = webView ?: return false
        val hit = view.hitTestResult
        val at = PageHit(id, x = view.lastTouch.x + view.left, y = view.lastTouch.y + view.top)
        when (hit.type) {
            WebView.HitTestResult.IMAGE_TYPE -> owner.onLongPress(at.copy(imageUrl = hit.extra))
            WebView.HitTestResult.SRC_ANCHOR_TYPE, WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE -> {
                val isImage = hit.type == WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE
                // The link's address and text come separately, by a message.
                view.requestFocusNodeHref(
                    Message.obtain(
                        Handler(Looper.getMainLooper()) { answer ->
                            owner.onLongPress(
                                at.copy(
                                    linkUrl = answer.data.getString("url"),
                                    linkText = answer.data.getString("title")?.trim()?.ifEmpty { null },
                                    imageUrl = hit.extra.takeIf { isImage },
                                ),
                            )
                            true
                        },
                    ),
                )
            }
            else -> return false
        }
        return true
    }

    // What WebView reports

    private fun updateHistory(view: WebView) =
        update { copy(canGoBack = view.canGoBack(), canGoForward = view.canGoForward()) }

    fun clearHistory() {
        // One not shown yet since the last launch keeps its past as saved.
        savedState = null
        val view = webView ?: return
        view.clearHistory()
        updateHistory(view)
    }

    private fun updateTitle(view: WebView) {
        if (state.error != null) return
        // WebView names a page without a title by its address, which the browser shows already.
        val title = view.title.orEmpty()
        update { copy(title = if (title.isNotEmpty() && title in view.url.orEmpty()) "" else title) }
    }

    private fun fail(url: String, kind: PageError.Kind, message: String, code: Int) {
        failedUrl = url
        owner.cancelQuestions(this)
        update { copy(url = url, title = "", isLoading = false, error = PageError(kind, message, code)) }
    }

    private inner class PageClient : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url.toString()
            if (request.isForMainFrame) links.onNavigation(isByPage = true, request.hasGesture(), request.isRedirect)
            if (OtherApps.matches(url)) {
                if (request.isForMainFrame && !links.hasJustLeft) {
                    owner.openInOtherApp(this@WebPage, url, request.hasGesture(), !isPrivate && links.isByPerson)
                }
                return true
            }
            if (!isPrivate && owner.questions.openLinkInApp(id, documentUrl, url, links.isByPerson, request.isForMainFrame, links.sent)) {
                links.onLeft()
                // The link made this tab, and no page comes into it now.
                if (documentUrl == null) owner.closeByPage(this@WebPage)
                return true
            }
            if (request.isForMainFrame) owner.cancelQuestions(this@WebPage, keepsOpenApp = true)
            return false
        }

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
            val isSameAddress = documentUrl == url
            documentUrl = url
            requestingUrl = url
            if (url != failedUrl) {
                failedUrl = null
                authenticationFailures.clear()
                update { copy(url = url, title = if (url == this.url) title else "", isLoading = true, error = null) }
            }
            updateHistory(view)
            applyDarkMode()
            if (state.error != null) return
            owner.tools.onDocument(id, isSameAddress)
            owner.engine.blocker.hidingScript(url) { if (documentUrl == url) evaluate(it) {} }
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
            if (state.error == null) {
                documentUrl = url
                update { copy(url = url) }
            }
            updateHistory(view)
        }

        override fun onPageFinished(view: WebView, url: String) {
            update { copy(isLoading = false, progress = 1f) }
            // A restored page's title comes without an event.
            updateTitle(view)
            updateHistory(view)
            if (state.error != null || documentUrl == null) return
            owner.tools.onLoaded(id)
            applyBottomInset()
            // A site that ignores the desktop's user agent still gets a desktop's width.
            if (prefersDesktop) evaluate("document.querySelector('meta[name=viewport]')?.setAttribute('content', 'width=1024')") {}
        }

        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            if (!request.isForMainFrame) return
            val name = error.description.toString()
            if ("ERR_ABORTED" in name) return
            fail(request.url.toString(), errorKind(name, error.errorCode), name, error.errorCode)
        }

        override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) {
            handler.cancel()
            // A picture's bad certificate is not the page's.
            if (host(error.url) != state.url?.let(::host)) return
            fail(error.url, PageError.Kind.CERTIFICATE, "", error.primaryError)
        }

        override fun onReceivedHttpAuthRequest(view: WebView, handler: HttpAuthHandler, host: String, realm: String?) {
            val server = "$host $realm"
            val failures = authenticationFailures[server] ?: 0
            owner.questions.askAuthentication(id, host, realm, failures) { response ->
                when (response) {
                    is PageAuthenticationResponse.Credentials -> {
                        authenticationFailures[server] = failures + 1
                        handler.proceed(response.username, response.password)
                    }
                    PageAuthenticationResponse.Cancel -> handler.cancel()
                }
            }
        }

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            if (request.isForMainFrame) requestingUrl = request.url.toString()
            return owner.engine.blocker.response(request, requestingUrl)
        }

        /** Android ends the processes of pages to free memory. Such a page loads again when it shows. */
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            val dead = webView ?: return true
            savedState = saveState()
            owner.cancelQuestions(this@WebPage)
            webView = null
            destroy(dead)
            val now = SystemClock.elapsedRealtime()
            val hasJustCrashed = lastCrash != 0L && now - lastCrash < CRASH_RETRY_MILLIS
            lastCrash = now
            update { copy(isLoading = false, isReading = false, isTranslated = false, isPlayingAudio = false) }
            if (!owner.isSelected(this@WebPage)) return true
            if (hasJustCrashed) {
                update { copy(error = PageError(PageError.Kind.CRASHED)) }
            } else {
                show()
            }
            return true
        }
    }

    private inner class PageChromeClient : WebChromeClient() {
        override fun onProgressChanged(view: WebView, newProgress: Int) =
            update { copy(isLoading = isLoading && newProgress < 100 && error == null, progress = newProgress / 100f) }

        override fun onReceivedTitle(view: WebView, title: String?) = updateTitle(view)

        override fun onJsAlert(view: WebView, url: String?, message: String?, result: JsResult): Boolean {
            ask(PageDialog.Kind.Alert, url, message, result)
            return true
        }

        override fun onJsConfirm(view: WebView, url: String?, message: String?, result: JsResult): Boolean {
            ask(PageDialog.Kind.Confirm, url, message, result)
            return true
        }

        override fun onJsBeforeUnload(view: WebView, url: String?, message: String?, result: JsResult): Boolean {
            ask(PageDialog.Kind.BeforeUnload, url, message, result)
            return true
        }

        override fun onJsPrompt(
            view: WebView, url: String?, message: String?, defaultValue: String?, result: JsPromptResult,
        ): Boolean {
            val kind = PageDialog.Kind.Prompt(defaultValue.orEmpty())
            owner.questions.ask(id, kind, displayOrigin(url), message.orEmpty()) { response ->
                if (response is PageDialogResponse.Accept) result.confirm(response.text.orEmpty()) else result.cancel()
            }
            return true
        }

        private fun ask(kind: PageDialog.Kind, url: String?, message: String?, result: JsResult) =
            owner.questions.ask(id, kind, displayOrigin(url), message.orEmpty()) { response ->
                if (response is PageDialogResponse.Accept) result.confirm() else result.cancel()
            }

        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean {
            if (!isUserGesture && !owner.engine.opensWindows(view.url)) return false
            val transport = resultMsg.obj as? WebView.WebViewTransport ?: return false
            transport.webView = owner.createPopup(this@WebPage)
            resultMsg.sendToTarget()
            return true
        }

        override fun onCloseWindow(window: WebView) = owner.closeByPage(this@WebPage)

        override fun onShowCustomView(view: View, callback: CustomViewCallback) =
            owner.enterFullscreen(this@WebPage, view, callback)

        override fun onHideCustomView() {
            owner.leaveFullscreen()
        }

        override fun onPermissionRequest(request: PermissionRequest) {
            val asked = request.resources.mapNotNull { name -> RESOURCES[name]?.let { it to name } }.toMap()
            owner.askPermission(this@WebPage, request, request.origin.toString(), asked.keys) { granted ->
                if (granted.isEmpty()) request.deny() else request.grant(granted.map(asked::getValue).toTypedArray())
            }
        }

        override fun onPermissionRequestCanceled(request: PermissionRequest) = owner.cancelPermission(request)

        override fun onGeolocationPermissionsShowPrompt(origin: String, callback: GeolocationPermissions.Callback) {
            owner.askPermission(this@WebPage, this, origin, setOf(PagePermission.LOCATION)) { granted ->
                // The browser remembers the answer, not WebView.
                callback.invoke(origin, granted.isNotEmpty(), false)
            }
        }

        override fun onGeolocationPermissionsHidePrompt() = owner.cancelPermission(this)

        override fun onShowFileChooser(
            webView: WebView, filePathCallback: ValueCallback<Array<Uri>>, params: FileChooserParams,
        ): Boolean = owner.chooseFiles(params) { filePathCallback.onReceiveValue(it) }
    }

    companion object {
        private val LOADABLE = setOf("http", "https", "about", "file", "content")
        private const val CRASH_RETRY_MILLIS = 15_000L
        private val RESOURCES = mapOf(
            PermissionRequest.RESOURCE_VIDEO_CAPTURE to PagePermission.CAMERA,
            PermissionRequest.RESOURCE_AUDIO_CAPTURE to PagePermission.MICROPHONE,
            PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID to PagePermission.PROTECTED_MEDIA,
            PermissionRequest.RESOURCE_MIDI_SYSEX to PagePermission.MIDI,
        )

        fun host(url: String): String? = url.toUri().host?.lowercase()?.removePrefix("www.")

        /** WebView's text names Chromium's error, which tells more than its code. */
        fun errorKind(name: String, code: Int): PageError.Kind = when {
            "INTERNET_DISCONNECTED" in name -> PageError.Kind.OFFLINE
            "NAME_NOT_RESOLVED" in name || code == WebViewClient.ERROR_HOST_LOOKUP -> PageError.Kind.NAME_NOT_RESOLVED
            "TIMED_OUT" in name || code == WebViewClient.ERROR_TIMEOUT -> PageError.Kind.TIMED_OUT
            "CERT" in name -> PageError.Kind.CERTIFICATE
            code == WebViewClient.ERROR_CONNECT || code == WebViewClient.ERROR_IO ||
                code == WebViewClient.ERROR_FAILED_SSL_HANDSHAKE -> PageError.Kind.CONNECTION
            else -> PageError.Kind.OTHER
        }

        /** Good for the same device and system version, which is all a debug engine needs. */
        private fun Bundle.toBytes(): ByteArray {
            val parcel = Parcel.obtain()
            try {
                parcel.writeBundle(this)
                return parcel.marshall()
            } finally {
                parcel.recycle()
            }
        }

        private fun ByteArray.toBundle(): Bundle? {
            val parcel = Parcel.obtain()
            return try {
                parcel.unmarshall(this, 0, size)
                parcel.setDataPosition(0)
                parcel.readBundle(WebPage::class.java.classLoader)?.apply { keySet() }
            } catch (_: RuntimeException) {
                null
            } finally {
                parcel.recycle()
            }
        }
    }
}
