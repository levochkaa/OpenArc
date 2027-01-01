package com.levochkaa.openarc.ui.shell

import android.app.Activity
import android.content.ClipData
import android.content.ComponentName
import android.content.Intent
import android.graphics.RectF
import android.view.View
import androidx.core.net.toUri
import com.levochkaa.openarc.data.files.OpenedFiles
import com.levochkaa.openarc.engine.LinkPreview
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.MenuPreview
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.system.Clipboard

/** What a long press on a link or an image offers. */
internal class PageMenus(private val window: BrowserWindow) {
    private val activity = window.activity
    private val workspace = window.workspace

    private fun text(id: Int) = activity.getString(id)

    fun show(hit: PageHit) {
        val isPrivate = window.tab?.isPrivate == true
        val link = hit.linkUrl
        val preview = link?.takeIf(::isWeb)?.let(workspace.engine::previewLink)
        val card = preview?.let {
            MenuPreview(it.view, text(R.string.oa_open_link), window.stage.pageSize, onClick = { workspace.submit(link) }, onGone = it::close)
        }
        val items = buildList {
            link?.let { addLink(it, isPrivate, preview, card) }
            hit.imageUrl?.let {
                if (isNotEmpty()) add(MenuItem.divider())
                addImage(it, hit.copyImage, isPrivate)
            }
        }
        if (items.isEmpty()) return
        Haptics.medium(window.view)
        val x = hit.x.toFloat()
        val y = hit.y.toFloat()
        val reach = window.view.dp(12f)
        Menus.show(activity, RectF(x - reach, y - reach, x + reach, y + reach), items, preview = card)
    }

    /** What holding the floating bar's address offers. */
    fun showAddress(anchor: View) {
        val tab = window.tab ?: return
        val items = buildList {
            add(MenuItem(text(R.string.oa_new_tab), "plus") { window.panels.openSearch("", replacesPage = false) })
            if (isWeb(tab.url)) add(MenuItem(text(R.string.oa_copy_link), "link") { Clipboard.copyLink(activity, tab.url, window) })
            if (isWeb(tab.url) || OpenedFiles.isFile(tab.url)) add(MenuItem(text(R.string.oa_share), "square.and.arrow.up") { share(tab.url, tab.title) })
        }
        window.bar.holdsAddress = true
        Menus.show(anchor, items, lifts = true) { window.bar.holdsAddress = false }
    }

    private fun MutableList<MenuItem>.addLink(url: String, isPrivate: Boolean, preview: LinkPreview?, card: MenuPreview?) {
        // The address is what tells the person where the link goes.
        add(MenuItem.heading(menuTitle(url)))
        if (!isWeb(url)) {
            add(MenuItem(text(R.string.oa_copy_link), "link") { Clipboard.copyLink(activity, url, window) })
            return
        }
        add(MenuItem(text(R.string.oa_open_link), "arrow.up.right") { workspace.submit(url) })
        add(MenuItem(text(R.string.oa_open_in_new_tab), "plus.square.on.square") {
            val open = { workspace.openLink(url, inBackground = false, isPrivate) }
            card?.leavesFirst = true
            if (preview == null) open() else window.flights.handOver(preview.picture(), card?.isWhole == true) { preview.keep(open) }
        })
        add(MenuItem(text(R.string.oa_open_in_background_tab), "square.on.square") {
            workspace.openLink(url, inBackground = true, isPrivate)
        })
        add(MenuItem(text(R.string.oa_copy_link), "link") { Clipboard.copyLink(activity, url, window) })
        add(MenuItem(text(R.string.oa_share_link), "square.and.arrow.up") { window.share(url, null) })
    }

    private fun MutableList<MenuItem>.addImage(url: String, copyImage: (() -> Unit)?, isPrivate: Boolean) {
        if (isWeb(url)) {
            add(MenuItem(text(R.string.oa_browser_context_open_image_new_tab), "photo") {
                workspace.openLink(url, inBackground = false, isPrivate)
            })
            add(MenuItem(text(R.string.oa_browser_context_copy_image_address), "link") { Clipboard.copyLink(activity, url, window) })
        }
        copyImage?.let { add(MenuItem(text(R.string.oa_browser_context_copy_image), "doc.on.doc", onClick = it)) }
        add(MenuItem(text(R.string.oa_downloads_confirm_download), "square.and.arrow.down") {
            window.services.downloads.start(url, window.tab?.url, null, isPrivate)
        })
    }

    fun share(url: String, title: String?) = share(activity, url, title)

    companion object {
        /** With the name and password before an `@`, which can look like a site. */
        private val addressStart = Regex("^https?://([^/?#\\\\]*@)?(www\\.)?", RegexOption.IGNORE_CASE)

        /** About what two lines of a menu hold. */
        private const val TITLE_LENGTH = 56

        internal fun address(url: String) = url.replaceFirst(addressStart, "")

        /** The start of the address, or the end of a site's name too long for the menu: the end tells whose it is. */
        internal fun menuTitle(url: String): String {
            val address = address(url)
            if (address.length <= TITLE_LENGTH) return address
            val host = address.substringBefore('/').substringBefore('?').substringBefore('#')
            if (isWeb(url) && host.length >= TITLE_LENGTH) return "…" + host.takeLast(TITLE_LENGTH - 1)
            return address.take(TITLE_LENGTH - 1) + "…"
        }

        fun isWeb(url: String) = url.startsWith("https://", ignoreCase = true) || url.startsWith("http://", ignoreCase = true)

        /** The system's sheet, for web addresses and for files, which go as they are. */
        fun share(activity: Activity, url: String, title: String?) {
            val intent = Intent(Intent.ACTION_SEND)
            when {
                isWeb(url) -> intent.setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
                OpenedFiles.isFile(url) -> {
                    val uri = url.toUri()
                    intent.setType(activity.contentResolver.getType(uri)).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    // The chooser and the app it starts get the right to read it from here.
                    intent.clipData = ClipData.newRawUri(null, uri)
                }
                else -> return
            }
            title?.let { intent.putExtra(Intent.EXTRA_SUBJECT, it).putExtra(Intent.EXTRA_TITLE, it) }
            val own = arrayOf(ComponentName(activity, activity.javaClass))
            activity.startActivity(Intent.createChooser(intent, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, own))
        }
    }
}
