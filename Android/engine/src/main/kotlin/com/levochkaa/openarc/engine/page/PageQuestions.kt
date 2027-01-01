package com.levochkaa.openarc.engine.page

import android.app.Activity
import com.levochkaa.openarc.engine.AppLinks
import com.levochkaa.openarc.engine.PageAuthentication
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import java.util.UUID
import uniffi.openarc_core.coreSitePermissionOrigin

/** The site as a question names it, without its scheme on https. */
fun displayOrigin(url: String?): String = url?.let { coreSitePermissionOrigin(it) }.orEmpty().removePrefix("https://")

/**
 * What a window's pages ask: dialogs, passwords and other apps. One question stands at a time, over the page it came
 * from; a hidden page's is answered for the person.
 */
class PageQuestions(activity: Activity, texts: PageTexts, private val owner: Owner) {
    interface Owner {
        val listener: PageEngine.Listener?

        val appLinks: AppLinks

        fun isSelected(pageId: String): Boolean

        /** Loads an address the page brought, as the page's own navigation and not the person's. */
        fun follow(id: String, url: String)

        /** An address for other apps is dealt with and brings no page: an app has it, or it was refused. */
        fun onNoPageFollows(id: String) = Unit
    }

    private class PendingDialog(
        val dialog: PageDialog,
        /** The app address behind an [PageDialog.Kind.OpenApp], and the page's later one. */
        var otherAppUrls: List<String>,
        val finish: (PageDialogResponse) -> Unit,
    )

    private class PendingAuthentication(
        val request: PageAuthentication,
        val finish: (PageAuthenticationResponse) -> Unit,
    )

    private val otherApps = OtherApps(activity, texts)

    /** See [PageEngine.setClient]. */
    var client: String? = null
    private var isAllowed = true
    private var pendingDialog: PendingDialog? = null
    private var pendingAuthentication: PendingAuthentication? = null

    /** Holds questions back while the browser shows something of its own over the page [selectedId]. */
    fun setAllowed(allowed: Boolean, selectedId: String?) {
        isAllowed = allowed
        if (!allowed) selectedId?.let { cancel(it) }
    }

    /** The id of the question, or null when it was answered at once. */
    fun ask(
        pageId: String, kind: PageDialog.Kind, origin: String, message: String, finish: (PageDialogResponse) -> Unit,
    ): String? = ask(pageId, kind, origin, message, emptyList(), finish)

    private fun ask(
        pageId: String,
        kind: PageDialog.Kind,
        origin: String,
        message: String,
        otherAppUrls: List<String>,
        finish: (PageDialogResponse) -> Unit,
    ): String? {
        if (!canAsk(pageId)) {
            // A page nobody looks at may leave.
            finish(if (kind == PageDialog.Kind.BeforeUnload) PageDialogResponse.Accept() else PageDialogResponse.Cancel)
            if (otherAppUrls.isNotEmpty()) owner.onNoPageFollows(pageId)
            return null
        }
        val dialog = PageDialog(UUID.randomUUID().toString(), pageId, origin, message, kind)
        pendingDialog = PendingDialog(dialog, otherAppUrls, finish)
        owner.listener?.onDialog(dialog)
        return dialog.id
    }

    fun answer(dialogId: String, response: PageDialogResponse) {
        pendingDialog?.takeIf { it.dialog.id == dialogId }?.let { finish(it, response) }
    }

    private fun finish(pending: PendingDialog, response: PageDialogResponse) {
        pendingDialog = null
        owner.listener?.onDialogGone(pending.dialog.id)
        if (pending.otherAppUrls.isNotEmpty()) {
            if (response is PageDialogResponse.Accept) openFirst(pending.dialog.pageId, pending.otherAppUrls)
            else owner.onNoPageFollows(pending.dialog.pageId)
        }
        pending.finish(response)
    }

    fun askAuthentication(
        pageId: String, origin: String, realm: String?, failures: Int, finish: (PageAuthenticationResponse) -> Unit,
    ): String? {
        if (!canAsk(pageId)) {
            finish(PageAuthenticationResponse.Cancel)
            return null
        }
        val request = PageAuthentication(UUID.randomUUID().toString(), pageId, origin, realm?.ifEmpty { null }, failures)
        pendingAuthentication = PendingAuthentication(request, finish)
        owner.listener?.onAuthentication(request)
        return request.id
    }

    fun answer(authenticationId: String, response: PageAuthenticationResponse) {
        val pending = pendingAuthentication?.takeIf { it.request.id == authenticationId } ?: return
        pendingAuthentication = null
        owner.listener?.onAuthenticationGone(authenticationId)
        pending.finish(response)
    }

    /** The engine took a question back and wants no answer. */
    fun withdraw(id: String) {
        if (pendingDialog?.dialog?.id == id) {
            pendingDialog = null
            owner.listener?.onDialogGone(id)
        }
        if (pendingAuthentication?.request?.id == id) {
            pendingAuthentication = null
            owner.listener?.onAuthenticationGone(id)
        }
    }

    private fun canAsk(pageId: String) = isAllowed && owner.listener != null && owner.isSelected(pageId) &&
        pendingDialog == null && pendingAuthentication == null

    /** The page left. [keepsOpenApp]: a page tries an app, then its store page, and the question covers both. */
    fun cancel(pageId: String, keepsOpenApp: Boolean = false) {
        pendingDialog
            ?.takeIf { it.dialog.pageId == pageId && !(keepsOpenApp && it.dialog.kind == PageDialog.Kind.OpenApp) }
            ?.let { finish(it, PageDialogResponse.Cancel) }
        pendingAuthentication?.takeIf { it.request.pageId == pageId }
            ?.let { answer(it.request.id, PageAuthenticationResponse.Cancel) }
    }

    /**
     * An address no page can show. A web page it brings loads when no app takes the address. True when an app has it
     * already, not when the person is still being asked. [isByPerson]: a link led here ([LinkChain]), which needs no
     * question when links open in apps.
     */
    fun openInOtherApp(
        pageId: String, pageUrl: String?, url: String, isUserAction: Boolean, isByPerson: Boolean = false,
    ): Boolean {
        if (!otherApps.isValid(url)) {
            owner.onNoPageFollows(pageId)
            return false
        }
        otherApps.webPage(url)?.let {
            owner.follow(pageId, it)
            return false
        }
        val isAgreed = isByPerson && owner.appLinks == AppLinks.OPEN_APP && canAsk(pageId)
        if (isAgreed || otherApps.opensWithoutAsking(url, isUserAction, client)) return openFirst(pageId, listOf(url))
        pendingDialog?.takeIf { it.dialog.pageId == pageId && it.dialog.kind == PageDialog.Kind.OpenApp }?.let {
            it.otherAppUrls = listOf(it.otherAppUrls.first(), url)
            return false
        }
        ask(pageId, PageDialog.Kind.OpenApp, displayOrigin(pageUrl), otherApps.question(url), listOf(url)) {}
        return false
    }

    /**
     * True when a tapped web link went to the app that claims it; the page stays as it is then. [sentUrl]: what another app
     * sent, if that led here. When the site's own app was passed over for the browser then, a redirect does not go to it.
     */
    fun openLinkInApp(
        pageId: String, pageUrl: String?, url: String, isUserAction: Boolean, isMainFrame: Boolean, sentUrl: String? = null,
    ): Boolean {
        val choice = owner.appLinks
        if (choice == AppLinks.STAY || !canAsk(pageId) || !OtherApps.mayLeave(url, pageUrl, isUserAction, isMainFrame)) return false
        if (sentUrl != null && otherApps.isSameApp(sentUrl, url)) return false
        if (choice == AppLinks.OPEN_APP) return otherApps.openWebLink(url)
        otherApps.webLinkApp(url)?.let { app -> owner.listener?.onAppLink(pageId, app) { otherApps.openWebLink(url) } }
        return false
    }

    /** True when an app opened. */
    private fun openFirst(pageId: String, urls: List<String>): Boolean {
        val isOpened = urls.any(otherApps::open)
        val page = if (isOpened) null else urls.firstNotNullOfOrNull(otherApps::fallback)
        if (page != null) owner.follow(pageId, page) else owner.onNoPageFollows(pageId)
        return isOpened
    }
}
