package com.levochkaa.openarc.data.sync

import com.levochkaa.openarc.data.account.AuthSession
import com.levochkaa.openarc.data.account.ServerClient
import com.levochkaa.openarc.data.account.ServerRefusal
import com.levochkaa.openarc.data.account.SessionStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.openarc_core.CoreAuthSession
import uniffi.openarc_core.CoreSessionSnapshot
import uniffi.openarc_core.CoreStoreException
import uniffi.openarc_core.CoreSyncBindingState
import uniffi.openarc_core.CoreSyncBoostEntry
import uniffi.openarc_core.CoreSyncContext
import uniffi.openarc_core.CoreSyncEffect
import uniffi.openarc_core.CoreSyncEffectResult
import uniffi.openarc_core.CoreSyncExpirySchedulingState
import uniffi.openarc_core.CoreSyncFailure
import uniffi.openarc_core.CoreSyncHost
import uniffi.openarc_core.CoreSyncJob
import uniffi.openarc_core.CoreSyncMobileTabEntry
import uniffi.openarc_core.CoreSyncPhase
import uniffi.openarc_core.CoreSyncService
import uniffi.openarc_core.CoreSyncSpaceRename
import kotlin.math.min
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** The iOS app's intervals; tests take shorter ones. */
class SyncTiming(
    val pushDelay: Duration = 750.milliseconds,
    val poll: Duration = 15.seconds,
    val retry: Duration = 2.seconds,
)

/**
 * One server's sync for the profile. The core's `CoreSyncService` decides what to send and merges what comes; this class
 * gives it HTTP and timers, and runs one step at a time. Everything here lives on the profile store's thread.
 */
class SyncService(
    private val profile: SyncProfile,
    private val client: ServerClient,
    private val sessions: SessionStore,
    private val sites: SiteSearchSync?,
    private val timing: SyncTiming,
    /** Called on the store's thread. */
    private val onSuccess: (CoreSyncPhase) -> Unit,
    private val onFailure: (CoreSyncPhase, Exception) -> Unit,
    /** Sync ends with it. */
    parent: Job?,
) : ProfileSync {
    private val scope = CoroutineScope(SupervisorJob(parent) + profile.storeDispatcher)
    private val core = CoreSyncService(profile.store, Host(), false, EXPIRY_SWEEP_SECONDS, ACTIVITY_REFRESH_SECONDS)

    private var worker: Job? = null
    private var pushTimer: Job? = null
    private var poll: Job? = null
    private var retry: Job? = null
    private var retryCount = 0
    private var siteSync: Job? = null

    /** The running step's last transport error, for its report. */
    private var transportError: Exception? = null

    // Account

    suspend fun requiresSignIn(): Boolean = onStore { core.requiresSignIn() }

    suspend fun bindingState(session: AuthSession): CoreSyncBindingState = onStore { core.bindingState(session.core) }

    suspend fun completeAuthentication(session: AuthSession) = onStore { core.completeAuthentication(session.core) }

    suspend fun enable(session: AuthSession) = onStore { core.enableSync(session.core) }

    suspend fun resume(session: AuthSession) = onStore { core.resumeSync(session.core) }

    suspend fun pause() = onStore {
        useSession(null)
        profile.store.pauseSync()
    }

    suspend fun signOut() = onStore {
        useSession(null)
        profile.store.requireSyncSignIn()
    }

    /** After the server deleted the account: the profile keeps its Spaces and tabs and can join another account. */
    suspend fun forgetAccount(removeCredentials: () -> Unit) = onStore {
        useSession(null)
        // Sign-in stays required until the credentials are gone, so a failure cannot sign back in at launch.
        profile.store.forgetSyncAccount()
        removeCredentials()
        profile.store.allowSyncSignIn()
    }

    suspend fun setSession(session: AuthSession?) = onStore { useSession(session?.core) }

    private suspend fun <T> onStore(block: () -> T): T = withContext(profile.storeDispatcher) { block() }

    private fun useSession(session: CoreAuthSession?) {
        core.accountSessionDidChange(session)
        cancelWork()
        if (session != null) startWork()
    }

    // Activity

    /** Sync runs only while a window is in front. The queue and the account survive the pause. */
    fun setActive(isActive: Boolean) = hop {
        if (!core.setRuntimeActive(isActive)) return@hop
        cancelWork()
        if (isActive) startWork()
    }

    /** A retry that waits for its delay goes at once. */
    fun networkIsBack() = hop {
        if (retry == null) return@hop
        clearRetry()
        pull()
    }

    override fun setLocalPersistenceBlocked(isBlocked: Boolean) = hop {
        if (!core.setLocalPersistenceBlocked(isBlocked)) return@hop
        cancelWork()
        if (!isBlocked) startWork()
    }

    override fun schedulePull() = hop { pull() }

    override fun schedulePush() = hop {
        if (!core.hasSupportedPushVersions()) return@hop pull()
        pushTimer?.cancel()
        pushTimer = null
        val context = core.currentContext() ?: return@hop
        pushTimer = scope.launch {
            delay(timing.pushDelay)
            pushTimer = null
            if (!core.isCurrent(context)) return@launch
            core.requestPush(context)
            work()
        }
    }

    override fun requestExpirySweep() = hop {
        core.requestExpirySweep()
        pull()
    }

    /** The profile has a new server's sync. */
    fun close() {
        hop {
            useSession(null)
            scope.cancel()
        }
    }

    private fun hop(block: () -> Unit) {
        scope.launch { block() }
    }

    private fun startWork() {
        pull()
        startPolling()
    }

    /** The core has dropped this generation's work already. */
    private fun cancelWork() {
        pushTimer?.cancel()
        pushTimer = null
        // The worker clears itself when it returns; a second one beside it would overlap its request.
        worker?.cancel()
        poll?.cancel()
        poll = null
        clearRetry()
    }

    private fun pull() {
        core.requestPull(core.currentContext() ?: return)
        work()
    }

    private fun startPolling() {
        val context = core.currentContext() ?: return
        if (poll != null) return
        poll = scope.launch {
            while (true) {
                delay(timing.poll)
                if (!core.isCurrent(context)) return@launch
                if (retry == null) pull()
            }
        }
    }

    private fun retryLater(context: CoreSyncContext) {
        if (retry != null || !core.isCurrent(context)) return
        val wait = timing.retry * (1 shl retryCount)
        retryCount = min(retryCount + 1, MAX_BACKOFF)
        retry = scope.launch {
            delay(wait)
            retry = null
            if (core.isCurrent(context)) pull()
        }
    }

    private fun clearRetry() {
        retry?.cancel()
        retry = null
        retryCount = 0
    }

    private fun work() {
        if (worker != null) return
        val generation = core.generation()
        var hasWorked = false
        worker = scope.launch {
            while (isActive) {
                val job = core.nextJob(generation) ?: break
                hasWorked = true
                job.use { run(it) }
            }
        }
        // Not a `finally`: a worker cancelled before it began has none.
        worker?.invokeOnCompletion {
            worker = null
            // One that got nothing to do would only be followed by another such.
            val canGoOn = hasWorked || core.generation() != generation
            if (canGoOn && scope.isActive && core.hasPendingWork()) work()
        }
    }

    /** Does what the step asks for, one effect after another. A cancelled request ends the step as a failed one. */
    private suspend fun run(job: CoreSyncJob) {
        transportError = null
        var result: CoreSyncEffectResult = CoreSyncEffectResult.Start
        while (true) {
            result = when (val effect = job.resume(result)) {
                is CoreSyncEffect.Pull -> pull(effect)
                is CoreSyncEffect.Push -> push(effect)
                is CoreSyncEffect.ExpiryCandidates -> candidates(effect)
                // Answers are stored off the main thread, so no input has to pause.
                CoreSyncEffect.WaitForInputPause -> CoreSyncEffectResult.InputPaused
                CoreSyncEffect.Finished -> return
            }
        }
    }

    private suspend fun pull(effect: CoreSyncEffect.Pull): CoreSyncEffectResult = try {
        val response = client.pull(effect.cursor, effect.protocolVersion, effect.session)
        syncSites()
        CoreSyncEffectResult.Pulled(response)
    } catch (error: Exception) {
        transportError = error
        CoreSyncEffectResult.PullFailed((error as? ServerRefusal)?.bootstrapVersion)
    }

    private suspend fun push(effect: CoreSyncEffect.Push): CoreSyncEffectResult = try {
        CoreSyncEffectResult.Pushed(client.push(effect.mutation, effect.session))
    } catch (error: Exception) {
        transportError = error
        if ((error as? ServerRefusal)?.isPushConflict == true) {
            CoreSyncEffectResult.PushConflicted
        } else {
            CoreSyncEffectResult.PushFailed
        }
    }

    private fun candidates(effect: CoreSyncEffect.ExpiryCandidates): CoreSyncEffectResult = try {
        CoreSyncEffectResult.Candidates(
            profile.store.syncExpiryCandidates(
                effect.owner, effect.state, effect.now, effect.ignoringMutationId, effect.after, effect.excluding,
                effect.validatingEntityIds,
            ),
        )
    } catch (error: CoreStoreException) {
        CoreSyncEffectResult.CandidatesFailed(error)
    }

    /** A server without site searches must not delay or break the rest. */
    private fun syncSites() {
        val context = core.currentContext() ?: return
        if (sites == null || siteSync?.isActive == true) return
        siteSync = scope.launch { sites.run(client, context.session) { core.isCurrent(context) } }
    }

    /** What the core asks of the app, on the thread that resumes the step. */
    private inner class Host : CoreSyncHost {
        override fun baseUrl(): String = client.baseUrl

        override fun loadSession(): CoreAuthSession? = sessions.load()?.core

        override fun now(): Double = System.currentTimeMillis() / 1000.0

        override fun applySnapshot(snapshot: CoreSessionSnapshot) = profile.applyRemoteSnapshot(snapshot)

        override fun spacesDidRename(renames: List<CoreSyncSpaceRename>) = profile.spacesDidRename(renames)

        override fun archiveDidChange() = profile.archiveDidChange()

        // Phones and tablets have no Boosts.
        override fun boostsDidChange() = Unit

        override fun localBoosts(): List<CoreSyncBoostEntry> = emptyList()

        override fun mobileTabsDidChange() = profile.mobileTabsDidChange()

        override fun localMobileTabs(): List<CoreSyncMobileTabEntry> = profile.localMobileTabs()

        override fun expirySchedulingState(): CoreSyncExpirySchedulingState? = profile.expirySchedulingState()

        override fun refreshExpiryActivity(): Boolean = profile.refreshExpiryActivity()

        override fun operationDidSucceed(phase: CoreSyncPhase) = onSuccess(phase)

        override fun reportFailure(phase: CoreSyncPhase, failure: CoreSyncFailure) {
            val transport = transportError
            onFailure(
                phase,
                when {
                    failure is CoreSyncFailure.Store -> failure.error
                    failure is CoreSyncFailure.Transport && transport != null -> transport
                    else -> IllegalStateException("sync: ${failure::class.simpleName}")
                },
            )
        }

        override fun scheduleRetry(context: CoreSyncContext) = retryLater(context)

        override fun clearRetry() = this@SyncService.clearRetry()
    }

    private companion object {
        const val EXPIRY_SWEEP_SECONDS = 60.0
        const val ACTIVITY_REFRESH_SECONDS = 300.0
        const val MAX_BACKOFF = 5
    }
}
