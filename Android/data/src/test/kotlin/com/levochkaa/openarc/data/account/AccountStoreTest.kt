package com.levochkaa.openarc.data.account

import android.content.Context
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.AccountProvider
import com.levochkaa.openarc.data.LinkedProvider
import com.levochkaa.openarc.data.SyncState
import com.levochkaa.openarc.data.sync.SyncTiming
import com.levochkaa.openarc.data.sync.TestProfile
import com.levochkaa.openarc.data.sync.TestSecrets
import com.levochkaa.openarc.data.sync.TestServer
import com.levochkaa.openarc.data.sync.TestServer.Companion.text
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CountDownLatch
import kotlin.concurrent.thread
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

// A hang must not hold the build.
private const val TIMEOUT = 30_000L

@RunWith(RobolectricTestRunner::class)
class AccountStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = TestServer()
    private val secrets = TestSecrets()
    private lateinit var profile: TestProfile
    private lateinit var account: AccountStore
    private val main = MainScope()

    @Before
    fun start() {
        server.start()
        profile = TestProfile(folder.root, "3F2504E0-4F89-41D3-9A0C-0305E82C3301")
        account = launchAccount()
    }

    @After
    fun stop() {
        main.cancel()
        profile.close()
        server.stop()
    }

    /** What the process does as it starts, with a window in front. */
    private fun launchAccount(): AccountStore {
        val account = AccountStore(
            context = ApplicationProvider.getApplicationContext<Context>(),
            secrets = secrets,
            openProfile = { profile },
            packagedServer = server.url,
            timing = SyncTiming(pushDelay = 10.milliseconds, poll = 100.milliseconds, retry = 20.milliseconds),
            scope = main,
        )
        account.setActive(true)
        wait { account.start() }
        return account
    }

    private fun <T> wait(block: suspend () -> T): T {
        val result = main.async { block() }
        waitUntil { result.isCompleted }
        @OptIn(ExperimentalCoroutinesApi::class)
        return result.getCompleted()
    }

    private fun waitUntil(condition: () -> Boolean) {
        val deadline = System.nanoTime() + 10_000_000_000
        while (!condition()) {
            check(System.nanoTime() < deadline) { "timed out; state ${account.state.value}, requests ${server.paths}" }
            shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(5))
            Thread.sleep(5)
        }
    }

    private fun signIn() {
        wait { account.requestEmailCode(" ${TestServer.EMAIL} ") }
        assertEquals(TestServer.EMAIL, account.state.value.emailSignIn)
        wait { account.signIn(TestServer.EMAIL, "123 456") }
        assertEquals(TestServer.EMAIL, account.state.value.email)
    }

    private fun signInAndSync() {
        signIn()
        waitUntil { account.state.value.sync == SyncState.ON && account.state.value.lastSync != null }
    }

    @Test(timeout = TIMEOUT)
    fun `an email code signs in and sync starts by itself`() {
        wait { account.loadProviders() }
        assertEquals(
            listOf(AccountProvider.APPLE, AccountProvider.GOOGLE, AccountProvider.GITHUB, AccountProvider.EMAIL),
            account.state.value.providers,
        )
        wait { account.requestEmailCode("nobody") }
        assertNotNull(account.state.value.error)

        wait { account.requestEmailCode(TestServer.EMAIL) }
        assertTrue(account.state.value.canResendCode)
        wait { account.signIn(TestServer.EMAIL, "654321") }
        assertFalse(account.state.value.isSignedIn)
        assertEquals("That code is wrong or has expired.", account.state.value.error)

        signIn()
        assertNull(account.state.value.emailSignIn)
        assertNull(account.state.value.error)
        waitUntil { account.state.value.sync == SyncState.ON && "/v1/sync/pull" in server.paths }
        val sent = server.requests.last { it.first == "/v1/auth/email/verify" }.second
        assertEquals("Android", sent.text("devicePlatform"))
        assertEquals("true", sent.text("issueRefreshToken"))
        assertTrue(server.token in secrets.values.values.single())
        assertTrue(secrets.writtenOnMain.isEmpty())
    }

    @Test(timeout = TIMEOUT)
    fun `a web sign-in ends in a later process`() {
        val url = wait { account.startWebSignIn(AccountProvider.GOOGLE) }
        assertTrue(url!!.startsWith("${server.url}/v1/auth/web/google/start?code_challenge="))
        assertFalse(account.state.value.isSigningIn)

        account = launchAccount()
        wait { account.finishWebSignIn("openarc-auth://callback?code=web-code") }
        assertTrue(account.state.value.isSignedIn)
        assertEquals(43, server.requests.last { it.first == "/v1/auth/web/exchange" }.second.text("codeVerifier").length)

        // Nobody waits for this one.
        assertFalse(wait { account.finishWebSignIn("openarc-auth://callback?code=web-code") })
        assertEquals(1, server.paths.count { it == "/v1/auth/web/exchange" })
    }

    @Test(timeout = TIMEOUT)
    fun `an answer a page made up does not spoil the sign-in`() {
        wait { account.startWebSignIn(AccountProvider.GOOGLE) }
        wait { account.finishWebSignIn("openarc-auth://callback?error=access_denied") }
        wait { account.finishWebSignIn("openarc-auth://callback") }
        assertFalse(account.state.value.isSignedIn)
        wait { account.finishWebSignIn("openarc-auth://callback?code=web-code") }
        assertTrue(account.state.value.isSignedIn)
    }

    @Test(timeout = TIMEOUT)
    fun `a refused web sign-in is not an error`() {
        wait { account.startWebSignIn(AccountProvider.APPLE) }
        assertTrue(wait { account.finishWebSignIn("openarc-auth://callback?error=access_denied") })
        assertFalse(account.state.value.isSignedIn)
        assertNull(account.state.value.error)
    }

    @Test(timeout = TIMEOUT)
    fun `a provider joins the signed-in account, also in a later process, and leaves it`() {
        assertNull(wait { account.startLinking(AccountProvider.GOOGLE) })
        signIn()
        assertNull(wait { account.startWebSignIn(AccountProvider.GOOGLE) })
        wait { account.loadSignInMethods() }
        assertEquals(emptyList<LinkedProvider>(), account.state.value.methods?.linked)
        assertEquals(TestServer.EMAIL, account.state.value.methods?.email)
        assertTrue(AccountProvider.GITHUB in account.state.value.methods!!.offered)

        val url = wait { account.startLinking(AccountProvider.GOOGLE) }!!
        assertTrue(url.startsWith("${server.url}/v1/auth/web/google/start?code_challenge="))
        assertTrue(url.endsWith("&link=1"))
        account = launchAccount()
        assertTrue(wait { account.finishWebSignIn("openarc-auth://callback?code=link-code") })
        val google = listOf(LinkedProvider(AccountProvider.GOOGLE, null, canUnlink = true))
        assertEquals(google, account.state.value.methods?.linked)
        assertEquals(43, server.requests.last { it.first == "/v1/account/identities" && it.second.isNotEmpty() }.second.text("codeVerifier").length)
        assertFalse("/v1/auth/web/exchange" in server.paths)
        waitUntil { account.state.value.methods?.offered.orEmpty().isNotEmpty() }
        assertFalse(wait { account.finishWebSignIn("openarc-auth://callback?code=link-code") })

        wait { account.unlink(AccountProvider.GOOGLE) }
        assertEquals(emptyList<LinkedProvider>(), account.state.value.methods?.linked)
        assertTrue(account.state.value.isSignedIn)
        account.signOut()
        assertNull(account.state.value.methods)
    }

    @Test(timeout = TIMEOUT)
    fun `another account's provider is refused, and an older server has no list`() {
        signIn()
        wait { account.loadSignInMethods() }
        wait { account.startLinking(AccountProvider.GITHUB) }
        wait { account.finishWebSignIn("openarc-auth://callback?error=access_denied") }
        assertNull(account.state.value.error)
        wait { account.finishWebSignIn("openarc-auth://callback?code=taken-code") }
        assertEquals("This sign-in already belongs to another OpenArc account.", account.state.value.error)
        assertFalse(account.state.value.isSyncError)
        assertEquals(emptyList<LinkedProvider>(), account.state.value.methods?.linked)
        assertTrue(account.state.value.isSignedIn)

        server.linked = null
        wait { account.loadSignInMethods() }
        assertNull(account.state.value.methods)
    }

    @Test(timeout = TIMEOUT)
    fun `a late answer about the ways to sign in does not undo a newer one`() {
        signIn()
        val late = CountDownLatch(1)
        server.nextIdentities = late
        val first = main.async { account.loadSignInMethods() }
        waitUntil { server.nextIdentities == null }

        server.linked = listOf("google")
        wait { account.loadSignInMethods() }
        assertEquals(1, account.state.value.methods?.linked?.size)
        late.countDown()
        waitUntil { first.isCompleted }
        assertEquals(1, account.state.value.methods?.linked?.size)
    }

    @Test(timeout = TIMEOUT)
    fun `a renamed Space goes up and comes down`() {
        server.addSpace(TestServer.SPACE, "Work")
        signInAndSync()
        waitUntil { "Work" in profile.spaceTitles }

        wait { profile.renameSpace(TestServer.SPACE, "Office") }
        waitUntil { server.requests.any { it.first == "/v1/sync/push" && "Office" in it.second.toString() } }
        val operation = server.requests.last { "Office" in it.second.toString() }.second
            .getValue("operations").jsonArray.single().jsonObject
        assertEquals("patch", operation.text("kind"))
        assertEquals(TestServer.SPACE, operation.text("entityID"))

        // Another device renames it; the poll brings that.
        server.addSpace(TestServer.SPACE, "Studio")
        waitUntil { "Studio" in profile.spaceTitles }
        assertFalse("Office" in profile.spaceTitles)
    }

    @Test(timeout = TIMEOUT)
    fun `this phone's tabs go up under its model`() {
        signInAndSync()
        wait { profile.openTab("tab", "https://example.com/") }
        waitUntil { server.requests.any { "https://example.com/" in it.second.toString() } }
        val push = server.requests.last { "https://example.com/" in it.second.toString() }.second
        assertEquals("7", push.text("protocolVersion"))
        val operation = push.getValue("operations").jsonArray.single().jsonObject
        assertTrue(operation.text("entityID").startsWith("m1:3F2504E0-4F89-41D3-9A0C-0305E82C3301:Pixel 10:"))
    }

    @Test(timeout = TIMEOUT)
    fun `offline changes wait and go once the server answers`() {
        server.addSpace(TestServer.SPACE, "Work")
        signInAndSync()
        waitUntil { "Work" in profile.spaceTitles }

        server.syncStatus = 503
        wait { profile.renameSpace(TestServer.SPACE, "Office") }
        waitUntil { account.state.value.error != null }
        assertEquals("Couldn’t reach the sync server. Check your connection and try again.", account.state.value.error)
        assertEquals(SyncState.ON, account.state.value.sync)

        server.syncStatus = 200
        waitUntil { account.state.value.error == null }
        waitUntil { server.requests.any { it.first == "/v1/sync/push" && "Office" in it.second.toString() } }
        assertTrue("Office" in profile.spaceTitles)
    }

    @Test(timeout = TIMEOUT)
    fun `a token near its end is renewed before the request`() {
        server.nextTokenLife = 60
        signIn()
        waitUntil { account.state.value.lastSync != null }
        assertEquals(1, server.paths.count { it == "/v1/auth/refresh" })
        assertTrue(server.token in secrets.values.values.single())
    }

    @Test(timeout = TIMEOUT)
    fun `a refused token is renewed once, and a dead sign-in asks for a new one`() {
        signInAndSync()
        // The server forgets the token but still takes the refresh token.
        server.token = "revoked"
        waitUntil { "/v1/auth/refresh" in server.paths }
        val last = account.state.value.lastSync!!
        waitUntil { account.state.value.lastSync!! > last }
        assertNull(account.state.value.error)

        server.acceptsRefresh = false
        server.token = "revoked"
        waitUntil { account.state.value.sync == SyncState.SIGN_IN_AGAIN }
        assertTrue(account.state.value.isSignedIn)
        assertNotNull(account.state.value.error)
    }

    @Test(timeout = TIMEOUT)
    fun `sign out forgets the account and keeps the Spaces`() {
        server.addSpace(TestServer.SPACE, "Work")
        signInAndSync()
        waitUntil { "Work" in profile.spaceTitles }

        account.signOut()
        assertFalse(account.state.value.isSignedIn)
        assertEquals(SyncState.OFF, account.state.value.sync)
        assertTrue(secrets.values.isEmpty())
        assertTrue("Work" in profile.spaceTitles)
        wait { profile.accountTabs() }
        val count = server.requests.size
        waitFor(300)
        assertTrue(server.requests.size <= count + 1)

        account = launchAccount()
        assertFalse(account.state.value.isSignedIn)
        assertEquals(SyncState.OFF, account.state.value.sync)
    }

    @Test(timeout = TIMEOUT)
    fun `a paused account stays paused after a launch and resumes`() {
        signInAndSync()
        account.pauseSync()
        waitUntil { account.state.value.sync == SyncState.PAUSED }
        account = launchAccount()
        assertEquals(SyncState.PAUSED, account.state.value.sync)
        account.resumeSync()
        waitUntil { account.state.value.sync == SyncState.ON && account.state.value.lastSync != null }
    }

    @Test(timeout = TIMEOUT)
    fun `sync stands still in the background`() {
        signInAndSync()
        account.setActive(false)
        waitFor(100)
        val count = server.requests.size
        waitFor(400)
        assertEquals(count, server.requests.size)
        account.setActive(true)
        waitUntil { server.requests.size > count }
    }

    @Test(timeout = TIMEOUT)
    fun `a worker the store's thread refuses is not started over and over`() {
        signInAndSync()
        val gate = CountDownLatch(1)
        server.gate = gate
        val count = server.requests.size
        waitUntil { server.requests.size > count }
        // The poll asks for the next pull while this one is out.
        waitFor(300)
        profile.close()
        gate.countDown()
        waitFor(100)
        val dispatches = profile.dispatches.get()
        waitFor(300)
        assertTrue(profile.dispatches.get() - dispatches < 20)
    }

    @Test(timeout = TIMEOUT)
    fun `a deleted account leaves a profile that can join another`() {
        signInAndSync()
        assertTrue(wait { account.deleteAccount(erasingWebsiteData = false) })
        assertFalse(account.state.value.isSignedIn)
        assertNull(account.state.value.error)
        assertTrue(secrets.values.isEmpty())
        assertNull(profile.store.syncOwner())
    }

    @Test(timeout = TIMEOUT)
    fun `a profile that opens late still syncs`() {
        signIn()
        var opens = 0
        account = AccountStore(
            context = ApplicationProvider.getApplicationContext<Context>(),
            secrets = secrets,
            openProfile = { if (opens++ == 0) error("full") else profile },
            packagedServer = server.url,
            scope = main,
        )
        wait { account.start() }
        assertFalse(account.state.value.isSignedIn)
        assertNotNull(account.state.value.error)
        account.setActive(true)
        waitUntil { account.state.value.email == TestServer.EMAIL }
        assertNull(account.state.value.error)
    }

    @Test(timeout = TIMEOUT)
    fun `only HTTPS or this device is a server`() {
        for (address in listOf("", "example.com", "http://example.com", "https://example.com/api", "https://a@b.com")) {
            assertFalse(address, account.setServer(address))
        }
        assertTrue(account.setServer("https://Sync.example.com:443/"))
        waitUntil { account.state.value.serverUrl == "https://sync.example.com" }
    }

    @Test(timeout = TIMEOUT)
    fun `another server is asked for its ways to sign in at once`() {
        val address = account.state.value.serverUrl
        // It breaks every connection off. To a port nobody listens on, WSL lets a connection wait instead of refusing it.
        ServerSocket(0, 50, InetAddress.getByName("127.0.0.1")).use { broken ->
            thread(isDaemon = true) { runCatching { while (true) broken.accept().close() } }
            assertTrue(account.setServer("http://127.0.0.1:${broken.localPort}"))
            wait { account.loadProviders() }
        }
        assertNotNull(account.state.value.error)
        assertNull(account.state.value.providers)

        assertTrue(account.setServer(address))
        wait { account.loadProviders() }
        assertNull(account.state.value.error)
        assertEquals(4, account.state.value.providers?.size)
    }

    private fun waitFor(millis: Long) {
        val end = System.nanoTime() + millis * 1_000_000
        waitUntil { System.nanoTime() > end }
    }
}
