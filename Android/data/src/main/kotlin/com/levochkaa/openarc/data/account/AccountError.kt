package com.levochkaa.openarc.data.account

import android.content.Context
import androidx.annotation.StringRes
import com.levochkaa.openarc.data.R
import uniffi.openarc_core.CoreStoreException
import uniffi.openarc_core.CoreSyncServiceException
import java.io.IOException

/** What went wrong, for the person. */
enum class AccountError(@param:StringRes val text: Int) {
    NOT_CONFIGURED(R.string.oa_browser_sync_account_server_not_configured),
    SIGN_IN_AGAIN(R.string.oa_browser_sync_account_sign_in_again),
    DIFFERENT_ACCOUNT(R.string.oa_browser_sync_account_different_owner),
    STORAGE(R.string.oa_browser_sync_account_unavailable),
    SAVING(R.string.oa_your_changes_couldnt_be_saved_on_this_device_sync_is_paused_until_they_a),
    METHOD_UNAVAILABLE(R.string.oa_browser_sync_account_method_unavailable),
    TOO_MANY_REQUESTS(R.string.oa_browser_sync_account_too_many_requests),
    INVALID_EMAIL(R.string.oa_browser_sync_account_invalid_email),
    INVALID_CODE(R.string.oa_browser_sync_account_invalid_code),
    SIGN_IN_EXPIRED(R.string.oa_browser_sync_account_sign_in_expired),
    PROVIDER_FAILED(R.string.oa_browser_sync_account_provider_failed),
    METHOD_TAKEN(R.string.oa_browser_sync_account_method_taken),
    LAST_METHOD(R.string.oa_browser_sync_account_method_last_way),
    UNREACHABLE(R.string.oa_browser_sync_server_unreachable),
    DELETE_SIGN_IN_AGAIN(R.string.oa_browser_sync_account_delete_sign_in_again),
    DELETE_FAILED(R.string.oa_browser_sync_account_delete_failed),
    INVALID_SERVER(R.string.oa_enter_your_sync_server_to_sign_in),
}

class AccountException(val error: AccountError) : Exception(error.name)

internal fun Context.describe(error: Throwable, otherwise: AccountError): String {
    val known = when (error) {
        is AccountException -> error.error
        is IOException -> AccountError.UNREACHABLE
        is CoreStoreException -> AccountError.STORAGE
        is CoreSyncServiceException -> when (error) {
            is CoreSyncServiceException.ServerChanged, is CoreSyncServiceException.SignInRequired ->
                AccountError.SIGN_IN_AGAIN
            is CoreSyncServiceException.DifferentAccount -> AccountError.DIFFERENT_ACCOUNT
            is CoreSyncServiceException.LocalPersistenceBlocked -> AccountError.SAVING
            is CoreSyncServiceException.Unavailable, is CoreSyncServiceException.Store -> AccountError.STORAGE
            is CoreSyncServiceException.UnsupportedSyncProtocol -> otherwise
        }
        is ServerRefusal -> return error.serverMessage ?: getString(otherwise.text)
        else -> otherwise
    }
    return getString(known.text)
}

/** A refused sign-in request; [rejected] is what 401 means for it. */
internal fun ServerRefusal.asSignInError(rejected: AccountError): Throwable = when (status) {
    401 -> AccountException(rejected)
    404, 501, 503 -> AccountException(AccountError.METHOD_UNAVAILABLE)
    429 -> AccountException(AccountError.TOO_MANY_REQUESTS)
    else -> this
}
