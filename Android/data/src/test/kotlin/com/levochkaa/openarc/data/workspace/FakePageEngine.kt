package com.levochkaa.openarc.data.workspace

import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PageState
import java.lang.reflect.Proxy

/** Pages without the web. What the tests do not use fails when called. */
class FakePageEngine : PageEngine by unused {
    class Page(val id: String, var url: String, val isPrivate: Boolean, val history: String?)

    override var listener: PageEngine.Listener? = null
    val pages = LinkedHashMap<String, Page>()
    val loads = mutableListOf<String>()
    val answers = mutableMapOf<String, Any>()
    var selectedId: String? = null
        private set
    val selected: Page? get() = pages[selectedId]
    var isShutDown = false
        private set

    override fun createPage(id: String, url: String, isPrivate: Boolean) = add(Page(id, url, isPrivate, null))

    override fun restorePage(id: String, url: String, title: String, state: ByteArray?) =
        add(Page(id, url, false, state?.decodeToString()))

    private fun add(page: Page) {
        check(pages.put(page.id, page) == null) { "the page exists" }
        loads.add(page.url)
    }

    /** How far the pages are scrolled, which their saved state holds and nothing reports. */
    var scroll = 0

    override fun saveState(id: String): ByteArray? = page(id).takeIf { !it.isPrivate }
        ?.let { "history of ${it.url}${if (scroll == 0) "" else " at $scroll"}".toByteArray() }

    override fun isPrivate(id: String) = page(id).isPrivate

    override fun select(id: String?) {
        id?.let(::page)
        selectedId = id
    }

    override fun load(id: String, url: String) {
        page(id).url = url
        loads.add(url)
    }

    val sent = mutableListOf<String>()

    override fun onSentByApp(id: String, url: String) {
        check(page(id).url == url) { "it was told to load something else" }
        sent.add(url)
    }

    /** The pages gone back from. The test says where that led. */
    val backs = mutableListOf<String>()

    override fun goBack(id: String) {
        backs.add(page(id).url)
    }

    override fun close(id: String) {
        checkNotNull(pages.remove(id)) { "no such page" }
        if (selectedId == id) selectedId = null
    }

    override fun shutdown() {
        isShutDown = true
    }

    override fun answer(dialogId: String, response: PageDialogResponse) {
        answers[dialogId] = response
    }

    override fun answer(authenticationId: String, response: PageAuthenticationResponse) {
        answers[authenticationId] = response
    }

    override fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean) {
        answers[requestId] = granted
    }

    private fun page(id: String) = checkNotNull(pages[id]) { "no such page" }

    // What the web does.

    /** The selected page, or [id], loads [url] and finishes. */
    fun finish(url: String, title: String, id: String = checkNotNull(selectedId)) {
        page(id).url = url
        listener?.onState(id, PageState(url = url, title = "", isLoading = true))
        listener?.onState(id, PageState(url = url, title = title, canGoBack = true))
    }

    fun openPopup(id: String, url: String, openerId: String, inBackground: Boolean = false) {
        pages[id] = Page(id, url, page(openerId).isPrivate, null)
        listener?.onPopupCreated(id, url, openerId, inBackground)
    }

    private companion object {
        val unused = Proxy.newProxyInstance(PageEngine::class.java.classLoader, arrayOf(PageEngine::class.java)) { _, method, _ ->
            error("${method.name} is not expected")
        } as PageEngine
    }
}
