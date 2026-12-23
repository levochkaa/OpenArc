package com.levochkaa.openarc.engine.webview.check

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.annotation.AnyThread
import androidx.core.graphics.get
import androidx.webkit.WebViewFeature
import com.levochkaa.openarc.engine.AdaptiveDarkMode
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownloads
import com.levochkaa.openarc.engine.PageAuthentication
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.PageText
import com.levochkaa.openarc.engine.page.PageTexts
import com.levochkaa.openarc.engine.webview.WebViewEngine
import com.levochkaa.openarc.engine.webview.WebViewPageEngine
import java.io.File
import kotlin.coroutines.resume
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Runs the engine through its contract on pages of this device and logs a line for each check under EngineCheck
 * (docs/android-engine-webview.md). With `--es mode touch` it only opens the article and logs what a finger does.
 */
class EngineCheckActivity : ComponentActivity(), PageEngine.Listener, EngineDownloads.Listener {
    private val scope = CoroutineScope(Dispatchers.Main.immediate)
    private lateinit var server: CheckServer
    private lateinit var engine: WebViewEngine
    private lateinit var pages: WebViewPageEngine
    private val states = HashMap<String, PageState>()
    private val closed = HashSet<String>()
    private var popup: String? = null
    private var dialog: PageDialog? = null
    private var authentication: PageAuthentication? = null
    private var permission: PagePermissionRequest? = null
    private var isFullscreen = false
    private var download: EngineDownload? = null
    private var pausedAt = 0L
    private var failures = 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        server = CheckServer(assets)
        engine = WebViewEngine(this, PageTexts({ "View Normal Page" }, { "Open in another app?" }) { "Open in $it?" }, hasFakeExtensions = true)
        engine.downloads.listener = this
        pages = engine.createPageEngine(this) as WebViewPageEngine
        pages.listener = this
        setContentView(pages.view)
        pages.setInsets(PageInsets(top = 120, bottom = 200))
        pages.setInsetRange(PageInsets(top = 120, bottom = 60), PageInsets(top = 120, bottom = 200))
        log("engine ${engine.versionName}")
        if (intent.getStringExtra("mode") == "touch") {
            // Shows once apksim's `ctl night yes` turns the theme dark.
            engine.setAdaptiveDarkMode(AdaptiveDarkMode(true, emptySet()))
            pages.createPage("touch", "${server.url}/article.html")
            pages.select("touch")
        } else {
            scope.launch {
                checks()
                log("finished, $failures failed")
            }
        }
    }

    override fun onDestroy() {
        scope.cancel()
        pages.shutdown()
        server.close()
        super.onDestroy()
    }

    private suspend fun checks() {
        engine.setContentBlocking(rules())
        pages.createPage("a", "${server.url}/article.html")
        pages.select("a")
        check("load", "a") { !isLoading && title == "Der Apfelbaum" && progress == 1f }
        check("theme color", "a") { themeColor == Color.rgb(0x20, 0x40, 0x80) }
        check("page background", "a") { backgroundColor == Color.rgb(250, 240, 220) }
        check("pinned header's color", "a") { topColor == Color.rgb(180, 30, 60) }
        check("reads like an article", "a") { canRead }
        check("blocked request", js("window.adLoaded") == "false")
        check("hidden element", js("getComputedStyle(document.getElementById('ad')).display") == "\"none\"")
        check("content ends above the bar", isBarHeight(js("getComputedStyle(document.documentElement).paddingBottom")))
        check("safe area", isBarHeight(js("getComputedStyle(document.querySelector('footer')).paddingBottom")))
        val icons = answer { pages.iconUrls("a", it) }.orEmpty()
        check("icons ${icons.map { it.take(40) }}", icons.any { it.startsWith("data:image/png") } && icons.any { "touch.png" in it })

        val text = answer<PageText?> { pages.pageText("a", it) }
        val heading = text?.texts?.indexOf("Der Apfelbaum") ?: -1
        check("page text", heading >= 0 && text?.language == "de")
        pages.applyTranslation("a", heading, listOf("The Apple Tree"))
        check("translation", js("document.querySelector('h1').textContent") == "\"The Apple Tree\"" && states["a"]?.isTranslated == true)
        pages.restoreOriginalText("a")
        check("original text", js("document.querySelector('h1').textContent") == "\"Der Apfelbaum\"")
        val readable = answer<String?> { pages.readableText("a", 500, it) }
        check("readable text", readable?.length == 500 && "Apfelbaum" in readable)

        pages.setReading("a", true)
        check("reader", "a") { isReading }
        check("reader's button", js("document.querySelector('.oa-normal').textContent") == "\"View Normal Page\"")
        delay(500)
        save("reader", picture("a"))
        js("document.querySelector('.oa-normal').click()")
        check("reader's button brings the page back", "a") { !isReading }
        check("the page is back", js("getComputedStyle(document.documentElement).backgroundColor") == "\"rgb(250, 240, 220)\"")

        check("pinned header's color is back", "a") { topColor == Color.rgb(180, 30, 60) }
        val picture = picture("a")
        save("article", picture)
        check("picture", picture != null && picture.width == 400 && picture[200, 60] == Color.rgb(180, 30, 60))
        val part = answer<Bitmap?> { pages.snapshot("a", Rect(0, 120, 200, 220), 100, it) }
        check("picture of a part", part?.width == 100 && part.height == 50 && part[50, 5] == Color.rgb(180, 30, 60))

        val found = answer<Pair<Int, Int>> { done -> pages.find("a", "Straße") { current, total, isFinal -> if (isFinal) done(current to total) } }
        check("find $found", found == 1 to 30)
        pages.stopFinding()

        val before = js("innerWidth + ' ' + document.querySelector('h1').offsetHeight").orEmpty()
        pages.setTextZoom("a", 1.5f)
        delay(300)
        val after = js("innerWidth + ' ' + document.querySelector('h1').offsetHeight").orEmpty()
        check("text zoom from $before to $after", before != after && before.substringBefore(' ') == after.substringBefore(' '))
        pages.setTextZoom("a", 1f)

        tap("link")
        check("link", "a") { title == "Second" && canGoBack && topColor == null }
        check("background follows the page", "a") { backgroundColor == Color.rgb(20, 40, 30) }
        pages.goBack("a")
        check("back", "a") { title == "Der Apfelbaum" && canGoForward }
        val saved = pages.saveState("a")
        pages.goForward("a")
        check("forward", "a") { title == "Second" && !canGoForward }

        translation()

        dialogs()
        popups()
        permissions()

        pages.createPage("b", "${server.url}/secret")
        pages.select("b")
        check("asks for a password", waitFor { authentication != null } && authentication?.realm == "Garden")
        authentication?.let { pages.answer(it.id, PageAuthenticationResponse.Credentials("lev", "wrong")) }
        check("asks again", waitFor { authentication?.previousFailureCount == 1 })
        authentication?.let { pages.answer(it.id, PageAuthenticationResponse.Credentials("lev", "right")) }
        check("password", "b") { title == "Secret" }

        pages.load("b", "http://127.0.0.1:${closedPort()}/")
        check("refused connection", "b") { error?.kind == PageError.Kind.CONNECTION && !isLoading }
        pages.load("b", "http://no-such-host.invalid/")
        check("unknown name", "b") { error?.kind == PageError.Kind.NAME_NOT_RESOLVED || error?.kind == PageError.Kind.OFFLINE }
        pages.load("b", "${server.url}/agent")
        check("error goes with the next page", "b") { error == null && "Chrome/" in title && "wv" !in title }
        pages.setPrefersDesktopSite("b", true)
        check("desktop site", "b") { "X11; Linux" in title }

        check("history as bytes", saved != null)
        pages.restorePage("r", "${server.url}/article.html", "Saved title", saved)
        check("restored page waits", states["r"]?.title == "Saved title" && states["r"]?.isLoading == false)
        pages.select("r")
        check("restored page", "r") { title == "Der Apfelbaum" && canGoForward && !isLoading }

        pages.createPage("c", "${server.url}/cookie")
        check("cookie set", "c") { !isLoading && progress == 1f }
        pages.reload("c")
        check("cookie kept", "c") { title == "seen=yes" }
        pages.createPage("p", "${server.url}/cookie", isPrivate = true)
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) log("skipped private cookies: this WebView has no profiles")
        else check("private page has its own cookies", "p") { !isLoading && progress == 1f && "seen" !in title }
        check("private page is not saved", pages.isPrivate("p") && pages.saveState("p") == null)

        downloads()

        val hidden = picture("a")
        save("hidden", hidden)
        check("picture of a hidden page", hidden != null && hidden[200, 700] == Color.rgb(20, 40, 30))

        pages.close("a")
        check("closed page is gone", pages.saveState("a") == null)
        pages.select("r")
        pages.load("r", "javascript:alert(1)")
        check("script address refused", "r") { error?.kind == PageError.Kind.UNSUPPORTED }
        engine.clearWebsiteData { log("website data cleared") }
    }

    private suspend fun dialogs() {
        run("setTimeout(() => { window.answer = confirm('Sure?') })")
        check("confirm", waitFor { dialog != null } && dialog?.kind == PageDialog.Kind.Confirm && dialog?.message == "Sure?")
        log("origin of the question: ${dialog?.origin}")
        dialog?.let { pages.answer(it.id, PageDialogResponse.Accept()) }
        check("confirm's answer", waitUntil { js("window.answer") == "true" })
        run("setTimeout(() => { window.answer = prompt('Name?', 'Ada') })")
        check("prompt", waitFor { dialog != null } && dialog?.kind == PageDialog.Kind.Prompt("Ada"))
        dialog?.let { pages.answer(it.id, PageDialogResponse.Accept("Grace")) }
        check("prompt's answer", waitUntil { js("window.answer") == "\"Grace\"" })
        pages.setDialogsAllowed(false)
        run("setTimeout(() => { window.answer = confirm('Hidden') })")
        check("held back dialog", waitUntil { js("window.answer") == "false" } && dialog == null)
        pages.setDialogsAllowed(true)
        run("setTimeout(() => { location.href = 'openarc-check://hello' })")
        check("another app's address", waitFor { dialog?.kind == PageDialog.Kind.OpenApp } && states["a"]?.title == "Second")
        dialog?.let { pages.answer(it.id, PageDialogResponse.Cancel) }
    }

    /** A script's click is no tap, so WebView blocks its window; a real tap opens one (mode touch). */
    private suspend fun popups() {
        tap("popup")
        check("popup", waitFor { popup != null })
        val id = popup ?: return
        check("popup's page", id) { title == "Popup" && url?.endsWith("/popup.html") == true }
        pages.select(id)
        js("document.querySelector('button').click()", id)
        check("popup closes itself", waitFor { id in closed })
        pages.select("a")
        tap("full")
        check("fullscreen", waitFor { isFullscreen })
        check("fullscreen ends", pages.exitFullscreen() && !isFullscreen)
        delay(500)
    }

    private suspend fun permissions() {
        engine.setPermission(server.url, PagePermission.LOCATION, null)
        run("navigator.geolocation.getCurrentPosition(() => {}, e => { window.denied = e.code })")
        check("location question", waitFor { permission != null } && permission?.permissions == setOf(PagePermission.LOCATION))
        permission?.let { pages.answerPermission(it.id, emptySet(), remember = true) }
        check("location refused", waitUntil { js("window.denied") == "1" })
        check("answer remembered", engine.permissions(server.url) == mapOf(PagePermission.LOCATION to false))
        run("navigator.mediaDevices.getUserMedia({ video: true, audio: true }).catch(e => { window.media = e.name })")
        val asked = waitUntil { permission != null || js("window.media") != "null" }
        if (js("window.media") == "\"NotFoundError\"") return log("skipped camera question: no camera here")
        check("camera question", asked && permission?.permissions == setOf(PagePermission.CAMERA, PagePermission.MICROPHONE))
        permission?.let { pages.answerPermission(it.id, emptySet(), remember = false) }
    }

    private suspend fun translation() {
        pages.load("a", "${server.url}/skipped.html")
        check("French page", "a") { title == "La pieuvre" && !isLoading }
        val texts = answer<PageText?> { pages.pageText("a", it) }?.texts.orEmpty()
        val words = texts.map { it.trim() }.filter { it.isNotEmpty() }
        check("text to translate $words", "Bonjour tout le monde" in words && "Pas moi" !in words)
        pages.applyTranslation("a", 0, texts.map { "Hello" })
        check("translated", "a") { isTranslated }
        pages.load("a", "${server.url}/second.html")
        check("a new page ends the translation", "a") { title == "Second" && !isTranslated }
        pages.setReading("a", true)
        check("reader of the second page", "a") { isReading }
        pages.load("a", "${server.url}/article.html")
        check("a new page ends the reader", "a") { title == "Der Apfelbaum" && !isReading }
        pages.load("a", "${server.url}/second.html")
        check("back on the second page", "a") { title == "Second" && !isLoading }
    }

    private suspend fun downloads() {
        pages.select("c")
        js("location.href = '/file'", "c")
        check("download", waitFor { download?.status == EngineDownload.Status.RUNNING } && download?.fileName == "bericht.bin")
        check("the page stays", states["c"]?.url?.endsWith("/cookie") == true && states["c"]?.isLoading == false)
        waitFor { (download?.receivedBytes ?: 0) > 0 }
        download?.let { engine.downloads.pause(it.id) }
        delay(300)
        pausedAt = download?.receivedBytes ?: 0
        check("paused at $pausedAt", download?.status == EngineDownload.Status.PAUSED)
        download?.let { engine.downloads.resume(it.id) }
        check("resumed to the end", waitFor { download?.status == EngineDownload.Status.COMPLETED })
        check("whole file", download?.path?.let { File(it).readBytes().contentEquals(CheckServer.FILE) } == true)
        js("const l = document.createElement('a'); l.href = URL.createObjectURL(new Blob(['hallo'], {type: 'text/plain'})); l.download = 'x.txt'; l.click()", "c")
        check("file the page made", waitFor { download?.mimeType == "text/plain" && download?.status == EngineDownload.Status.COMPLETED })
        check("its text", download?.path?.let { File(it).readText() } == "hallo")
    }

    private fun rules(): ContentBlockingRules {
        val file = File(cacheDir, "check-list.txt").apply { writeText("/ads/*\$image\n##.ad-banner\n") }
        val list = ContentBlockingRules.FilterList("check", ContentBlockingRules.Kind.ADS, file.path, "1")
        return ContentBlockingRules(listOf(list), emptySet(), emptyMap())
    }

    // Helpers

    /** A CSS length as JSON; Chromium rounds a safe area up. */
    private fun isBarHeight(length: String?): Boolean =
        length?.trim('"')?.removeSuffix("px")?.toFloatOrNull()?.let { abs(it - 200 / resources.displayMetrics.density) < 1 } == true

    private fun closedPort() = java.net.ServerSocket(0).use { it.localPort }

    private fun log(text: String) {
        Log.i("EngineCheck", text)
    }

    private fun check(name: String, isRight: Boolean) {
        if (!isRight) failures++
        log("${if (isRight) "ok" else "FAILED"} $name")
    }

    private suspend fun check(name: String, id: String, test: PageState.() -> Boolean) {
        val isRight = waitFor { states[id]?.test() == true }
        check(name, isRight)
        if (!isRight) log("  state: ${states[id]}")
    }

    private suspend fun waitFor(test: () -> Boolean) = waitUntil { test() }

    private suspend fun waitUntil(test: suspend () -> Boolean): Boolean = withTimeoutOrNull(8000) {
        while (!test()) delay(50)
        true
    } == true

    private suspend fun <T> answer(ask: ((T) -> Unit) -> Unit): T? = withTimeoutOrNull(8000) {
        suspendCancellableCoroutine { waiting -> ask { if (waiting.isActive) waiting.resume(it) } }
    }

    private suspend fun picture(id: String) = answer<Bitmap?> { pages.snapshot(id, null, 400, it) }

    @AnyThread
    @SuppressLint("ThreadConstraint", "WrongThread")
    private fun save(name: String, picture: Bitmap?) {
        File(filesDir, "$name.png").outputStream().use { picture?.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private suspend fun js(script: String, id: String = "a"): String? = answer { pages.evaluate(id, script, it) }

    /** For a script that ends in a question, whose answer comes later. */
    private fun run(script: String) = pages.evaluate("a", script) {}

    private suspend fun tap(element: String) {
        val box = js("(r => [r.x + r.width / 2, r.y + r.height / 2])(document.getElementById('$element').getBoundingClientRect())")
        val (x, y) = box.orEmpty().trim('[', ']').split(',').map { it.toFloat() * resources.displayMetrics.density }
        val now = android.os.SystemClock.uptimeMillis()
        for ((action, time) in listOf(android.view.MotionEvent.ACTION_DOWN to now, android.view.MotionEvent.ACTION_UP to now + 50)) {
            val event = android.view.MotionEvent.obtain(now, time, action, x, y + 120, 0)
            pages.view.dispatchTouchEvent(event)
            event.recycle()
        }
    }

    // Events

    override fun onState(pageId: String, state: PageState) {
        states[pageId] = state
    }

    override fun onClosed(pageId: String) {
        closed += pageId
    }

    override fun onPopupCreated(pageId: String, url: String?, openerId: String?, inBackground: Boolean) {
        popup = pageId
    }

    override fun onDialog(dialog: PageDialog) {
        this.dialog = dialog
    }

    override fun onDialogGone(id: String) {
        dialog = null
    }

    override fun onAuthentication(request: PageAuthentication) {
        authentication = request
    }

    override fun onAuthenticationGone(id: String) {
        authentication = null
    }

    override fun onOpenInNewTab(url: String, inBackground: Boolean, isPrivate: Boolean) = log("new tab $url")

    override fun onActivate(pageId: String) = log("activate $pageId")

    override fun onLongPress(hit: PageHit) = log("long press $hit")

    override fun onPermissionRequest(request: PagePermissionRequest) {
        permission = request
    }

    override fun onPermissionRequestGone(id: String) {
        permission = null
    }

    override fun onFullscreen(pageId: String, isFullscreen: Boolean) {
        this.isFullscreen = isFullscreen
    }

    override fun onScroll(pageId: String, scroll: PageScroll) = log("scroll $scroll")

    override fun onPull(pageId: String, distance: Float, released: Boolean) {
        log("pull $distance released $released")
        pages.setPullOffset(if (released) 0f else distance / 2)
    }

    override fun onAsk(download: EngineDownload, answer: (Boolean) -> Unit) = answer(true)

    override fun onChanged(download: EngineDownload) {
        this.download = download
    }
}
