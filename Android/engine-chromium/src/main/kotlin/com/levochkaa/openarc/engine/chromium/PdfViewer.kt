package com.levochkaa.openarc.engine.chromium

import android.app.Activity
import android.net.Uri
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.ProgressBar
import androidx.fragment.app.FragmentActivity
import org.chromium.chrome.browser.pdf.PdfCoordinatorInterface
import org.chromium.chrome.browser.pdf.PdfEntryPoint
import org.chromium.chrome.browser.pdf.PdfFragmentViewTracker
import org.chromium.chrome.browser.pdf.PdfUtils
import org.chromium.chrome.browser.profiles.Profile
import org.chromium.chrome.browser.tab.Tab
import org.chromium.chrome.browser.ui.native_page.NativePageHost

/**
 * Shows PDF files on Android 10 and 11, and on 12 to 14 without the system's newer PDF module, which Chrome's viewer
 * needs. It has pages to scroll and zoom, but no text to select or search: the old reader does not tell it.
 */
internal object PdfViewer : PdfEntryPoint {
    /** Chrome asks for this viewer only where its own does not work. */
    var isUsed = false
        private set

    override fun createPdfCoordinator(
        host: Any,
        profile: Any,
        activity: Activity,
        url: String,
        filepath: String?,
        title: String,
        tab: Any,
        pdfFragmentViewTracker: PdfFragmentViewTracker,
    ): PdfCoordinatorInterface {
        isUsed = true
        return PdfFileView(host as NativePageHost, activity, url, filepath, title, tab as Tab, (profile as Profile).isOffTheRecord)
    }

    override fun findAllPdfFragmentViews(activity: FragmentActivity): List<View> = emptyList()
}

internal class PdfFileView(
    private val host: NativePageHost,
    private val activity: Activity,
    private var url: String,
    private var path: String?,
    private var name: String,
    private val tab: Tab,
    private val isPrivate: Boolean,
) : PdfCoordinatorInterface {
    private val pages = PdfPagesView(activity)
    private val progress = ProgressBar(activity)
    private val view = FrameLayout(activity)
    private var reader: PdfReader? = null
    private var uri: Uri? = null
    private var isLoaded = false

    init {
        val match = FrameLayout.LayoutParams.MATCH_PARENT
        val wrap = FrameLayout.LayoutParams.WRAP_CONTENT
        view.addView(pages, FrameLayout.LayoutParams(match, match))
        view.addView(progress, FrameLayout.LayoutParams(wrap, wrap, Gravity.CENTER))
        pages.contentDescription = name
        // A page Chrome makes for a tab nobody looks at needs no reader yet.
        view.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(v: View) = load()
            override fun onViewDetachedFromWindow(v: View) = Unit
        })
    }

    private fun load() {
        val path = path ?: return
        if (reader != null || !view.isAttachedToWindow) return
        progress.visibility = View.VISIBLE
        val uri = PdfUtils.getContentUri(path, name, tab.id.toString(), isPrivate).also { uri = it }
        val file = runCatching { uri?.let { activity.contentResolver.openFileDescriptor(it, "r") } }.getOrNull() ?: return fail()
        val reader = PdfReader(activity.applicationContext).also { reader = it }
        reader.open(file) { count ->
            progress.visibility = View.GONE
            if (count > 0) {
                isLoaded = true
                pages.show(reader, count)
            } else {
                fail()
            }
        }
    }

    /** A file with a password, or one the old reader does not know: another app may open it from Downloads. */
    private fun fail() {
        progress.visibility = View.GONE
        close()
        path = null
        download()
    }

    private fun close() {
        reader?.close()
        reader = null
        isLoaded = false
        pages.clear()
    }

    override fun getView(): View = view

    override fun getFilepath(): String? = path

    override fun getUri(): Uri? = uri

    override fun destroy() = close()

    override fun reload() {
        close()
        load()
    }

    override fun onDownloadComplete(pdfFilePath: String, pdfFileName: String) {
        close()
        path = pdfFilePath
        name = pdfFileName
        pages.contentDescription = name
        load()
    }

    override fun onDownloadFailed() {
        progress.visibility = View.GONE
    }

    override fun download() {
        (PdfUtils.getPdfReDownloadUrl(url) ?: PdfUtils.decodePdfPageUrl(url))?.let(host::downloadUrl)
    }

    override fun onUrlChanged(url: String) {
        this.url = url
    }

    override fun resetLoadState() {
        close()
        path = null
        progress.visibility = View.VISIBLE
    }

    override fun isPdfLoaded() = isLoaded

    override fun hasPendingLoad() = path != null && !isLoaded

    override fun changeZoomLevel(decrease: Boolean): Boolean {
        pages.zoomBy(if (decrease) 1 / 1.25f else 1.25f)
        return isLoaded
    }

    override fun resetZoomLevel(): Boolean {
        pages.resetZoom()
        return isLoaded
    }

    // What this viewer has none of: a search, changes to the file, files for an assistant.

    override fun findInPage() = false
    override fun isFindInPageShown() = false
    override fun closeFindInPage() = Unit
    override fun hasChanges() = false
    override fun hasUnsavedChanges() = false
    override fun showReloadConfirmationDialog(onConfirm: Runnable) = onConfirm.run()
    override fun discardChanges() = Unit
    override fun exitEditMode() = Unit
    override fun print() = Unit
    override fun requestAssistContent(filename: String, isWorkProfile: Boolean): String? = null
    override fun getFileUri(isWorkProfile: Boolean, targetPackage: String?): Uri? = null
    override fun addObserver(observer: PdfCoordinatorInterface.Observer) = Unit
    override fun removeObserver(observer: PdfCoordinatorInterface.Observer) = Unit
}
