package com.levochkaa.openarc.ui.shell

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Intent
import android.graphics.RectF
import android.os.Build
import com.levochkaa.openarc.engine.LinkPreview
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.MenuPreview
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.dp

/** What a long press on a link or an image offers. */
internal class PageMenus(private val window: BrowserWindow) {
    private val activity = window.activity
    private val workspace = window.workspace

    private fun text(id: Int) = activity.getString(id)

    fun show(hit: PageHit) {
        val isPrivate = window.tab?.isPrivate == true
        val link = hit.linkUrl
        val preview = link?.takeIf(::isWeb)?.let(workspace.engine::previewLink)
        val items = buildList {
            link?.let { addLink(it, isPrivate, preview) }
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
        val card = preview?.let {
            MenuPreview(it.view, text(R.string.oa_open_link), onClick = { workspace.submit(link) }, onGone = it::close)
        }
        Menus.show(activity, RectF(x - reach, y - reach, x + reach, y + reach), items, preview = card)
    }

    private fun MutableList<MenuItem>.addLink(url: String, isPrivate: Boolean, preview: LinkPreview?) {
        // The address is what tells the person where the link goes.
        add(MenuItem(menuTitle(url), isEnabled = false))
        if (!isWeb(url)) {
            add(MenuItem(text(R.string.oa_copy_link), "link") { copy(url) })
            return
        }
        add(MenuItem(text(R.string.oa_open_link), "arrow.up.right") { workspace.submit(url) })
        add(MenuItem(text(R.string.oa_open_in_new_tab), "plus.square.on.square") {
            val open = { workspace.openLink(url, inBackground = false, isPrivate) }
            preview?.keep(open) ?: open()
        })
        add(MenuItem(text(R.string.oa_open_in_background_tab), "square.on.square") {
            workspace.openLink(url, inBackground = true, isPrivate)
        })
        add(MenuItem(text(R.string.oa_copy_link), "link") { copy(url) })
        add(MenuItem(text(R.string.oa_share_link), "square.and.arrow.up") { window.share(url, null) })
    }

    private fun MutableList<MenuItem>.addImage(url: String, copyImage: (() -> Unit)?, isPrivate: Boolean) {
        if (isWeb(url)) {
            add(MenuItem(text(R.string.oa_browser_context_open_image_new_tab), "photo") {
                workspace.openLink(url, inBackground = false, isPrivate)
            })
            add(MenuItem(text(R.string.oa_browser_context_copy_image_address), "link") { copy(url) })
        }
        copyImage?.let { add(MenuItem(text(R.string.oa_browser_context_copy_image), "doc.on.doc", onClick = it)) }
        add(MenuItem(text(R.string.oa_downloads_confirm_download), "square.and.arrow.down") {
            window.services.downloads.start(url, window.tab?.url, null, isPrivate)
        })
    }

    private fun copy(url: String) {
        activity.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(null, url))
        // Android 13 and up show what was copied themselves.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) window.toast(text(R.string.oa_copied_url), "link")
    }

    /** The system's sheet, for web addresses only. */
    fun share(url: String, title: String?) {
        if (!isWeb(url)) return
        val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
        title?.let { intent.putExtra(Intent.EXTRA_SUBJECT, it).putExtra(Intent.EXTRA_TITLE, it) }
        val own = arrayOf(ComponentName(activity, activity.javaClass))
        activity.startActivity(Intent.createChooser(intent, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, own))
    }

    companion object {
        private val addressStart = Regex("^https?://(www\\.)?", RegexOption.IGNORE_CASE)

        internal fun menuTitle(url: String) = url.replaceFirst(addressStart, "")

        fun isWeb(url: String) = url.startsWith("https://", ignoreCase = true) || url.startsWith("http://", ignoreCase = true)
    }
}
