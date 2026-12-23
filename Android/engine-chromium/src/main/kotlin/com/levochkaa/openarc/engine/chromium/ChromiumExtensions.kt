package com.levochkaa.openarc.engine.chromium

import com.levochkaa.openarc.bridge.ExtensionsBridge
import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.util.Size
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.widget.FrameLayout
import com.levochkaa.openarc.engine.EngineExtension
import com.levochkaa.openarc.engine.EngineExtensionAction
import com.levochkaa.openarc.engine.EngineExtensionPopup
import com.levochkaa.openarc.engine.EngineExtensionPrompt
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.ExtensionSites
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID
import java.util.zip.ZipInputStream
import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.chromium.base.version_info.VersionInfo
import org.chromium.chrome.browser.ui.browser_window.ChromeAndroidTask
import org.chromium.chrome.browser.ui.browser_window.ChromeAndroidTaskFeature
import org.chromium.chrome.browser.ui.browser_window.ChromeAndroidTaskFeatureKey
import org.chromium.chrome.browser.ui.extensions.ExtensionActionPopupContents
import org.chromium.chrome.browser.ui.extensions.ExtensionsToolbarBridge
import org.chromium.chrome.browser.ui.toolbar.InvocationSource
import org.chromium.components.embedder_support.view.ContentView
import org.chromium.components.thinwebview.ThinWebView
import org.chromium.components.thinwebview.ThinWebViewAttachParams
import org.chromium.components.thinwebview.ThinWebViewConstraints
import org.chromium.components.thinwebview.ThinWebViewFactory
import org.chromium.content_public.browser.HostZoomMap
import org.chromium.content_public.browser.WebContents
import org.chromium.ui.base.ActivityWindowAndroid
import org.chromium.ui.base.ViewAndroidDelegate
import org.chromium.ui.modaldialog.ModalDialogManager
import org.json.JSONArray
import org.json.JSONObject
import uniffi.openarc_core.coreWebExtensionChromeDownloadUrl

/**
 * The regular profile's extensions. Chromium asks for an extension's permissions in its own dialog, whether it comes
 * from the Chrome Web Store's page, from [install] or from a file.
 */
class ChromiumExtensions internal constructor(private val engine: ChromiumEngine) : EngineExtensions {
    private val scope: CoroutineScope = MainScope()
    private val shown = MutableStateFlow<List<EngineExtension>>(emptyList())
    private var options = emptyMap<String, String>()
    private var folders = emptyMap<String, File>()
    private var reading: Job? = null
    private var bridge: ExtensionsBridge? = null

    override val installed: StateFlow<List<EngineExtension>> = shown

    init {
        engine.whenStarted { profile ->
            bridge = ExtensionsBridge(profile, ::refresh)
            refresh()
        }
    }

    private fun refresh() {
        val list = JSONArray(bridge?.list() ?: return)
        val rows = List(list.length(), list::getJSONObject)
        options = rows.filter { it.has("options") }.associate { it.getString("id") to it.getString("options") }
        folders = rows.filter { it.has("folder") }.associate { it.getString("id") to File(it.getString("folder")) }
        // Changes come in quick succession, and an older list must not land over a newer one.
        reading?.cancel()
        reading = scope.launch { shown.value = withContext(Dispatchers.IO) { rows.map(::extension) } }
    }

    private fun extension(row: JSONObject) = EngineExtension(
        id = row.getString("id"),
        name = row.getString("name"),
        version = row.getString("version"),
        description = row.getString("description"),
        isEnabled = row.getBoolean("enabled"),
        isAllowedInPrivate = row.getBoolean("private"),
        permissions = row.getJSONArray("permissions").let { names -> List(names.length(), names::getString) },
        icon = row.optString("icon").ifEmpty { null }?.let { path ->
            try {
                File(path).readBytes()
            } catch (_: IOException) {
                null
            }
        },
        hasOptions = row.has("options"),
        sites = row.optJSONArray("sites")?.let { hosts ->
            ExtensionSites(row.getBoolean("limited"), List(hosts.length(), hosts::getString))
        },
    )

    // Installing

    override fun install(
        storeId: String,
        confirm: (EngineExtensionPrompt, (Boolean) -> Unit) -> Unit,
        completion: (Result<Unit>) -> Unit,
    ) {
        scope.launch {
            val file = folder().resolve("$storeId.crx")
            try {
                withContext(Dispatchers.IO) { fetch(storeId, file) }
            } catch (error: IOException) {
                return@launch completion(Result.failure(error))
            }
            install(file) {
                file.delete()
                completion(it)
            }
        }
    }

    private fun fetch(storeId: String, file: File) {
        val address = coreWebExtensionChromeDownloadUrl(storeId) ?: throw IOException("Not an extension's id")
        val connection = URL(address).openConnection() as HttpURLConnection
        try {
            if (connection.responseCode != HttpURLConnection.HTTP_OK) throw IOException("HTTP ${connection.responseCode}")
            connection.inputStream.use { input -> file.outputStream().use(input::copyTo) }
        } finally {
            connection.disconnect()
        }
    }

    /** A .crx, or an unpacked extension in a .zip: Android's file picker hands over no folder Chromium could read. */
    override fun install(context: Context, file: Uri, completion: (Result<Unit>) -> Unit) {
        scope.launch {
            val picked = try {
                withContext(Dispatchers.IO) { copy(context, file) }
            } catch (error: IOException) {
                return@launch completion(Result.failure(error))
            }
            install(picked) {
                if (it.isFailure || picked.isFile) scope.launch { delete(picked) }
                completion(it)
            }
        }
    }

    // Chromium names an extension's folder by its real path.
    private val unpacked by lazy { engine.context.filesDir.canonicalFile.resolve("Unpacked Extensions") }

    /** The file, or everything that came out of the archive the folder is from. */
    private suspend fun delete(picked: File) = withContext(Dispatchers.IO) {
        generateSequence(picked, File::getParentFile).firstOrNull { it.parentFile == unpacked }.let { it ?: picked }.deleteRecursively()
    }

    private fun copy(context: Context, uri: Uri): File {
        val input = context.contentResolver.openInputStream(uri) ?: throw IOException("The file cannot be read")
        val name = UUID.randomUUID().toString()
        val copy = folder().resolve("$name.crx")
        input.use { source -> copy.outputStream().use(source::copyTo) }
        val start = ByteArray(2)
        copy.inputStream().use { it.read(start) }
        if (String(start, Charsets.ISO_8859_1) != "PK") return copy
        // An unpacked extension runs from its folder, so it stays.
        val folder = unpacked.resolve(name)
        try {
            unzip(copy, folder)
        } catch (error: IOException) {
            folder.deleteRecursively()
            throw error
        } finally {
            copy.delete()
        }
        return folder.walkTopDown().filter { it.name == "manifest.json" }.minByOrNull { it.path.count('/'::equals) }?.parentFile
            ?: throw IOException("The archive has no manifest.json").also { folder.deleteRecursively() }
    }

    private fun unzip(archive: File, folder: File) {
        val root = folder.canonicalPath + File.separator
        ZipInputStream(archive.inputStream().buffered()).use { zip ->
            generateSequence(zip::getNextEntry).forEach { entry ->
                val file = folder.resolve(entry.name)
                // A name may climb out of the folder.
                if (!file.canonicalPath.startsWith(root)) throw IOException("The archive is damaged")
                if (entry.isDirectory) {
                    file.mkdirs()
                } else {
                    file.parentFile?.mkdirs()
                    file.outputStream().use(zip::copyTo)
                }
            }
        }
    }

    private fun folder() = engine.context.cacheDir.resolve("Extensions").apply { mkdirs() }

    private fun install(file: File, completion: (Result<Unit>) -> Unit) {
        val contents = engine.pageEngines.firstNotNullOfOrNull { it.selectedPage?.tab?.webContents }
            ?: engine.pageEngines.firstNotNullOfOrNull { pages -> pages.livePages.firstNotNullOfOrNull { it.tab?.webContents } }
        val bridge = bridge
        if (contents == null || bridge == null) {
            return completion(Result.failure(IOException("Open a page first")))
        }
        bridge.install(contents, file.path) { problem ->
            completion(if (problem == null) Result.success(Unit) else Result.failure(IOException(problem)))
        }
    }

    // What is installed

    override fun uninstall(id: String) {
        // Chromium leaves an unpacked extension's folder alone, as a developer's own.
        val folder = folders[id]?.takeIf { it.startsWith(unpacked) }
        bridge?.uninstall(id)
        if (folder != null) scope.launch { delete(folder) }
    }

    override fun setEnabled(id: String, isEnabled: Boolean) {
        bridge?.setEnabled(id, isEnabled)
    }

    override fun setAllowedInPrivate(id: String, isAllowed: Boolean) {
        bridge?.setAllowedInPrivate(id, isAllowed)
    }

    override fun setSitesLimited(id: String, isLimited: Boolean) {
        bridge?.setLimited(id, isLimited)
        refresh()
    }

    override fun setSiteAllowed(id: String, host: String, isAllowed: Boolean) {
        bridge?.setSiteAllowed(id, host, isAllowed)
        refresh()
    }

    override fun checkForUpdates(completion: (updated: Int) -> Unit) {
        val bridge = bridge ?: return completion(0)
        val versions = versions()
        bridge.checkForUpdates { completion(versions().count { (id, version) -> versions[id].let { it != null && it != version } }) }
    }

    private fun versions(): Map<String, String> {
        val list = JSONArray(bridge?.list() ?: return emptyMap())
        return List(list.length(), list::getJSONObject).associate { it.getString("id") to it.getString("version") }
    }

    override fun optionsUrl(id: String): String? = options[id]

    // The toolbar

    override val actionsRevision = MutableStateFlow(0)

    override fun actions(pageId: String): List<EngineExtensionAction> {
        val (toolbar, page) = toolbar(pageId) ?: return emptyList()
        // The window's toolbar has the buttons of every extension, for a private tab too.
        val allowed = installed.value.filter { it.isAllowedInPrivate }.map { it.id }
        return toolbar.actions(page).filter { !page.isPrivate || it.extensionId in allowed }
    }

    override fun perform(extensionId: String, pageId: String, showPopup: (EngineExtensionPopup) -> Unit) {
        toolbar(pageId)?.first?.perform(extensionId, showPopup)
    }

    private fun toolbar(pageId: String): Pair<ChromiumToolbar, ChromiumPage>? {
        val pages = engine.pageEngines.firstOrNull { it.page(pageId) != null } ?: return null
        return (pages.toolbar ?: return null) to (pages.page(pageId) ?: return null)
    }
}

/** A window's extension buttons. Chromium ends them right before the window: it stops the app if they outlive it. */
internal class ChromiumToolbar private constructor(private val pages: ChromiumPageEngine, task: ChromeAndroidTask) :
    ChromeAndroidTaskFeature, ExtensionsToolbarBridge.ActionListDelegate, ExtensionsToolbarBridge.Observer {
    private val activity = pages.activity
    private val bridge = ExtensionsToolbarBridge(task, activity.originalProfile)
    private var showPopup: ((EngineExtensionPopup) -> Unit)? = null
    private var popup: ChromiumExtensionPopup? = null

    init {
        bridge.setActionListDelegate(this)
        // Chromium closes its menu before a popup and expects one to be there.
        bridge.setMenuDelegate {}
        bridge.addObserver(this)
    }

    override fun onActionUpdated(actionId: String) {
        pages.engine.extensions.actionsRevision.value++
    }

    override fun onAddedToTask(initInfo: ChromeAndroidTaskFeature.InitInfo) = Unit

    override fun onFeatureRemoved() {
        pages.toolbar = null
        popup?.close()
        bridge.destroy()
    }

    fun actions(page: ChromiumPage): List<EngineExtensionAction> {
        val contents = page.tab?.webContents
        return bridge.allActionIds.mapNotNull { id ->
            val action = bridge.getAction(id, contents) ?: return@mapNotNull null
            // The picture has the badge in it.
            val icon = bridge.getIcon(id, contents, ICON_DP, ICON_DP, activity.resources.displayMetrics.density)
            EngineExtensionAction(id, action.title, icon?.png(), badge = null, badgeColor = null, isEnabled = true)
        }
    }

    fun perform(id: String, showPopup: (EngineExtensionPopup) -> Unit) {
        this.showPopup = showPopup
        bridge.executeUserAction(id, InvocationSource.TOOLBAR_BUTTON)
    }

    override fun triggerPopup(actionId: String, popupContents: ExtensionActionPopupContents, inspectWithDevTools: Boolean) {
        popup?.close()
        val show = showPopup ?: return popupContents.destroy()
        val shown = ChromiumExtensionPopup(activity, popupContents) { popup = null }
        popup = shown
        show(shown)
        popupContents.loadInitialPage()
    }

    /** The browser's own menu has what Chrome's button menu does. */
    override fun showContextMenu(actionId: String) = Unit

    override fun hasPoppedOutAction() = false

    override fun hideActivePopup() {
        popup?.close()
    }

    override fun hasActivePopup() = popup != null

    private fun Bitmap.png(): ByteArray = ByteArrayOutputStream().also { compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()

    companion object {
        private const val ICON_DP = 28

        fun add(pages: ChromiumPageEngine, task: ChromeAndroidTask): ChromiumToolbar? {
            val activity = pages.activity
            val key = ChromeAndroidTaskFeatureKey(ChromiumToolbar::class.java, activity.originalProfile, activity.windowAndroid)
            return task.addFeature(key) { ChromiumToolbar(pages, task) } as ChromiumToolbar?
        }
    }
}

/**
 * An extension's popup page in a view that takes the size the page asks for. Pages expect a computer's window: one wider
 * than the room there is is zoomed out until it fits, and a higher one scrolls.
 */
private class ChromiumExtensionPopup(
    private val host: ChromiumActivity,
    private val contents: ExtensionActionPopupContents,
    private val onDestroyed: () -> Unit,
) : EngineExtensionPopup, ExtensionActionPopupContents.Delegate {
    override val view = FrameLayout(host)
    override var onClosed: (() -> Unit)? = null

    private val window = object : ActivityWindowAndroid(host, false, host.intentRequestTracker, null, false) {
        override fun getModalDialogManager(): ModalDialogManager? = host.modalDialogManager
    }
    private val page: ContentView
    private val drawer: ThinWebView
    private var isClosed = false
    private var room = Size(0, 0)
    private var limit = MAXIMUM_HEIGHT_DP

    init {
        val webContents = contents.webContents
        page = ContentView.createContentView(host, webContents)
        webContents.setDelegates(
            VersionInfo.getProductVersion(),
            ViewAndroidDelegate.createBasicDelegate(page),
            page,
            window,
            WebContents.createDefaultInternalsHolder(),
        )
        drawer = ThinWebViewFactory.create(host, ThinWebViewConstraints(), window)
        drawer.attachWebContents(webContents, page, ThinWebViewAttachParams.Builder().build())
        val density = host.resources.displayMetrics.density
        view.minimumWidth = (MINIMUM_DP * density).roundToInt()
        view.minimumHeight = (MINIMUM_DP * density).roundToInt()
        view.addView(drawer.view, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        view.visibility = View.INVISIBLE
        contents.setDelegate(this)
    }

    override fun resizeDueToAutoResize(width: Int, height: Int) {
        val density = host.resources.displayMetrics.density
        val params = view.layoutParams ?: ViewGroup.LayoutParams(0, 0)
        params.width = (width * density).roundToInt()
        params.height = (height * density).roundToInt()
        view.layoutParams = params
        fit(width)
    }

    override fun setRoom(width: Int, height: Int) {
        if (room.width == width && room.height == height) return
        room = Size(width, height)
        // Not from within the measuring.
        view.post { fit(((view.layoutParams?.width ?: 0) / host.resources.displayMetrics.density).roundToInt()) }
    }

    /** [width]: what the page asks for at its present zoom. */
    private fun fit(width: Int) {
        if (isClosed || width <= 0 || room.width <= 0) return
        val density = host.resources.displayMetrics.density
        val zoom = ZOOM_STEP.pow(HostZoomMap.getZoomLevel(contents.webContents))
        val fitting = (room.width / density * zoom / width).coerceIn(MINIMUM_ZOOM, 1.0)
        if (abs(fitting - zoom) > 0.01) HostZoomMap.setZoomLevel(contents.webContents, ln(fitting) / ln(ZOOM_STEP))
        val height = (room.height / density).toInt().coerceIn(MINIMUM_DP, MAXIMUM_HEIGHT_DP)
        if (height == limit) return
        limit = height
        ExtensionsBridge.limitPopup(contents.webContents, height)
    }

    override fun handleKeyboardEvent(event: KeyEvent?) = false

    override fun onLoaded() {
        view.visibility = View.VISIBLE
        page.requestFocus()
    }

    override fun onClose() = close()

    override fun close() {
        if (isClosed) return
        isClosed = true
        view.removeAllViews()
        drawer.destroy()
        window.destroy()
        contents.destroy()
        onDestroyed()
        onClosed?.invoke()
    }

    private companion object {
        const val MINIMUM_DP = 25
        const val MAXIMUM_HEIGHT_DP = 600
        const val MINIMUM_ZOOM = 0.5
    }
}
