package com.levochkaa.openarc.data.workspace

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.net.Uri
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.ArchiveEntry
import com.levochkaa.openarc.data.DropPosition
import com.levochkaa.openarc.data.PinTarget
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.SidebarRow
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.data.profile.ProfileDocument
import com.levochkaa.openarc.data.profile.addPage
import com.levochkaa.openarc.data.profile.createSpace
import com.levochkaa.openarc.engine.EngineExtension
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import java.io.File
import java.lang.reflect.Proxy
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class BrowserWorkspaceTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private var now = 1_800_000_000_000L
    private val deletedChats = mutableListOf<String>()

    /** One run of the app: a profile and its windows, over the files the run before left. */
    private inner class Process {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        val settings = Settings(context)
        val document = runBlocking {
            ProfileDocument.open(
                context, scope,
                Executors.newSingleThreadExecutor().asCoroutineDispatcher(),
                Executors.newSingleThreadExecutor().asCoroutineDispatcher(),
                deleteChat = { deletedChats.add(it) }, clock = { now },
            )
        }
        private val windows = mutableListOf<WindowMemory>()

        fun window(savedId: String? = null, extensions: EngineExtensions? = null): Pair<BrowserWorkspace, FakePageEngine> {
            val engine = FakePageEngine()
            val memory = WindowMemory.attach(settings.preferences, savedId, ProfileDocument::newId).also(windows::add)
            val workspace = BrowserWorkspace(
                context, memory, engine, extensions, settings, { document }, scope,
                copyChat = { null }, opensPrivately = { false }, clock = { now },
            )
            runBlocking { workspace.restore() }
            workspace.setActive(true)
            return workspace to engine
        }

        /** What reached the disk stays; nothing gets the chance to say goodbye. */
        fun die() {
            runBlocking { document.flush() }
            windows.forEach(WindowMemory::detach)
            scope.cancel()
        }
    }

    private var process = Process()

    private fun relaunch(): Pair<BrowserWorkspace, FakePageEngine> {
        process.die()
        process = Process()
        return process.window()
    }

    @After
    fun stop() = process.die()

    private fun until(condition: () -> Boolean) {
        repeat(200) {
            shadowOf(Looper.getMainLooper()).idle()
            if (condition()) return
            Thread.sleep(10)
        }
        error("timed out")
    }

    private val Workspace.urls get() = state.value.tabs.map { it.url }
    private val Workspace.archive get() = runBlocking { loadArchive("") }
    private val Workspace.current get() = checkNotNull(state.value.selectedTab)

    @Test
    fun `a new window holds a blank tab without a page`() {
        val (workspace, engine) = process.window()
        assertTrue(workspace.current.isBlank)
        assertTrue(engine.pages.isEmpty())
        workspace.submit("one.example")
        assertEquals(listOf("http://one.example"), engine.loads)
        assertEquals(1, workspace.state.value.tabs.size)
    }

    @Test
    fun `a tab's dates are whole seconds, as the server sends them back`() {
        now += 678
        val (workspace, engine) = process.window()
        workspace.submit("https://one.example/")
        now += 1_111
        engine.finish("https://one.example/a", "One")
        val record = process.document.tabs.single().record
        assertEquals(0.0, record.createdAt % 1, 0.0)
        assertEquals(0.0, checkNotNull(record.lastActivityAt) % 1, 0.0)
    }

    @Test
    fun `tabs and their history survive the process`() {
        val (before, engine) = process.window()
        before.submit("https://one.example/")
        engine.finish("https://one.example/a", "One")
        before.submitInNewTab("https://two.example/")
        engine.finish("https://two.example/", "Two")
        before.selectTab(before.state.value.tabs[0].id)
        before.setActive(false)
        val saved = before.state.value

        val (after, restored) = relaunch()
        assertEquals(saved.tabs.map { it.id }, after.state.value.tabs.map { it.id })
        assertEquals(listOf("One", "Two"), after.state.value.tabs.map { it.title })
        assertEquals(saved.selectedTabId, after.state.value.selectedTabId)
        assertEquals(saved.switcherTabIds, after.state.value.switcherTabIds)
        assertEquals("history of https://one.example/a", restored.selected?.history)
        // The other tab has no page until it is shown.
        assertEquals(1, restored.pages.size)
        after.selectTab(saved.tabs[1].id)
        assertEquals("history of https://two.example/", restored.selected?.history)
    }

    @Test
    fun `where the page on screen is scrolled survives the process`() {
        val (before, engine) = process.window()
        before.submit("https://one.example/")
        engine.finish("https://one.example/", "One")
        before.setActive(false)
        before.setActive(true)
        engine.scroll = 300
        before.setActive(false)
        assertEquals("history of https://one.example/ at 300", relaunch().second.selected?.history)
    }

    @Test
    fun `where a page left for another tab is scrolled survives the process`() {
        val (before, engine) = process.window()
        before.submit("https://one.example/")
        engine.finish("https://one.example/", "One")
        before.submitInNewTab("https://two.example/")
        engine.finish("https://two.example/", "Two")
        val (one, two) = before.state.value.tabs.map { it.id }
        before.selectTab(one)
        before.setActive(false)
        before.setActive(true)
        engine.scroll = 300
        before.selectTab(two)
        before.setActive(false)
        val (after, restored) = relaunch()
        after.selectTab(one)
        assertEquals("history of https://one.example/ at 300", restored.selected?.history)
    }

    @Test
    fun `a tab without its history opens by its address`() {
        val (before, engine) = process.window()
        before.submit("https://one.example/")
        engine.finish("https://one.example/", "One")
        before.setActive(false)
        runBlocking { process.document.flush() }
        File(context.filesDir, "MobileProfile/Pages").deleteRecursively()

        val (_, restored) = relaunch()
        assertEquals("https://one.example/", restored.selected?.url)
        assertNull(restored.selected?.history)
    }

    @Test
    fun `a closed tab comes back with Undo and after a relaunch`() {
        val (workspace, engine) = process.window()
        workspace.submit("https://one.example/")
        engine.finish("https://one.example/", "One")
        workspace.submitInNewTab("https://two.example/")
        engine.finish("https://two.example/", "Two")

        val archived = checkNotNull(workspace.closeTab(workspace.current.id))
        assertEquals(listOf("https://one.example/"), workspace.urls)
        assertEquals("https://one.example/", engine.selected?.url)
        assertEquals(listOf("Two"), workspace.archive.entries.map { it.title })

        assertTrue(workspace.restoreArchived(archived))
        assertEquals("https://two.example/", workspace.current.url)
        assertEquals("history of https://two.example/", engine.selected?.history)
        assertTrue(workspace.archive.entries.isEmpty())

        workspace.closeTab(workspace.current.id)
        val (after, _) = relaunch()
        assertTrue(after.restoreArchived(after.archive.entries.single().id))
        assertEquals(listOf("https://one.example/", "https://two.example/"), after.urls)
        assertEquals("Two", after.current.title)
        assertTrue(after.archive.entries.isEmpty())
    }

    @Test
    fun `closing the last tab leaves a blank one and a blank one is not archived`() {
        val (workspace, engine) = process.window()
        workspace.submit("https://one.example/")
        assertNotNull(workspace.closeTab(workspace.current.id))
        assertTrue(workspace.current.isBlank)
        assertTrue(engine.pages.isEmpty())
        assertNull(workspace.closeTab(workspace.current.id))
        assertEquals(1, workspace.state.value.tabs.size)
    }

    @Test
    fun `private tabs never reach the disk`() {
        val (workspace, engine) = process.window()
        workspace.submitInNewTab("https://open.example/")
        engine.finish("https://open.example/", "Open")
        workspace.newPrivateTab()
        workspace.submit("https://secret.example/")
        engine.finish("https://secret.example/page", "Secret")
        val id = workspace.current.id
        assertTrue(checkNotNull(engine.selected).isPrivate)
        workspace.openLink("https://secret.example/link", inBackground = false)
        assertTrue(workspace.current.isPrivate)
        assertNull(workspace.closeTab(workspace.current.id))
        assertEquals(id, workspace.current.id)
        workspace.setActive(false)
        runBlocking { process.document.flush() }

        val files = checkNotNull(context.dataDir).walk().filter { it.isFile }.toList()
        assertTrue(files.any { "open.example" in it.readText(Charsets.ISO_8859_1) })
        assertTrue(files.none { file -> file.readText(Charsets.ISO_8859_1).let { "secret.example" in it || id in it } })
        val (after, _) = relaunch()
        assertEquals(listOf("https://open.example/"), after.urls)
    }

    @Test
    fun `only the ordinary page on screen tells of a password field`() {
        val (workspace, engine) = process.window()
        var told = 0
        workspace.listener = object : Workspace.Listener {
            override fun onPasswordField() {
                told++
            }
        }
        workspace.submit("https://one.example/")
        val first = workspace.current.pageId
        engine.listener?.onPasswordField(first)
        assertEquals(1, told)
        workspace.submitInNewTab("https://private.example/", isPrivate = true)
        engine.listener?.onPasswordField(first)
        engine.listener?.onPasswordField(workspace.current.pageId)
        assertEquals(1, told)
    }

    @Test
    fun `a popup joins the tabs and gives the selection back to its opener`() {
        val (workspace, engine) = process.window()
        var opened = 0
        workspace.listener = object : Workspace.Listener {
            override fun onPageOpensTab() {
                opened++
            }
        }
        workspace.submit("https://one.example/")
        val opener = workspace.current
        workspace.openLink("https://two.example/", inBackground = true)
        assertEquals(opener.id, workspace.current.id)
        assertEquals(1, engine.pages.size)

        engine.openPopup("popup", "https://sign.example/", opener.pageId)
        assertEquals(1, opened)
        assertEquals("popup", workspace.current.pageId)
        assertEquals("popup", engine.selectedId)
        engine.pages.remove("popup")
        engine.listener?.onClosed("popup")
        assertEquals(opener.id, workspace.current.id)
        // It closed itself, so there is nothing to bring back.
        assertTrue(workspace.archive.entries.isEmpty())

        engine.openPopup("behind", "https://behind.example/", opener.pageId, inBackground = true)
        assertEquals(opener.id, workspace.current.id)
        assertEquals("https://behind.example/", workspace.state.value.tabs.single { it.pageId == "behind" }.url)

        workspace.submitInNewTab("https://private.example/", isPrivate = true)
        engine.openPopup("private", "https://sign.example/", workspace.current.pageId)
        assertTrue(workspace.current.isPrivate)
    }

    @Test
    fun `a tab a page opened remembers the page's tab, not the one beside it`() {
        val (workspace, engine) = process.window()
        workspace.submit("https://one.example/")
        val opener = workspace.current
        workspace.submitInNewTab("https://two.example/")
        assertNull("the person opened it", workspace.current.openerId)
        workspace.selectTabInPlace(opener.id)

        engine.openPopup("behind", "https://behind.example/", opener.pageId, inBackground = true)
        assertNull(workspace.state.value.tabs.single { it.pageId == "behind" }.openerId)
        engine.openPopup("picture", "https://picture.example/", opener.pageId)
        assertEquals("picture", workspace.current.pageId)
        assertEquals(opener.id, workspace.current.openerId)
        engine.listener?.onState("picture", PageState(url = "https://picture.example/next"))
        assertEquals("it stays as the page goes on", opener.id, workspace.current.openerId)

        // Brought back after Back closed it, it leads there again.
        workspace.selectTabInPlace(opener.id)
        val picture = workspace.state.value.tabs.single { it.pageId == "picture" }
        val archived = checkNotNull(workspace.closeTab(picture.id))
        assertTrue(workspace.restoreArchived(archived, openerId = opener.id))
        assertEquals(opener.id, workspace.current.openerId)

        workspace.selectTabInPlace(opener.id)
        workspace.openLink("https://link.example/", inBackground = false)
        assertEquals(opener.id, workspace.current.openerId)

        workspace.submitInNewTab("https://private.example/", isPrivate = true)
        val private = workspace.current
        engine.openPopup("private", "https://sign.example/", private.pageId)
        assertEquals(private.id, workspace.current.openerId)
    }

    @Test
    fun `an extension's way to the browser's page of extensions leads to Settings`() {
        val (workspace, engine) = process.window()
        val shown = mutableListOf<String?>()
        workspace.listener = object : Workspace.Listener {
            override fun onExtensionSettings(id: String?) {
                shown += id
            }
        }
        workspace.submit("https://one.example/")
        val opener = workspace.current
        // Chromium adds the tab before it names the address, and reports the load more than once.
        for ((page, url) in listOf("one" to "chrome://extensions/?id=abc", "all" to "chrome://extensions/")) {
            engine.openPopup(page, "about:blank", opener.pageId)
            repeat(2) { engine.listener?.onState(page, PageState(url = url)) }
            until { page !in engine.pages }
            assertEquals(opener.id, workspace.current.id)
        }
        // Or it knows the address from the start.
        engine.openPopup("known", "chrome://extensions/?id=known", opener.pageId)
        assertTrue("known" !in engine.pages)
        assertEquals(listOf("abc", null, "known"), shown)
        assertEquals(listOf("https://one.example/"), workspace.urls)
        assertTrue(workspace.archive.entries.isEmpty())
        // A page that is already there stays: only a tab made for the address goes.
        engine.listener?.onState(opener.pageId, PageState(url = "chrome://extensions/"))
        assertEquals("https://one.example/", workspace.current.url)
    }

    @Test
    fun `an empty page a site wrote into is a page and not the home`() {
        val (workspace, engine) = process.window()
        workspace.submit("https://bank.example/")
        val pageId = workspace.current.pageId
        // The engine reports the blank page before a load starts; that one stays what it was.
        engine.listener?.onState(pageId, PageState(url = "about:blank"))
        assertEquals("https://bank.example/", workspace.current.url)
        engine.listener?.onState(pageId, PageState(url = "about:blank", isScripted = true))
        assertEquals("about:blank", workspace.current.url)
        assertFalse(workspace.current.isBlank)
        workspace.newTab()
        assertTrue(workspace.current.isBlank)
    }

    @Test
    fun `only the page on screen may ask`() {
        val (workspace, engine) = process.window()
        workspace.submit("https://one.example/")
        val first = workspace.current
        workspace.submitInNewTab("https://two.example/")
        fun alert(id: String, pageId: String) = PageDialog(id, pageId, "one.example", "Hi", PageDialog.Kind.Alert)

        engine.listener?.onDialog(alert("behind", first.pageId))
        assertEquals(PageDialogResponse.Cancel, engine.answers["behind"])
        engine.listener?.onDialog(alert("front", workspace.current.pageId))
        assertEquals("front", workspace.dialog.value?.id)
        val request = PagePermissionRequest("camera", first.pageId, "https://one.example", setOf(PagePermission.CAMERA))
        engine.listener?.onPermissionRequest(request)
        assertNull(workspace.permission.value)

        workspace.selectTab(first.id)
        assertNull(workspace.dialog.value)
        assertEquals(PageDialogResponse.Cancel, engine.answers["front"])
        assertEquals("camera", workspace.permission.value?.id)
        workspace.answerPermission("camera", setOf(PagePermission.CAMERA), remember = false)
        assertNull(workspace.permission.value)
    }

    @Test
    fun `a tab goes by the name its page of a Space was given`() {
        val (workspace, engine) = process.window()
        val space = checkNotNull(workspace.createSpace("Work"))
        workspace.selectSpace(space)
        workspace.submit("https://a.example/")
        engine.finish("https://a.example/", "a")
        assertTrue(workspace.pin(PinTarget.Pinned(space)))
        fun tab() = workspace.state.value.selectedTab
        assertNull(tab()?.name)
        val page = workspace.state.value.sidebar.pinned.single().id
        assertTrue(workspace.renamePage(page, "Mine"))
        assertEquals("Mine", tab()?.name)
        engine.finish("https://a.example/", "a, loaded again")
        assertEquals("Mine", tab()?.name)
        assertEquals("a, loaded again", tab()?.title)
        assertEquals("Mine", workspace.searchCandidates().first().title)
        workspace.submit("https://b.example/")
        assertNull(tab()?.name)
        workspace.newPrivateTab()
        workspace.submit("https://a.example/")
        assertTrue(checkNotNull(tab()).isPrivate)
        assertNull(tab()?.name)
    }

    @Test
    fun `sidebar edits show at once and survive the process`() {
        val (workspace, engine) = process.window()
        val space = checkNotNull(workspace.createSpace("Work"))
        workspace.selectSpace(space)
        assertEquals("Work", workspace.state.value.spaces.last().title)
        val folder = checkNotNull(workspace.createFolder("Docs", space))
        for (name in listOf("a", "b", "c")) {
            workspace.submit("https://$name.example/")
            engine.finish("https://$name.example/", name)
            assertTrue(workspace.pin(PinTarget.Pinned(space)))
        }
        assertTrue(workspace.pin(PinTarget.Favorites))
        fun page(title: String) = workspace.state.value.sidebar.pinned.first { it is SidebarRow.Page && it.title == title }.id

        val a = page("a")
        assertTrue(workspace.renamePage(a, "First"))
        assertTrue(workspace.canDrop(listOf(a), folder, DropPosition.INSIDE))
        assertTrue(workspace.drop(listOf(a), folder, DropPosition.INSIDE))
        assertTrue(workspace.setFolderExpanded(folder, false))
        assertTrue(workspace.state.value.sidebar.pinned.none { it.id == a })
        assertTrue(workspace.setFolderExpanded(folder, true))
        assertTrue(workspace.move(listOf(page("c")), PinTarget.Pinned(space), beforeId = page("b")))
        assertTrue(workspace.removePage(page("b")))
        assertFalse(workspace.canDrop(listOf(folder), a, DropPosition.AFTER))
        val sidebar = workspace.state.value.sidebar
        assertEquals(listOf("c"), sidebar.favorites.map { it.title })
        assertEquals(1, sidebar.pinned.first { it.id == a }.depth)
        assertEquals(3, sidebar.pinned.size)

        val (after, _) = relaunch()
        assertEquals(space, after.state.value.selectedSpaceId)
        assertEquals(sidebar, after.state.value.sidebar)
        after.openSidebarPage(a)
        assertEquals("https://a.example/", after.current.url)
        assertEquals("First", after.current.title)
        assertFalse("the last Space stays", after.deleteSpace(space))
        val home = after.createSpace("Home")
        assertTrue(after.deleteSpace(space))
        assertEquals(home, after.state.value.selectedSpaceId)
        assertEquals(listOf("c"), after.state.value.sidebar.favorites.map { it.title })
    }

    @Test
    fun `unused Today pages go to the archive after the chosen time`() {
        val document = process.document
        val space = checkNotNull(document.createSpace("Work", "globe"))
        val page = checkNotNull(document.addPage("https://old.example/", "Old", PinTarget.Today(space), space, now))
        val (workspace, _) = process.window()
        workspace.selectSpace(space)
        assertEquals(listOf(page), workspace.state.value.sidebar.today.map { it.id })
        workspace.tabLifetime = "12h"
        assertEquals("12h", workspace.tabLifetime)

        now += 11 * 3_600_000L
        runBlocking { document.archiveInactivePages() }
        assertEquals(1, workspace.state.value.sidebar.today.size)
        now += 2 * 3_600_000L
        runBlocking { document.archiveInactivePages() }
        assertTrue(workspace.state.value.sidebar.today.isEmpty())
        val entry = workspace.archive.entries.single()
        assertEquals("https://old.example/", entry.url)
        assertEquals(ArchiveEntry.CloseKind.AUTOMATIC, entry.closedBy)

        val (after, _) = relaunch()
        assertEquals("12h", after.tabLifetime)
    }

    @Test
    fun `Auto-Archive waits until every window has its tabs back`() {
        val document = process.document
        val space = checkNotNull(document.createSpace("Work", "globe"))
        document.addPage("https://old.example/", "Old", PinTarget.Today(space), space, now)
        val (workspace, _) = process.window()
        workspace.selectSpace(space)
        workspace.tabLifetime = "12h"
        val opening = Any()
        document.updateLease(opening, ProfileDocument.Lease(null, isActive = false, isReady = false))

        now += 13 * 3_600_000L
        runBlocking { document.archiveInactivePages() }
        assertEquals(1, workspace.state.value.sidebar.today.size)

        document.updateLease(opening, ProfileDocument.Lease(null, isActive = false, isReady = true))
        runBlocking { document.archiveInactivePages() }
        assertTrue(workspace.state.value.sidebar.today.isEmpty())
    }

    @Test
    fun `two windows share the tabs but not the selection`() {
        val (left, leftEngine) = process.window()
        left.submit("https://one.example/")
        leftEngine.finish("https://one.example/", "One")
        val one = left.current.id
        left.submitInNewTab("https://two.example/")
        val (right, rightEngine) = process.window()
        right.selectTab(one)
        assertEquals(left.urls, right.urls)
        assertNotEquals(left.current.id, right.current.id)

        // A page followed in one window moves in the other, once.
        left.selectTab(one)
        val loads = rightEngine.loads.size
        leftEngine.finish("https://one.example/next", "Next")
        assertEquals("https://one.example/next", right.current.url)
        assertEquals(loads + 1, rightEngine.loads.size)
        val leftLoads = leftEngine.loads.size
        rightEngine.finish("https://one.example/redirected", "Next")
        assertEquals(leftLoads, leftEngine.loads.size)

        right.newPrivateTab()
        assertEquals(2, left.state.value.tabs.size)
        right.selectTab(one)
        left.closeTab(one)
        assertTrue(right.state.value.tabs.none { it.id == one })
        assertTrue(rightEngine.pages.values.none { it.url.startsWith("https://one.example") })
    }

    @Test
    fun `search offers open tabs first, then pages of the Spaces`() {
        val (workspace, engine) = process.window()
        val space = checkNotNull(workspace.createSpace("Work"))
        for (name in listOf("a", "b", "c")) {
            workspace.submitInNewTab("https://$name.example/")
            engine.finish("https://$name.example/", name)
        }
        val (a, b, c) = workspace.state.value.tabs
        workspace.pin(PinTarget.Favorites)
        workspace.closeTab(c.id)
        workspace.submitInNewTab("https://secret.example/", isPrivate = true)
        workspace.selectTab(a.id)
        assertEquals(b.id, workspace.state.value.switcherTabIds.first())
        val candidates = workspace.searchCandidates()
        assertEquals(listOf(a.id, b.id), candidates.dropLast(1).map { it.id })
        assertEquals("https://c.example/" to "Favorites in Work", candidates.last().run { url to location })

        val archived = runBlocking { workspace.searchArchive("c.example") }.single()
        workspace.openSearchCandidate(candidates.last().id)
        assertEquals("https://c.example/", workspace.current.url)
        workspace.openSearchCandidate(archived.id)
        assertEquals(2, workspace.urls.count { it == "https://c.example/" })
        assertEquals(space, workspace.state.value.selectedSpaceId)
    }

    @Test
    fun `the stack moves a chosen tab to the end unless it is swiped to`() {
        val (workspace, _) = process.window()
        workspace.submit("https://one.example/")
        workspace.submitInNewTab("https://two.example/")
        val (one, two) = workspace.state.value.tabs.map { it.id }
        workspace.selectTabInPlace(one)
        assertEquals(listOf(one, two), workspace.state.value.switcherTabIds)
        workspace.selectTabInPlace(two)
        workspace.selectTab(one)
        assertEquals(listOf(two, one), workspace.state.value.switcherTabIds)

        workspace.duplicateTab(one)
        assertEquals("https://one.example/", workspace.current.url)
        assertEquals(3, workspace.state.value.tabs.size)
    }

    @Test
    fun `tabs that closed together come back in their places`() {
        val (workspace, _) = process.window()
        workspace.submit("https://one.example/")
        for (name in listOf("two", "three", "four")) workspace.submitInNewTab("https://$name.example/")
        workspace.newPrivateTab()
        val (one, two, three, four, private) = workspace.state.value.tabs.map { it.id }
        workspace.selectTabInPlace(three)
        val order = workspace.state.value.switcherTabs.map { it.url }
        val closed = checkNotNull(workspace.closeTabs(listOf(one, three, four, private), showing = two))
        assertEquals(listOf(two), workspace.state.value.tabs.map { it.id })
        val opened = workspace.reopen(closed)
        assertEquals(setOf(one, three, four), opened.keys)
        assertEquals(order - "about:blank", workspace.state.value.switcherTabs.map { it.url })
        assertEquals("https://three.example/", workspace.current.url)
        assertTrue(workspace.archive.entries.isEmpty())

        val all = checkNotNull(workspace.closeTabs(workspace.state.value.tabs.map { it.id }))
        assertTrue(workspace.state.value.tabs.single().isBlank)
        // Undo takes the blank tab away, unless a page opened in it.
        workspace.reopen(all)
        assertEquals(order - "about:blank", workspace.state.value.switcherTabs.map { it.url })
        assertEquals("https://three.example/", workspace.current.url)
        val again = checkNotNull(workspace.closeTabs(workspace.state.value.tabs.map { it.id }))
        workspace.submit("https://five.example/")
        workspace.reopen(again)
        assertTrue("https://five.example/" in workspace.urls)
        assertEquals(5, workspace.urls.size)
    }

    @Test
    fun `a tab moved by hand keeps its place through a launch, and its place pins it or lets it go`() {
        val (before, _) = process.window()
        process.settings.tabLayout.value = "grid"
        before.submit("https://one.example/")
        for (name in listOf("two", "three", "four", "five")) before.submitInNewTab("https://$name.example/")
        val (one, two, three, four, five) = before.state.value.tabs.map { it.id }
        before.moveTab(five, before = two, isPinned = false)
        assertEquals(listOf(one, five, two, three, four), before.state.value.switcherTabIds)
        before.moveTab(one, before = null, isPinned = false)
        before.moveTab(two, before = two, isPinned = false)
        before.moveTab("gone", before = two, isPinned = true)
        assertEquals(listOf(five, two, three, four, one), before.state.value.switcherTabIds)
        before.selectTab(three)
        assertEquals("the grid leaves tabs in place", listOf(five, two, three, four, one), before.state.value.switcherTabIds)

        before.setTabPinned(four, true)
        before.moveTab(two, before = four, isPinned = true)
        before.moveTab(one, before = null, isPinned = true)
        assertEquals(listOf(two, four, one, five, three), before.state.value.switcherTabIds)
        before.moveTab(one, before = five, isPinned = false)
        assertEquals(listOf(two, four), before.state.value.tabs.filter { it.isPinned }.map { it.id })
        before.submitInNewTab("https://secret.example/", isPrivate = true)
        val secret = before.current.id
        before.moveTab(secret, before = null, isPinned = true)
        assertEquals("its pin is this window's", listOf(two, four, secret, one, five, three), before.state.value.switcherTabIds)
        assertTrue(before.current.isPinned)
        before.moveTab(secret, before = five, isPinned = false)
        assertEquals(listOf(two, four, one, secret, five, three), before.state.value.switcherTabIds)
        assertFalse(before.current.isPinned)

        val (after, _) = relaunch()
        assertEquals(listOf(two, four, one, five, three), after.state.value.switcherTabIds)
    }

    @Test
    fun `pinned tabs stay first, through a launch and an undone close`() {
        val (before, _) = process.window()
        before.submit("https://one.example/")
        for (name in listOf("two", "three", "four")) before.submitInNewTab("https://$name.example/")
        val (one, two, three, four) = before.state.value.tabs.map { it.id }
        before.setTabPinned(three, true)
        before.setTabPinned(one, true)
        assertEquals(listOf(three, one, two, four), before.state.value.switcherTabIds)
        before.selectTab(three)
        before.selectTab(two)
        assertEquals(listOf(three, one, four, two), before.state.value.switcherTabIds)

        val (after, _) = relaunch()
        assertEquals(listOf(three, one), after.state.value.switcherTabs.filter { it.isPinned }.map { it.id })
        val closed = checkNotNull(after.closeTabs(listOf(three)))
        val again = after.reopen(closed).getValue(three)
        assertEquals(listOf(again, one, four, two), after.state.value.switcherTabIds)
        assertTrue(after.state.value.tabs.first { it.id == again }.isPinned)

        after.setTabPinned(again, false)
        assertEquals(listOf(one, again, four, two), after.state.value.switcherTabIds)
        after.submitInNewTab("https://secret.example/", isPrivate = true)
        val private = after.current.id
        after.setTabPinned(private, true)
        assertEquals(listOf(one, private), after.state.value.switcherTabIds.take(2))
        after.closeTab(private)
        after.duplicateTab(one)
        assertFalse(after.current.isPinned)
    }

    @Test
    fun `pages of a Space open once and take the title of the open page`() {
        val (workspace, engine) = process.window()
        val space = checkNotNull(workspace.createSpace("Work"))
        workspace.submit("https://one.example/")
        engine.finish("https://one.example/", "One")
        assertTrue(workspace.pin(PinTarget.Favorites))
        assertNull("a Favorite is no pin of a Space", workspace.pinnedPageId("https://one.example/"))
        assertTrue(workspace.removePage(workspace.state.value.sidebar.favorites.single().id))
        assertTrue(workspace.pin(PinTarget.Pinned(space)))
        val page = checkNotNull(workspace.pinnedPageId("https://one.example/"))
        engine.finish("https://one.example/", "Renamed")
        assertEquals("Renamed", (workspace.state.value.sidebar.pinned.single() as SidebarRow.Page).title)
        workspace.openSidebarPage(page)
        assertEquals(1, workspace.state.value.tabs.size)

        val today = checkNotNull(process.document.addPage("https://t.example/", "T", PinTarget.Today(space), space, now))
        assertTrue(workspace.removePage(today))
        assertEquals("https://t.example/", workspace.archive.entries.single().url)
        workspace.newPrivateTab()
        workspace.submit("https://secret.example/")
        assertFalse(workspace.pin(PinTarget.Favorites))
    }

    @Test
    fun `an archived chat is deleted with its messages`() {
        val (workspace, engine) = process.window()
        val chat = ProfileDocument.newId()
        workspace.openChat(chat)
        assertEquals(chat, workspace.current.chatId)
        assertTrue(engine.pages.isEmpty())
        val archived = checkNotNull(workspace.closeTab(workspace.current.id))
        assertTrue(runBlocking { workspace.deleteArchived(archived) })
        assertEquals(listOf(chat), deletedChats)
        assertFalse(workspace.restoreArchived(archived))
        assertNotNull(workspace.state.value.archiveError)

        val boundary = runBlocking { workspace.archiveBoundary() }
        workspace.submit("https://one.example/")
        workspace.closeTab(workspace.current.id)
        assertTrue(runBlocking { workspace.clearArchive(boundary) })
        assertEquals(1, workspace.archive.entries.size)
        assertTrue(runBlocking { workspace.clearArchive() })
        assertTrue(workspace.archive.entries.isEmpty())
    }

    @Test
    fun `restoring never waits for the database, however many tabs closed`() {
        val document = process.document
        val tabs = (1..320).map { checkNotNull(document.createTab("https://$it.example/")) }
        val archived = tabs.map { checkNotNull(document.closeTab(it, archives = true, displayTitle = null)) }
        // Listing the archive pushes no closed tab out, and deleting one entry leaves the others known.
        runBlocking {
            document.loadArchive("", null, ProfileDocument.ARCHIVE_PAGE)
            assertTrue(document.deleteArchived(archived[1]))
        }
        val gate = CountDownLatch(1)
        CoroutineScope(document.storeDispatcher).launch { gate.await() }
        try {
            assertNotNull(document.restoreArchivedTab(archived[0]))
            assertNotNull(document.restoreArchivedTab(archived[319]))
            assertNull(document.restoreArchivedTab(archived[1]))
            assertNull(document.restoreArchivedTab(archived[0]))
        } finally {
            gate.countDown()
        }
        assertEquals(listOf("https://1.example/", "https://320.example/"), document.tabs.map { it.record.urlString })
    }

    @Test
    fun `an extension sees the tabs nobody has shown since the launch`() {
        val (workspace, web) = process.window()
        workspace.submit("https://one.example/")
        web.finish("https://one.example/", "One")
        workspace.submitInNewTab("https://two.example/")
        web.finish("https://two.example/", "Two")
        process.document.createTab("https://three.example/")
        workspace.newTab()
        workspace.selectTab(workspace.state.value.tabs[1].id)
        val installed = MutableStateFlow(emptyList<EngineExtension>())
        val extensions = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(EngineExtensions::class.java)) { _, _, _ -> installed } as EngineExtensions
        // Histories are saved a moment after a page changes.
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(3))
        process.die()
        process = Process()
        val (after, restored) = process.window(extensions = extensions)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(10))
        assertEquals(listOf("https://two.example/"), restored.pages.values.map { it.url })

        val extension = EngineExtension("id", "Name", "1", "", isEnabled = false, false, emptyList(), null, false)
        installed.value = listOf(extension)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(10))
        assertEquals(1, restored.pages.size)
        installed.value = listOf(extension.copy(isEnabled = true))
        until {
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(100))
            restored.pages.size == 3
        }
        assertEquals(listOf("https://two.example/", "https://one.example/", "https://three.example/"), restored.pages.values.map { it.url })
        assertEquals("history of https://one.example/", restored.pages.values.elementAt(1).history)
        assertEquals("https://two.example/", restored.selected?.url)
        assertEquals("One", after.state.value.tabs.first().title)

        // A page that is there already is only selected.
        after.selectTab(after.state.value.tabs.first().id)
        assertEquals("https://one.example/", restored.selected?.url)
        assertEquals(3, restored.loads.size)
    }

    @Test
    fun `errors leave the tabs as they are`() {
        var opens = 0
        val memory = WindowMemory.attach(process.settings.preferences, null, ProfileDocument::newId)
        val workspace = BrowserWorkspace(
            context, memory, FakePageEngine(), null, process.settings,
            { if (opens++ == 0) error("damaged") else process.document }, process.scope,
            copyChat = { null }, opensPrivately = { false },
        )
        runBlocking { workspace.restore() }
        assertFalse(workspace.state.value.isReady)
        assertNotNull(workspace.state.value.sessionError)
        assertTrue(runBlocking { workspace.retryPersistence() })
        assertNull(workspace.state.value.sessionError)

        workspace.submit("ftp://one.example/")
        assertNotNull(workspace.state.value.navigationError)
        workspace.submit("ftp://two.example/")
        assertEquals(2, workspace.state.value.navigationErrorCount)
        assertTrue(workspace.current.isBlank)
        process.document.createTab("ftp://synced.example/")
        assertNotNull(workspace.state.value.tabs.last().page.error)
        workspace.shutdown()
    }

    @Test
    fun `links name the app's actions`() {
        assertEquals(AppLink.VOICE_SEARCH, AppLink.from(AppLink.VOICE_SEARCH.uri))
        assertNull(AppLink.from(Uri.parse("openarc://chat/1")))
        assertNull(AppLink.from(Uri.parse("https://search")))
    }

    @Test
    fun `an edit still waiting for the disk is kept when sync replaces the Spaces`() {
        val document = process.document
        val first = checkNotNull(document.createSpace("First", "globe"))
        runBlocking { document.flush() }
        val synced = document.snapshot.let { spaces ->
            spaces.copy(spaces = spaces.spaces?.map { if (it.id == first) it.copy(title = "Synced") else it })
        }
        val gate = CountDownLatch(1)
        process.scope.launch(document.storeDispatcher) {
            gate.await()
            document.applyRemoteSnapshot(synced)
        }
        document.createSpace("Second", "globe")
        gate.countDown()
        until { document.snapshot.spaces.orEmpty().any { it.title == "Synced" } }
        assertTrue(document.snapshot.spaces.orEmpty().any { it.title == "Second" })
        runBlocking { document.flush() }
        val stored = runBlocking { withContext(document.storeDispatcher) { document.store.loadSnapshot() } }
        assertEquals(document.snapshot.spaces?.map { it.title }, stored?.spaces?.map { it.title })
    }

    /** The profile's database takes no tabs, as on a full disk, until this runs again with false. */
    private fun refuseTabs(refuses: Boolean) {
        val file = File(context.filesDir, "MobileProfile/OpenArc.sqlite").path
        SQLiteDatabase.openDatabase(file, null, SQLiteDatabase.OPEN_READWRITE).use {
            it.execSQL(
                if (!refuses) "DROP TRIGGER refuse" else
                    "CREATE TRIGGER refuse BEFORE INSERT ON browser_mobile_tabs BEGIN SELECT RAISE(ABORT, 'full'); END",
            )
        }
    }

    @Test
    fun `a page that moved while the disk was full is not driven back`() {
        val (workspace, engine) = process.window()
        workspace.submit("https://one.example/")
        engine.finish("https://one.example/", "One")
        assertTrue(runBlocking { process.document.flush() })

        refuseTabs(true)
        process.document.createTab("https://two.example/")
        assertFalse(runBlocking { process.document.flush() })
        repeat(40) { process.document.createSpace("Space", "globe") }
        assertFalse(process.document.canEdit)
        engine.finish("https://one.example/next", "Next")

        refuseTabs(false)
        assertTrue(runBlocking { process.document.flush() })
        process.document.createTab("https://three.example/")
        until { "https://three.example/" in workspace.urls }
        assertEquals("https://one.example/next", engine.selected?.url)
        assertEquals("https://one.example/next", workspace.current.url)
        assertTrue("https://two.example/" in workspace.urls)
    }

    @Test
    fun `clearing the history forgets where the tabs have been`() {
        val (before, engine) = process.window()
        before.submit("https://one.example/")
        engine.finish("https://one.example/", "One")
        before.setActive(false)
        before.forgetHistory()
        val (after, restored) = relaunch()
        assertEquals("https://one.example/", after.current.url)
        assertNull(restored.selected?.history)
    }

    @Test
    fun `a file has its name, comes back after a launch and stays on this device`() {
        val file = "content://com.levochkaa.openarc.files/6f2c1e0a-1111-4222-8333-444455556666/My%20page.html"
        val (workspace, engine) = process.window()
        workspace.openLinkFromAnotherApp(file)
        assertEquals(listOf(file), workspace.urls)
        assertEquals("My page.html", workspace.current.title)
        engine.listener?.onState(workspace.current.pageId, PageState("https://a.example/", title = "A"))
        engine.listener?.onState(workspace.current.pageId, PageState(file))
        assertEquals("My page.html", workspace.current.title)
        // The list for the other devices is what reached the disk.
        runBlocking { process.document.flush() }
        assertEquals(emptyList<Any>(), process.document.localMobileTabs())
        val (after, _) = relaunch()
        assertEquals(file to "My page.html", after.current.url to after.current.title)
        assertFalse(after.pin(PinTarget.Favorites))
    }

    @Test
    fun `a link from another app waits for the tabs`() {
        val engine = FakePageEngine()
        val memory = WindowMemory.attach(process.settings.preferences, null, ProfileDocument::newId)
        val workspace = BrowserWorkspace(
            context, memory, engine, null, process.settings, { process.document }, process.scope,
            copyChat = { null }, opensPrivately = { "adult" in it },
        )
        workspace.openLinkFromAnotherApp("https://linked.example/")
        workspace.openLinkFromAnotherApp("file:///etc/hosts")
        runBlocking { workspace.restore() }
        assertEquals(listOf("https://linked.example/"), workspace.urls)
        assertEquals(1, workspace.state.value.openedLinkCount)
        assertEquals(listOf("https://linked.example/"), engine.sent)
        workspace.openLinkFromAnotherApp("https://named.example/", isForBrowser = true)
        workspace.submit("https://typed.example/")
        assertEquals("the app named the browser, the person typed the address", 1, engine.sent.size)
        workspace.submit("https://adult.example/")
        assertTrue(workspace.current.isPrivate)
        workspace.shutdown()
        assertTrue(engine.isShutDown)
    }
}
