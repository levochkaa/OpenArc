package com.levochkaa.openarc.gallery

import android.app.Activity
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.system.ErrnoException
import android.system.OsConstants
import android.view.Gravity
import android.view.View
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.core.content.edit
import androidx.core.graphics.createBitmap
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.Account
import com.levochkaa.openarc.data.AccountProvider
import com.levochkaa.openarc.data.AccountState
import com.levochkaa.openarc.data.LinkedProvider
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.SignInMethods
import com.levochkaa.openarc.data.SyncState
import com.levochkaa.openarc.data.ai.AiRequest
import com.levochkaa.openarc.data.ai.AiServices
import com.levochkaa.openarc.data.ai.NoTranslationEngine
import com.levochkaa.openarc.data.ai.OnDeviceModel
import com.levochkaa.openarc.data.ai.OnDeviceState
import com.levochkaa.openarc.data.ai.SecretStore
import com.levochkaa.openarc.data.ai.TranslationEngine
import com.levochkaa.openarc.data.downloads.Downloads
import com.levochkaa.openarc.data.downloads.PublicFolder
import com.levochkaa.openarc.data.privacy.Privacy
import com.levochkaa.openarc.data.privacy.SiteChoices
import com.levochkaa.openarc.data.search.SiteSearches
import com.levochkaa.openarc.data.tips.Tip
import com.levochkaa.openarc.data.tips.TipJar
import com.levochkaa.openarc.data.tips.TipOutcome
import com.levochkaa.openarc.data.updates.AppUpdates
import com.levochkaa.openarc.data.updates.UsageMarks
import com.levochkaa.openarc.engine.AdaptiveDarkMode
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.ContentBlockingRules
import com.levochkaa.openarc.engine.EngineCapability
import com.levochkaa.openarc.engine.EngineDownload
import com.levochkaa.openarc.engine.EngineDownloads
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.WebsiteData
import com.levochkaa.openarc.engine.WebsiteDataKind
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.switcher.Favicons
import com.levochkaa.openarc.ui.switcher.Thumbnails
import java.io.File
import java.io.IOException
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient

/** The process's services with nothing real behind them: no web, no account server, no AI provider. */
fun fakeServices(context: Context, ai: ((Settings) -> AiServices)? = null): Services {
    val application = context.applicationContext
    val settings = Settings(application)
    // No welcome and no tips over the screen to look at; ExtrasActivity shows them.
    settings.preferences.edit { putBoolean("browser.mobile.onboardingDone", true).putInt("BrowserMobileTips.shown", 99) }
    val engine = FakeEngine(application)
    return Services(
        settings = settings,
        account = FakeAccount(),
        engine = engine,
        siteSearches = SiteSearches(settings),
        ai = ai?.invoke(settings) ?: AiServices(
            application, settings, MainScope(), FakeOnDeviceModel(), FakeTranslation, MemorySecrets(),
            client = OkHttpClient.Builder().addInterceptor { throw IOException("the gallery is offline") }.build(),
        ),
        privacy = Privacy(application, settings, engine, MainScope()),
        sites = SiteChoices(settings, engine, MainScope()),
        downloads = Downloads(application, engine.downloads, MainScope(), FakeFolder(application)),
        // Never started, so it asks nobody.
        updates = AppUpdates(application, settings, MainScope()),
        usageMarks = UsageMarks(application, settings, MainScope()),
        tips = FakeTipJar(),
        favicons = fakeFavicons(application),
        thumbnails = Thumbnails(application),
    )
}

/**
 * A window for one screen: the selected page fills it, and `Fakes.start` hands over the [Shell] once the tabs are back.
 *
 *     class MyActivity : ComponentActivity() {
 *         override fun onCreate(state: Bundle?) {
 *             super.onCreate(state)
 *             FakeShell.start(this) { shell -> Sheet.show(this, MyScreen(this, shell)) }
 *         }
 *     }
 */
class FakeShell private constructor(
    private val activity: ComponentActivity,
    val window: WindowView,
    override val services: Services,
    override val workspace: FakeWorkspace,
) : Shell {
    /** What [show] and [showPage] do; by default they only say so in a toast. */
    var onShow: (ShellScreen) -> Unit = { toast("show $it") }
    var onShowPage: () -> Unit = { toast("show the page") }

    val account: FakeAccount get() = services.account as FakeAccount

    val transfers: FakeDownloads get() = services.engine.downloads as FakeDownloads

    override fun open(url: String, isPrivate: Boolean) {
        workspace.submitInNewTab(url, isPrivate)
        onShowPage()
    }

    override fun openInBackground(url: String) = workspace.openLink(url, inBackground = true)

    override fun showPage() = onShowPage()

    override fun show(screen: ShellScreen) = onShow(screen)

    override fun toast(text: String, symbol: String?, action: ToastAction?) {
        var isUsed = false
        val pill = activity.row {
            background = rounded(0xE6303034.toInt(), dp(24f))
            padding(dp(20), dp(12))
            addView(context.text(TextStyle.SUBHEADLINE, text) { Color.WHITE }, linear(WRAP))
            if (action != null) {
                addView(context.text(TextStyle.SUBHEADLINE, action.title) { it.blue }, linear(WRAP).apply { marginStart = dp(16) })
                setOnClickListener {
                    isUsed = true
                    window.top.removeView(this)
                    action.run()
                }
            }
        }
        window.top.addView(pill, frame(WRAP, WRAP, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply { bottomMargin = activity.dp(100) })
        pill.postDelayed({
            window.top.removeView(pill)
            if (!isUsed) action?.onLeave?.invoke()
        }, 2500)
    }

    override fun share(url: String, title: String?, anchor: View?) = toast("share $url")

    override val pageFrame: Rect get() = Rect(0, 0, window.width, window.height)

    companion object {
        private var services: Services? = null

        fun start(activity: ComponentActivity, make: (Context) -> Services = ::fakeServices, ready: (FakeShell) -> Unit) {
            activity.enableEdgeToEdge()
            val window = activity.fakeWindow()
            activity.setContentView(window)
            val services = services ?: make(activity).also { services = it }
            activity.lifecycleScope.launch {
                val workspace = FakeWorkspace.create(activity, services.engine, services)
                window.content.addView(workspace.engine.view, frame())
                window.post { ready(FakeShell(activity, window, services, workspace)) }
            }
        }
    }
}

/** Takes a second to sell a tip; the largest one always fails. */
class FakeTipJar : TipJar {
    override val tips = MutableStateFlow(
        Tip.Size.entries.zip(listOf("$2.99", "$4.99", "$9.99", "$24.99"), ::Tip),
    )

    override fun refresh() = Unit

    override suspend fun buy(activity: Activity, tip: Tip): TipOutcome {
        delay(1000)
        return if (tip.size == Tip.Size.HUGE) TipOutcome.FAILED else TipOutcome.PAID
    }
}

class FakeEngine(context: Context) : BrowserEngine {
    override val capabilities = setOf(EngineCapability.PROTECTED_MEDIA, EngineCapability.PICTURE_IN_PICTURE)
    override val versionName = "Chromium 160.0.8195.45"
    override val downloads = FakeDownloads(context)
    override val extensions: EngineExtensions = FakeExtensions(context)
    private val permissions = mutableMapOf<String, Map<PagePermission, Boolean>>()

    override fun createPageEngine(activity: Activity): PageEngine = FakePageEngine(activity)

    override fun setContentBlocking(rules: ContentBlockingRules) {}

    override fun setAdaptiveDarkMode(settings: AdaptiveDarkMode) {}


    override fun clearWebsiteData(completion: () -> Unit) = clearWebsiteData(WebsiteDataKind.entries.toSet(), completion)

    private var data = listOf("wikipedia.org", "github.com", "accounts.google.com", "youtube.com", "news.ycombinator.com").mapIndexed { index, host ->
        WebsiteData(host, WebsiteData.Kind.entries.take(index + 1).toSet())
    }

    override fun clearWebsiteData(kinds: Set<WebsiteDataKind>, completion: () -> Unit) {
        if (WebsiteDataKind.SITE_DATA in kinds) data = emptyList()
        Handler(Looper.getMainLooper()).postDelayed(completion, 1500)
    }

    override fun websiteData(completion: (List<WebsiteData>) -> Unit) = completion(data)

    override fun removeWebsiteData(host: String, completion: () -> Unit) {
        data = data.filter { it.host != host }
        completion()
    }

    override fun permissions(origin: String) = permissions[origin].orEmpty()

    override fun setPermission(origin: String, permission: PagePermission, allowed: Boolean?) {
        val others = permissions(origin) - permission
        permissions[origin] = if (allowed == null) others else others + (permission to allowed)
    }
}

/** Transfers of made-up bytes: a fifth of a file each half second. `unknown` in an address hides its size, `fail` stops it. */
class FakeDownloads(context: Context) : EngineDownloads {
    override var listener: EngineDownloads.Listener? = null
    private val folder = File(context.cacheDir, "transfers").apply { mkdirs() }
    private val transfers = mutableMapOf<String, EngineDownload>()
    private val handler = Handler(Looper.getMainLooper())
    private var count = 0

    /** How many bytes [start] promises. */
    var size = 3_000_000L

    override fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean) {
        val id = "transfer${++count}"
        val name = suggestedName ?: url.substringAfterLast('/')
        val type = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.'))
        val total = size.takeIf { "unknown" !in url }
        val path = File(folder, id).path
        val download = EngineDownload(id, url, name, type, 0, total, EngineDownload.Status.ASKING, path, isPrivate = isPrivate)
        transfers[id] = download
        val answer = { accepted: Boolean ->
            if (accepted) resume(id) else cancel(id)
        }
        listener?.onAsk(download, answer) ?: answer(true)
    }

    override fun pause(id: String) = change(id) { it.copy(status = EngineDownload.Status.PAUSED) }

    override fun resume(id: String) {
        change(id) { it.copy(status = EngineDownload.Status.RUNNING) }
        handler.postDelayed({ step(id) }, 500)
    }

    override fun cancel(id: String) = change(id) { it.copy(status = EngineDownload.Status.CANCELLED) }

    private fun step(id: String) {
        val download = transfers[id]?.takeIf { it.status == EngineDownload.Status.RUNNING } ?: return
        val received = download.receivedBytes + size / 5
        when {
            "fail" in download.url && received > size / 2 ->
                change(id) { it.copy(status = EngineDownload.Status.FAILED, error = "The connection was lost.") }
            received < size -> {
                change(id) { it.copy(receivedBytes = received) }
                handler.postDelayed({ step(id) }, 500)
            }
            else -> {
                File(checkNotNull(download.path)).writeBytes(ByteArray(size.toInt()))
                change(id) { it.copy(receivedBytes = size, totalBytes = size, status = EngineDownload.Status.COMPLETED) }
            }
        }
    }

    private fun change(id: String, new: (EngineDownload) -> EngineDownload) {
        val download = transfers[id]?.let(new) ?: return
        transfers[id] = download
        listener?.onChanged(download)
    }
}

/** Stands in for the public Downloads folder, which apksim's media store does not have. */
class FakeFolder(context: Context) : PublicFolder {
    private val folder = File(context.filesDir, "Downloads").apply { mkdirs() }

    /** A file keeps its address with its new name. */
    private val renamed = mutableMapOf<Uri, String>()

    override fun save(file: File, fileName: String, mimeType: String): PublicFolder.Saved {
        val copy = file.copyTo(File(folder, fileName), overwrite = true)
        return PublicFolder.Saved(Uri.parse("content://gallery/${Uri.encode(fileName)}"), fileName, copy.length())
    }

    private fun file(uri: Uri) = File(folder, renamed[uri] ?: checkNotNull(uri.lastPathSegment))

    override fun exists(uri: Uri) = file(uri).exists()

    override fun delete(uri: Uri): Boolean = file(uri).delete()

    override fun rename(uri: Uri, fileName: String, mimeType: String): String? {
        if (!file(uri).renameTo(File(folder, fileName))) return null
        renamed[uri] = fileName
        return fileName
    }

    override fun removeUnfinished() {}
}

/** An account whose server says yes to everything after a moment. [state] can be set to any other state to look at. */
class FakeAccount : Account {
    override val state = MutableStateFlow(AccountState(isConfigured = true, serverUrl = "https://sync.example.com"))

    /** The next request fails with this text. */
    var nextError: String? = null

    private suspend fun request(change: (AccountState) -> AccountState) {
        state.update { it.copy(isSigningIn = true, error = null) }
        delay(900)
        val error = nextError
        nextError = null
        state.update { (if (error == null) change(it) else it.copy(error = error)).copy(isSigningIn = false) }
    }

    override suspend fun loadProviders() {
        delay(500)
        state.update { it.copy(providers = AccountProvider.entries) }
    }

    override suspend fun startWebSignIn(provider: AccountProvider): String? {
        request { signedIn(it, "lee@example.com") }
        return null
    }

    override suspend fun loadSignInMethods() {
        delay(300)
        state.update {
            it.copy(methods = it.methods ?: SignInMethods(it.email, listOf(linked(AccountProvider.APPLE)), AccountProvider.entries))
        }
    }

    override suspend fun startLinking(provider: AccountProvider): String? {
        change { it + linked(provider) }
        return null
    }

    override suspend fun unlink(provider: AccountProvider) = change { it.filter { method -> method.provider != provider } }

    private suspend fun change(change: (List<LinkedProvider>) -> List<LinkedProvider>) = request {
        it.copy(methods = it.methods?.copy(linked = change(it.methods?.linked.orEmpty())))
    }

    private fun linked(provider: AccountProvider) =
        LinkedProvider(provider, "lee.${provider.name.lowercase()}@example.com", canUnlink = true)

    override suspend fun finishWebSignIn(callback: String): Boolean {
        request { signedIn(it, "lee@example.com") }
        return true
    }

    override suspend fun requestEmailCode(email: String) = request { it.copy(emailSignIn = email, canResendCode = false) }

    override suspend fun signIn(email: String, code: String) = request { signedIn(it, email) }

    private fun signedIn(state: AccountState, email: String) =
        state.copy(email = email, userId = "user", emailSignIn = null, sync = SyncState.NEEDS_CONFIRMATION)

    override fun cancelSignIn() = state.update { it.copy(isSigningIn = false) }

    override fun cancelEmailSignIn() = state.update { it.copy(isSigningIn = false, emailSignIn = null, error = null) }

    override fun enableSync() = state.update { it.copy(sync = SyncState.ON, lastSync = System.currentTimeMillis()) }

    override fun pauseSync() = state.update { it.copy(sync = SyncState.PAUSED) }

    override fun resumeSync() = enableSync()

    override fun retrySync() = state.update { it.copy(error = null, lastSync = System.currentTimeMillis()) }

    override fun signOut() = state.update { it.copy(email = null, userId = null, methods = null, sync = SyncState.OFF, error = null) }

    override suspend fun deleteAccount(erasingWebsiteData: Boolean): Boolean {
        state.update { it.copy(isDeleting = true) }
        delay(1200)
        state.update { it.copy(isDeleting = false) }
        signOut()
        return true
    }

    override fun setServer(url: String): Boolean {
        if (!url.startsWith("https://")) return false
        state.update { it.copy(serverUrl = url) }
        return true
    }

    override fun clearError() = state.update { it.copy(error = null) }
}

/** Answers every question with the same few sentences, a word at a time. */
class FakeOnDeviceModel : OnDeviceModel {
    override val state: StateFlow<OnDeviceState> = MutableStateFlow(OnDeviceState.Ready)

    override suspend fun refresh() = state.value

    override suspend fun download() {}

    override fun stream(request: AiRequest) = flow {
        val answer = StringBuilder()
        for (word in ANSWER.split(' ')) {
            delay(40)
            answer.append(word).append(' ')
            emit(answer.toString().trimEnd())
        }
    }

    private companion object {
        const val ANSWER = "An octopus has **three hearts**: two pump blood through the gills and one through the body.\n\n" +
            "- Its blood is blue, because it carries oxygen with copper.\n- Each arm has its own cluster of neurons.\n\n" +
            "It stops one heart when it swims, so it prefers to crawl."
    }
}

/** [problem] `full` or `broken` fails each write. */
class MemorySecrets(private val problem: String? = null) : SecretStore {
    private val values = java.util.concurrent.ConcurrentHashMap<String, String>()

    override fun read(name: String): String? = values[name]

    override fun write(name: String, value: String?) {
        if (value != null && problem != null) {
            throw IOException(problem, ErrnoException("write", if (problem == "full") OsConstants.ENOSPC else OsConstants.EIO))
        }
        if (value == null) values.remove(name) else values[name] = value
    }
}

/** Icons for the made-up sites: a letter on the site's color. The two last ones have none, as some sites do. */
private fun fakeFavicons(context: Context): Favicons {
    val folder = File(context.cacheDir, "Favicons").apply { mkdirs() }
    val hosts = FakePage.TITLES.keys.map { it.substringBefore('/') }.distinct()
    for (host in hosts.dropLast(2)) {
        val file = File(folder, Uri.encode(host) + ".png")
        if (file.exists()) continue
        val icon = createBitmap(64, 64)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = FakePage.color(host) }
        Canvas(icon).apply {
            drawRoundRect(0f, 0f, 64f, 64f, 14f, 14f, paint)
            paint.color = Color.WHITE
            paint.textSize = 42f
            paint.textAlign = Paint.Align.CENTER
            paint.typeface = Typeface.DEFAULT_BOLD
            drawText(host.substringBeforeLast('.').substringAfterLast('.').take(1).uppercase(), 32f, 47f, paint)
        }
        file.outputStream().use { icon.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
    val offline = OkHttpClient.Builder().addInterceptor { throw IOException("the gallery is offline") }.build()
    return Favicons(context, offline)
}

/** Knows the languages and translates nothing. */
private object FakeTranslation : TranslationEngine by NoTranslationEngine {
    override val languages = listOf("ar", "de", "en", "es", "fr", "it", "ja", "ko", "pl", "pt", "ru", "tr", "uk", "zh")
}
