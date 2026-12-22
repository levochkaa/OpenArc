package com.levochkaa.openarc.data

import kotlinx.coroutines.flow.StateFlow

enum class AccountProvider { GOOGLE, GITHUB, APPLE, EMAIL }

data class AccountState(
    /** False when the build has no sync server. */
    val isConfigured: Boolean = false,
    val email: String? = null,
    val userId: String? = null,
    val isSigningIn: Boolean = false,
    val isDeleting: Boolean = false,
    /** Null while the server's list loads. */
    val providers: List<AccountProvider>? = null,
    /** The address a code went to. */
    val emailSignIn: String? = null,
    val canResendCode: Boolean = false,
    val sync: SyncState = SyncState.OFF,
    val lastSync: Long? = null,
    val error: String? = null,
    val serverUrl: String = "",
) {
    val isSignedIn: Boolean get() = userId != null
}

enum class SyncState { OFF, NEEDS_CONFIRMATION, ON, PAUSED, SIGN_IN_AGAIN }

/** The account and its sync, one per process: the iOS app's `BrowserMobileSyncSession` and `BrowserAccountStore`. */
interface Account {
    val state: StateFlow<AccountState>

    suspend fun loadProviders()

    /** The page to open in a browser tab of the system or our own; the answer comes to [finishWebSignIn]. */
    suspend fun startWebSignIn(provider: AccountProvider): String?

    /** `openarc://auth/callback?…` */
    suspend fun finishWebSignIn(callback: String)

    suspend fun requestEmailCode(email: String)

    suspend fun signIn(email: String, code: String)

    fun cancelSignIn()

    fun enableSync()

    fun pauseSync()

    fun resumeSync()

    fun retrySync()

    fun signOut()

    suspend fun deleteAccount(erasingWebsiteData: Boolean): Boolean

    fun setServer(url: String): Boolean

    fun clearError()
}
