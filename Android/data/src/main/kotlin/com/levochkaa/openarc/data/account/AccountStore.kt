package com.levochkaa.openarc.data.account

import android.content.Context
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.edit
import com.levochkaa.openarc.data.Account
import com.levochkaa.openarc.data.AccountProvider
import com.levochkaa.openarc.data.AccountState
import com.levochkaa.openarc.data.LinkedProvider
import com.levochkaa.openarc.data.SignInMethods
import com.levochkaa.openarc.data.SyncState
import com.levochkaa.openarc.data.ai.SecretStore
import com.levochkaa.openarc.data.search.SiteSearches
import com.levochkaa.openarc.data.sync.SiteSearchSync
import com.levochkaa.openarc.data.sync.SyncProfile
import com.levochkaa.openarc.data.sync.SyncService
import com.levochkaa.openarc.data.sync.SyncTiming
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import uniffi.openarc_core.CoreSyncBindingState
import uniffi.openarc_core.CoreSyncPhase
import uniffi.openarc_core.CoreWebSignInCallbackException
import uniffi.openarc_core.coreAccountRandomVerifier
import uniffi.openarc_core.coreAccountSignInCode
import uniffi.openarc_core.coreAccountSignInEmail
import uniffi.openarc_core.coreAccountWebLinkUrl
import uniffi.openarc_core.coreAccountWebSignInCode
import uniffi.openarc_core.coreAccountWebSignInUrl
import uniffi.openarc_core.coreSyncOwnerBaseUrl

/** The account, its server and that server's sync. Main thread only. */
class AccountStore(
    private val context: Context,
    private val secrets: SecretStore,
    private val openProfile: suspend () -> SyncProfile,
    private val sites: SiteSearches? = null,
    /** Clears every cookie, cache and site's storage in the engine. */
    private val eraseWebsiteData: suspend () -> Unit = {},
    private val packagedServer: String = OFFICIAL_SERVER,
    private val timing: SyncTiming = SyncTiming(),
    private val scope: CoroutineScope = MainScope(),
) : Account {
    private class Server(val client: ServerClient, val sync: SyncService)

    private val preferences = context.getSharedPreferences("sync", Context.MODE_PRIVATE)
    private val sessions = SessionStore(secrets)
    private val mutableState = MutableStateFlow(AccountState())
    override val state: StateFlow<AccountState> = mutableState.asStateFlow()

    /** Changes of the account go one at a time: each waits for the store's thread in between. */
    private val lock = Mutex()
    private val started = CompletableDeferred<Unit>()
    private lateinit var profile: SyncProfile

    /** Null until [start], and when the profile did not open or the address is wrong. */
    private var server: Server? = null

    /** On the way to the server chosen last. */
    private var connecting: Job? = null
    private var session: AuthSession? = null
    private var binding: CoreSyncBindingState? = null
    private var isActive = false

    /** A sign-in is superseded when another starts or the person cancels. */
    private var attempt = 0

    /** Counts the requests for the ways to sign in, and says which of them shows. */
    private var methodsLoad = 0
    private var shownMethodsLoad = 0
    private var resendTimer: Job? = null
    private var failedPhase: CoreSyncPhase? = null
    private var isRefused = false

    /** Signs in with the saved session, when the process starts and again while the profile does not open. */
    suspend fun start() {
        try {
            profile = openProfile()
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            fail(AccountException(AccountError.STORAGE))
            started.complete(Unit)
            return
        }
        withContext(Dispatchers.IO) { sessions.load() }
        val address = preferences.getString(SERVER_KEY, null) ?: packagedServer
        val url = serverUrl(address)
        when {
            url != null -> lock.withLock { connect(url) }
            address.isNotBlank() -> fail(AccountException(AccountError.INVALID_SERVER))
        }
        started.complete(Unit)
    }

    /** Whether a window is in front; sync runs only then. */
    fun setActive(isActive: Boolean) {
        this.isActive = isActive
        server?.sync?.setActive(isActive)
        // The profile did not open as the process started; a window may have opened it since.
        if (isActive && started.isCompleted && !::profile.isInitialized) scope.launch { start() }
    }

    fun networkIsBack() {
        server?.sync?.networkIsBack()
    }

    // Server

    override fun setServer(url: String): Boolean {
        val address = serverUrl(url)
        if (address == null) {
            fail(AccountException(AccountError.INVALID_SERVER))
            return false
        }
        if (session != null || state.value.isSigningIn) return false
        connecting = scope.launch {
            started.await()
            if (::profile.isInitialized) lock.withLock { connect(address) }
        }
        return true
    }

    /** HTTPS without a path; HTTP only for this device itself. */
    private fun serverUrl(text: String): String? {
        val url = coreSyncOwnerBaseUrl(text.trim()) ?: return null
        val parts = Uri.parse(url)
        val host = parts.host?.takeIf { it.isNotEmpty() } ?: return null
        val isAllowed = parts.scheme == "https" || (parts.scheme == "http" && host in LOCAL_HOSTS)
        return url.takeIf { isAllowed && parts.path.isNullOrEmpty() && parts.query == null && parts.userInfo == null }
    }

    private suspend fun connect(url: String) {
        try {
            val owner = withContext(profile.storeDispatcher) { profile.store.syncOwner() }
            if (owner != null && owner.baseUrl != url) throw AccountException(AccountError.SIGN_IN_AGAIN)
        } catch (error: Exception) {
            return fail(error)
        }
        attempt++
        server?.sync?.close()
        val client = ServerClient(url, sessions, device())
        lateinit var sync: SyncService
        sync = SyncService(
            profile, client, sessions, sites?.let { SiteSearchSync(it, preferences) }, timing,
            onSuccess = { phase -> scope.launch { if (server?.sync === sync) didSync(phase) } },
            onFailure = { phase, error -> scope.launch { if (server?.sync === sync) didFail(phase, error) } },
            parent = scope.coroutineContext[Job],
        )
        profile.attachSync(sync)
        server = Server(client, sync)
        preferences.edit { putString(SERVER_KEY, url) }
        mutableState.update {
            it.copy(isConfigured = true, serverUrl = url, providers = null, emailSignIn = null, error = null)
        }
        restore(client, sync)
        sync.setActive(isActive)
    }

    private suspend fun restore(client: ServerClient, sync: SyncService) {
        try {
            // Credentials that could not be removed must not sign back in at launch.
            val saved = if (sync.requiresSignIn()) null else sessions.load() ?: return
            if (saved?.serverUrl != client.baseUrl) throw AccountException(AccountError.SIGN_IN_AGAIN)
            val state = enabled(sync, saved)
            show(saved, state)
            if (state != CoreSyncBindingState.PAUSED) sync.setSession(saved)
        } catch (error: Exception) {
            fail(error)
        }
    }

    private fun device(): DeviceIdentity =
        DeviceIdentity(Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL)

    // Sign-in

    override suspend fun loadProviders() {
        started.await()
        // The list is the new server's, and an answer of the one before is dropped.
        connecting?.join()
        val client = server?.client ?: return
        try {
            val names = client.providers()
            if (server?.client !== client) return
            mutableState.update { it.copy(providers = names.mapNotNull(::provider)) }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (error: Exception) {
            fail((error as? ServerRefusal)?.asSignInError(AccountError.SIGN_IN_EXPIRED) ?: error)
        }
    }

    override suspend fun startWebSignIn(provider: AccountProvider): String? = startPage(provider, isLink = false)

    override suspend fun startLinking(provider: AccountProvider): String? = startPage(provider, isLink = true)

    private suspend fun startPage(provider: AccountProvider, isLink: Boolean): String? {
        started.await()
        val client = server?.client
        if (client == null) {
            fail(AccountException(AccountError.NOT_CONFIGURED))
            return null
        }
        val user = session?.userId
        if ((user != null) != isLink || state.value.isSigningIn || state.value.isDeleting) return null
        val verifier = coreAccountRandomVerifier()
        val url = when {
            provider == AccountProvider.EMAIL -> null
            isLink -> coreAccountWebLinkUrl(client.baseUrl, provider.serverName, verifier)
            else -> coreAccountWebSignInUrl(client.baseUrl, provider.serverName, verifier)
        }
        if (url == null) {
            fail(AccountException(AccountError.METHOD_UNAVAILABLE))
            return null
        }
        mutableState.update { it.copy(error = null) }
        // Kept on disk: the system may close the app while the browser is in front.
        val pending = WebSignIn(verifier, client.baseUrl, System.currentTimeMillis(), user)
        try {
            withContext(Dispatchers.IO) { secrets.write(WEB_SIGN_IN, Json.encodeToString(pending)) }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            fail(AccountException(AccountError.STORAGE))
            return null
        }
        return url
    }

    override suspend fun finishWebSignIn(callback: String): Boolean {
        started.await()
        // An answer nobody asked for, such as one from another app.
        val pending = pendingWebSignIn() ?: return false
        // Any page can send an answer: a wrong one must neither use up the sign-in nor get in the way of the right one.
        mutableState.first { !it.isSigningIn }
        val isDone = when (pending.linkUser) {
            null -> {
                if (session == null) exchange(callback, pending)
                session != null
            }
            session?.userId -> link(callback, pending)
            // Signed out, or in to another account, meanwhile.
            else -> true
        }
        val isOver = isDone || System.currentTimeMillis() - pending.startedAt > WEB_SIGN_IN_MILLIS
        if (isOver) withContext(Dispatchers.IO) { secrets.write(WEB_SIGN_IN, null) }
        return true
    }

    private suspend fun exchange(callback: String, pending: WebSignIn) {
        signIn(AccountError.SIGN_IN_EXPIRED) { client ->
            code(callback, pending, client)?.let { client.exchangeWebSignIn(it, pending.verifier) }
        }
    }

    /** Null when the person refused on the provider's page. */
    private fun code(callback: String, pending: WebSignIn, client: ServerClient): String? {
        val age = System.currentTimeMillis() - pending.startedAt
        if (pending.server != client.baseUrl || age > WEB_SIGN_IN_MILLIS) {
            throw AccountException(AccountError.SIGN_IN_EXPIRED)
        }
        return try {
            coreAccountWebSignInCode(callback)
        } catch (_: CoreWebSignInCallbackException.Cancelled) {
            null
        } catch (_: CoreWebSignInCallbackException.Expired) {
            throw AccountException(AccountError.SIGN_IN_EXPIRED)
        } catch (_: CoreWebSignInCallbackException.ProviderFailed) {
            throw AccountException(AccountError.PROVIDER_FAILED)
        }
    }

    private suspend fun pendingWebSignIn(): WebSignIn? = withContext(Dispatchers.IO) {
        secrets.read(WEB_SIGN_IN)?.let { text -> runCatching { Json.decodeFromString<WebSignIn>(text) }.getOrNull() }
    }

    override suspend fun requestEmailCode(email: String) {
        val address = coreAccountSignInEmail(email)
            ?: return fail(AccountException(AccountError.INVALID_EMAIL))
        signIn(AccountError.INVALID_EMAIL) { client ->
            val id = attempt
            val wait = client.sendEmailCode(address)
            if (id == attempt) awaitCode(address, wait)
            null
        }
    }

    override suspend fun signIn(email: String, code: String) {
        val digits = coreAccountSignInCode(code) ?: return fail(AccountException(AccountError.INVALID_CODE))
        signIn(AccountError.INVALID_CODE) { client -> client.verifyEmailCode(email, digits) }
    }

    override fun cancelSignIn() {
        attempt++
        mutableState.update { it.copy(isSigningIn = false) }
        secrets.write(WEB_SIGN_IN, null)
    }

    override fun cancelEmailSignIn() {
        cancelSignIn()
        forgetEmail()
        clearError()
    }

    private fun awaitCode(email: String, wait: Int) {
        mutableState.update { it.copy(emailSignIn = email, canResendCode = wait <= 0) }
        resendTimer?.cancel()
        if (wait <= 0) return
        resendTimer = scope.launch {
            delay(wait * 1000L)
            mutableState.update { it.copy(canResendCode = true) }
        }
    }

    private fun forgetEmail() {
        resendTimer?.cancel()
        mutableState.update { it.copy(emailSignIn = null, canResendCode = false) }
    }

    /** Runs [request], which returns no session when it only prepares a sign-in or the person refused it. */
    private suspend fun signIn(rejected: AccountError, request: suspend (ServerClient) -> AuthSession?) {
        started.await()
        if (session != null || state.value.isSigningIn || state.value.isDeleting) return
        val server = server ?: return fail(AccountException(AccountError.NOT_CONFIGURED))
        val id = ++attempt
        mutableState.update { it.copy(isSigningIn = true, error = null) }
        try {
            val new = request(server.client)
            if (new != null) withContext(NonCancellable) { lock.withLock { complete(server.sync, new, id) } }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (error: Exception) {
            if (id == attempt) fail((error as? ServerRefusal)?.asSignInError(rejected) ?: error)
        } finally {
            if (id == attempt) mutableState.update { it.copy(isSigningIn = false) }
        }
    }

    private suspend fun complete(sync: SyncService, new: AuthSession, id: Int) {
        val state = sync.bindingState(new)
        if (state == CoreSyncBindingState.DIFFERENT_ACCOUNT) throw AccountException(AccountError.DIFFERENT_ACCOUNT)
        // The last moment to cancel: what follows is one change.
        if (id != attempt) return
        try {
            // The Keystore can take a while.
            withContext(Dispatchers.IO) { sessions.save(new) }
        } catch (_: Exception) {
            throw AccountException(AccountError.STORAGE)
        }
        sync.completeAuthentication(new)
        show(new, enabled(sync, new))
        sync.setSession(new)
        forgetEmail()
    }

    // The ways to sign in

    override suspend fun loadSignInMethods() {
        started.await()
        val client = server?.client ?: return
        val session = session ?: return
        val id = attempt
        val load = ++methodsLoad
        try {
            val identities = client.signInMethods(session)
            val offered = if (identities == null) emptyList() else client.providers().mapNotNull(::provider)
            // An answer from before a change, or for another account, would undo it.
            if (id != attempt || this.session?.userId != session.userId) return
            // Two can run at once: the screen's own and the one after a refused change.
            if (load < shownMethodsLoad) return
            shownMethodsLoad = load
            mutableState.update { it.copy(methods = identities?.methods(offered)) }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            // Signing in and syncing do not need them.
        }
    }

    /** Whether the provider was added. */
    private suspend fun link(callback: String, pending: WebSignIn): Boolean =
        changeMethods(AccountError.METHOD_TAKEN) { client, session ->
            code(callback, pending, client)?.let { client.linkWebSignIn(session, it, pending.verifier) }
        }

    override suspend fun unlink(provider: AccountProvider) {
        changeMethods(AccountError.LAST_METHOD) { client, session -> client.unlink(session, provider.serverName) }
    }

    /** [conflict] is what 409 means for the request. */
    private suspend fun changeMethods(
        conflict: AccountError,
        request: suspend (ServerClient, AuthSession) -> ServerClient.Identities?,
    ): Boolean {
        started.await()
        val session = session ?: return false
        val client = server?.client ?: return false
        if (state.value.isSigningIn || state.value.isDeleting) return false
        val id = ++attempt
        mutableState.update { it.copy(isSigningIn = true, error = null) }
        var isStale = false
        try {
            val identities = request(client, session) ?: return false
            if (id != attempt) return true
            val offered = state.value.methods?.offered
            mutableState.update { it.copy(methods = identities.methods(offered.orEmpty())) }
            // The answer came to a process that has not asked for the server's list.
            isStale = offered == null
            return true
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (error: Exception) {
            if (id != attempt) return false
            // Another device may have changed them.
            isStale = error is ServerRefusal
            fail(
                when ((error as? ServerRefusal)?.status) {
                    null -> error
                    409 -> AccountException(conflict)
                    410 -> AccountException(AccountError.SIGN_IN_EXPIRED)
                    else -> error.asSignInError(AccountError.SIGN_IN_AGAIN)
                },
            )
            return false
        } finally {
            if (id == attempt) {
                mutableState.update { it.copy(isSigningIn = false) }
                if (isStale) scope.launch { loadSignInMethods() }
            }
        }
    }

    private fun ServerClient.Identities.methods(offered: List<AccountProvider>) = SignInMethods(
        email,
        identities.mapNotNull { identity ->
            provider(identity.provider)?.let { LinkedProvider(it, identity.email, identity.canUnlink) }
        },
        offered,
    )

    // Sync

    /** An account syncs from the moment it is here. One the person paused stays paused; what fails can be turned on by hand. */
    private suspend fun enabled(sync: SyncService, session: AuthSession): CoreSyncBindingState {
        val state = sync.bindingState(session)
        if (state != CoreSyncBindingState.NEEDS_CONSENT) return state
        try {
            sync.enable(session)
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (error: Exception) {
            fail(error)
        }
        return sync.bindingState(session)
    }

    override fun enableSync() = change { sync, session -> sync.enable(session) }

    override fun resumeSync() = change { sync, session -> sync.resume(session) }

    override fun pauseSync() = change { sync, _ -> sync.pause() }

    private fun change(body: suspend (SyncService, AuthSession) -> Unit) {
        scope.launch {
            lock.withLock {
                val sync = server?.sync ?: return@launch
                val session = session ?: return@launch
                try {
                    body(sync, session)
                    // Signed out meanwhile; that waits for the lock.
                    if (this@AccountStore.session == null) return@launch
                    clearError()
                    show(session, sync.bindingState(session))
                    if (binding == CoreSyncBindingState.ENABLED) sync.setSession(session)
                } catch (error: Exception) {
                    fail(error)
                }
            }
        }
    }

    override fun retrySync() {
        scope.launch {
            started.await()
            if (!::profile.isInitialized) return@launch start()
            val sync = server?.sync ?: return@launch
            if (profile.hasUncommittedWrites && !profile.retryPersistence()) return@launch
            clearError()
            sync.schedulePull()
            sync.schedulePush()
        }
    }

    private fun didSync(phase: CoreSyncPhase) {
        if (session == null) return
        isRefused = false
        val hasRecovered = failedPhase == phase
        if (hasRecovered) failedPhase = null
        mutableState.update {
            it.copy(
                lastSync = System.currentTimeMillis(),
                sync = syncState(),
                error = if (hasRecovered && it.isSyncError) null else it.error,
            )
        }
    }

    private fun didFail(phase: CoreSyncPhase, error: Exception) {
        if (session == null) return
        failedPhase = phase
        isRefused = error is ServerRefusal && error.status == 401
        val shown = when {
            isRefused -> AccountException(AccountError.SIGN_IN_AGAIN)
            // Its message is about the protocol, not for a person.
            error is ServerRefusal -> AccountException(AccountError.UNREACHABLE)
            else -> error
        }
        fail(shown, AccountError.UNREACHABLE)
        mutableState.update { it.copy(sync = syncState(), isSyncError = true) }
    }

    // Leaving

    override fun signOut() {
        cancelSignIn()
        forgetEmail()
        clearError()
        show(null, null)
        val sync = server?.sync
        val failure = runCatching { sessions.clear() }.exceptionOrNull()
        if (failure != null) fail(failure)
        // Asks for a fresh sign-in even when the credentials could not be removed.
        scope.launch {
            lock.withLock {
                try {
                    sync?.signOut()
                } catch (error: Exception) {
                    fail(error)
                }
            }
        }
    }

    override suspend fun deleteAccount(erasingWebsiteData: Boolean): Boolean {
        val server = server ?: return false
        val session = session ?: return false
        if (state.value.isDeleting) return false
        cancelSignIn()
        clearError()
        mutableState.update { it.copy(isDeleting = true) }
        try {
            // Whatever closes the screen, the account must not end half deleted.
            withContext(NonCancellable) { lock.withLock { delete(server, session) } }
        } catch (error: Exception) {
            if (this.session != null && binding == CoreSyncBindingState.ENABLED) server.sync.setSession(session)
            fail(error, AccountError.DELETE_FAILED)
            return false
        } finally {
            mutableState.update { it.copy(isDeleting = false) }
        }
        if (erasingWebsiteData) eraseWebsiteData()
        return true
    }

    private suspend fun delete(server: Server, session: AuthSession) {
        // A push or pull that returns after the deletion would find no account.
        server.sync.setSession(null)
        try {
            server.client.deleteAccount(session)
        } catch (refusal: ServerRefusal) {
            throw when (refusal.status) {
                401 -> AccountException(AccountError.DELETE_SIGN_IN_AGAIN)
                429 -> AccountException(AccountError.TOO_MANY_REQUESTS)
                else -> refusal
            }
        }
        show(null, null)
        try {
            server.sync.forgetAccount { sessions.clear() }
        } catch (error: Exception) {
            // The account is gone all the same; never keep a token that could sign back in.
            fail(error)
            runCatching { server.sync.signOut() }
            runCatching { sessions.clear() }
        }
    }

    // State

    private fun show(session: AuthSession?, binding: CoreSyncBindingState?) {
        this.session = session
        this.binding = binding
        if (session == null || binding != CoreSyncBindingState.ENABLED) {
            failedPhase = null
            isRefused = false
        }
        mutableState.update {
            it.copy(
                email = session?.email,
                methods = it.methods.takeIf { _ -> session != null && session.userId == it.userId },
                userId = session?.userId,
                sync = syncState(),
                lastSync = if (session == null) null else it.lastSync,
            )
        }
    }

    private fun syncState(): SyncState = when (binding) {
        null -> SyncState.OFF
        CoreSyncBindingState.NEEDS_CONSENT -> SyncState.NEEDS_CONFIRMATION
        CoreSyncBindingState.ENABLED -> if (isRefused) SyncState.SIGN_IN_AGAIN else SyncState.ON
        CoreSyncBindingState.PAUSED -> SyncState.PAUSED
        CoreSyncBindingState.DIFFERENT_ACCOUNT -> SyncState.DIFFERENT_ACCOUNT
    }

    override fun clearError() {
        failedPhase = null
        mutableState.update { it.copy(error = null) }
    }

    private fun fail(error: Throwable, otherwise: AccountError = AccountError.PROVIDER_FAILED) {
        mutableState.update { it.copy(error = context.describe(error, otherwise), isSyncError = false) }
    }

    /** PKCE: only the app that keeps the verifier can exchange the code the browser brings back. */
    @Serializable
    private class WebSignIn(
        val verifier: String,
        val server: String,
        val startedAt: Long,
        /** Whose account the provider is added to; null to sign in. */
        val linkUser: String? = null,
    )

    private fun provider(serverName: String): AccountProvider? =
        AccountProvider.entries.find { it.serverName == serverName }

    private val AccountProvider.serverName: String get() = name.lowercase()

    companion object {
        const val OFFICIAL_SERVER = "https://api.openarcbrowser.app"
        private const val SERVER_KEY = "mobile.sync.serverURL"
        private const val WEB_SIGN_IN = "account.web-sign-in"

        /** The server forgets a started sign-in after ten minutes; the code it answers with lives five more. */
        private const val WEB_SIGN_IN_MILLIS = 15 * 60 * 1000L
        private val LOCAL_HOSTS = setOf("localhost", "127.0.0.1", "[::1]", "::1")
    }
}
