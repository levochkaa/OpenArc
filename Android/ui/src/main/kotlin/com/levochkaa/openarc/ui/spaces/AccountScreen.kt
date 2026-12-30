package com.levochkaa.openarc.ui.spaces

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.res.ColorStateList
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.text.InputType
import android.text.format.DateUtils
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.isVisible
import androidx.core.widget.NestedScrollView
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.AccountProvider
import com.levochkaa.openarc.data.AccountState
import com.levochkaa.openarc.data.SyncState
import com.levochkaa.openarc.ui.kit.centered
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.showKeyboard
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.textStyle
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.system.SignInBrowser
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/** Signing in, what sync does now, and leaving. Everything is made once; [render] shows the parts the account's state needs. */
class AccountScreen(context: Context, private val shell: Shell) : Screen(context) {
    private val account = shell.services.account
    private val scope = context.activity.lifecycleScope

    /** The email field is open, before a code is sent. */
    private var isEnteringEmail = false
    private var isEnteringCode = false

    private val heading = label(TextStyle.TITLE2) { it.label }
    private val status = label { it.secondaryLabel }
    private val lastSync = label(TextStyle.FOOTNOTE) { it.secondaryLabel }
    private val error = label { it.red }.apply {
        accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
    }
    private val progress = ProgressBar(context).apply { themed { indeterminateTintList = tintOf(it.secondaryLabel) } }
    private val cancelSignIn = AccountButton(context, R.string.oa_cancel_sign_in) { account.cancelSignIn() }

    private val services = mapOf(
        AccountProvider.GOOGLE to R.string.oa_continue_with_google,
        AccountProvider.GITHUB to R.string.oa_continue_with_github,
        AccountProvider.APPLE to R.string.oa_browser_sync_account_continue_with_apple,
    ).mapValues { (provider, title) -> AccountButton(context, title, provider = provider) { signIn(provider) } }
    private val showOptions = AccountButton(context, R.string.oa_show_sign_in_options) { loadProviders() }
    private val or = label { it.secondaryLabel }.apply { setText(R.string.oa_or) }
    private val withEmail = AccountButton(context, R.string.oa_sign_in_with_email, symbol = "envelope.fill") {
        isEnteringEmail = true
        render(account.state.value)
        email.showKeyboard()
    }
    private val email: EditText = field(R.string.oa_email, EMAIL, EditorInfo.IME_ACTION_SEND, View.AUTOFILL_HINT_EMAIL_ADDRESS) { sendCode() }
    private val sendCode = AccountButton(context, R.string.oa_email_me_a_code, AccountButton.Look.PROMINENT) { sendCode() }
    private val codeSent = label { it.secondaryLabel }
    private val code: EditText = field(R.string.oa_n_6_digit_code, InputType.TYPE_CLASS_NUMBER, EditorInfo.IME_ACTION_DONE, "smsOTPCode") { signInWithCode() }
    private val signInWithCode = AccountButton(context, R.string.oa_sign_in, AccountButton.Look.PROMINENT) { signInWithCode() }
    private val sendAgain = AccountButton(context, R.string.oa_send_again, AccountButton.Look.PLAIN) {
        account.state.value.emailSignIn?.let { address -> scope.launch { account.requestEmailCode(address) } }
    }
    private val otherEmail = AccountButton(context, R.string.oa_use_a_different_email, AccountButton.Look.PLAIN) { account.cancelEmailSignIn() }

    private val consent = label { it.secondaryLabel }.apply {
        setText(R.string.oa_sync_shares_your_spaces_folders_and_tab_addresses_with_your_other_device)
    }
    private val enable = AccountButton(context, R.string.oa_enable_sync, AccountButton.Look.PROMINENT) { account.enableSync() }
    private val pause = AccountButton(context, R.string.oa_pause_sync) { account.pauseSync() }
    private val resume = AccountButton(context, R.string.oa_resume_sync, AccountButton.Look.PROMINENT) { account.resumeSync() }
    private val retry = AccountButton(context, R.string.oa_retry_sync) { account.retrySync() }

    private val methodsTitle = context.text(TextStyle.FOOTNOTE, context.getString(R.string.oa_browser_sync_account_method_methods)) {
        it.secondaryLabel
    }
    private val emailMethod = SignInMethodRow(context, AccountProvider.EMAIL)
    private val methodRows = listOf(AccountProvider.APPLE, AccountProvider.GOOGLE, AccountProvider.GITHUB)
        .associateWith { SignInMethodRow(context, it) }
    private val methodsCard = context.column {
        themed { background = rounded(it.groupedRow, dp(12f)) }
        addView(emailMethod, linear())
        methodRows.values.forEach { addView(it, linear()) }
    }

    private val methodsGap = View(context)

    /** The way back in after the server refused this device: signed out, the screen lists the ways to sign in. */
    private val signInAgain = AccountButton(context, R.string.oa_sign_in, AccountButton.Look.PROMINENT) { account.signOut() }
    private val signOut = AccountButton(context, R.string.oa_sign_out) { account.signOut() }
    private val delete = AccountButton(context, R.string.oa_delete_account, AccountButton.Look.DESTRUCTIVE) { askToDelete() }

    // People use the app's own server; only development builds pick another.
    private val hasServerField = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
    private val server: EditText = field(R.string.oa_https_your_sync_server, URL, EditorInfo.IME_ACTION_DONE, null) { saveServer() }
    private val saveServer = AccountButton(context, R.string.oa_save_server, AccountButton.Look.PLAIN) { saveServer() }

    override val title get() = context.getString(R.string.oa_account_sync)

    override fun createView(): View {
        val logo = ImageView(context).apply {
            setImageResource(R.drawable.home_logo)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        ViewCompat.setAccessibilityHeading(heading, true)
        ViewCompat.setAccessibilityHeading(methodsTitle, true)
        val stack = context.column {
            padding(dp(20), dp(12))
            addView(logo, linear(height = dp(56)))
            add(heading, 16)
            add(status, 6)
            add(lastSync, 4)
            add(error, 16)
            addView(View(context), linear(height = dp(14)))
            services.values.forEach { add(it) }
            for (part in listOf(showOptions, or, withEmail, email, sendCode, codeSent, code, signInWithCode, sendAgain, otherEmail)) add(part)
            addView(progress, linear(dp(28), dp(28)).apply {
                topMargin = dp(10)
                gravity = Gravity.CENTER_HORIZONTAL
            })
            for (part in listOf(cancelSignIn, consent, enable, pause, resume, retry)) add(part)
            addView(methodsTitle, linear().apply {
                topMargin = dp(24)
                marginStart = dp(16)
                marginEnd = dp(16)
            })
            add(methodsCard, 6)
            addView(methodsGap, linear(height = dp(14)))
            for (part in listOf(signInAgain, signOut, delete)) add(part)
            if (hasServerField) {
                add(server, 32)
                add(saveServer)
            }
        }
        server.setText(account.state.value.serverUrl)
        nameForChecks()
        return NestedScrollView(context).apply {
            clipToPadding = false
            isFillViewport = true
            addView(stack)
            // The keyboard takes room from the list, and other rows come in with a step of the sign-in.
            addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> post { keepFieldInSight(this) } }
            whileAttached {
                launch { account.state.collect(::render) }
                launch {
                    account.state.map { it.userId }.distinctUntilChanged().collect { if (it != null) account.loadSignInMethods() }
                }
                // Also after signing out here.
                account.state.map { it.isConfigured && !it.isSignedIn && it.providers == null }.distinctUntilChanged()
                    .collect { if (it) account.loadProviders() }
            }
        }
    }

    private fun nameForChecks() {
        val views = mapOf(
            "title" to heading, "status" to status, "error" to error, "cancelSignIn" to cancelSignIn, "loadProviders" to showOptions,
            "continue.email" to withEmail, "email" to email, "sendCode" to sendCode, "codeSent" to codeSent, "code" to code,
            "signInWithCode" to signInWithCode, "sendAgain" to sendAgain, "differentEmail" to otherEmail, "enable" to enable,
            "pause" to pause, "resume" to resume, "retry" to retry, "signInAgain" to signInAgain, "signOut" to signOut,
            "delete" to delete, "server" to server, "saveServer" to saveServer,
        ) + services.mapKeys { (provider, _) -> "continue.${provider.name.lowercase()}" }
        for ((name, view) in views) view.checkId = "account.$name"
    }

    /** A request ends with its screen. A sign-in page open in a tab goes on: closing the screen is how one gets there. */
    override fun onHide() {
        if (account.state.value.isSigningIn) account.cancelSignIn()
    }

    /** The field being typed in and the button that sends it stay over the keyboard. */
    private fun keepFieldInSight(list: NestedScrollView) {
        val (field, button) = listOf(email to sendCode, code to signInWithCode, server to saveServer)
            .firstOrNull { (field, _) -> field.isFocused && field.isShown } ?: return
        val room = list.height - list.paddingTop - list.paddingBottom
        val lowest = button.bottom + context.dp(12) - room
        if (list.scrollY < lowest) list.smoothScrollTo(0, minOf(lowest, field.top - context.dp(12)))
    }

    private fun LinearLayout.add(view: View, gap: Int = 10) = addView(view, linear().apply { topMargin = dp(gap) })

    private fun label(style: TextStyle = TextStyle.SUBHEADLINE, color: (Palette) -> Int): TextView =
        context.text(style, color = color).centered()

    private fun field(hint: Int, type: Int, action: Int, autofill: String?, onSubmit: () -> Unit) = EditText(context).apply {
        setHint(hint)
        contentDescription = context.getString(hint)
        inputType = type
        imeOptions = action or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        textStyle(TextStyle.BODY)
        minimumHeight = dp(50)
        padding(dp(16), dp(12))
        if (autofill != null) setAutofillHints(autofill)
        themed {
            background = rounded(it.groupedRow, dp(12f))
            setTextColor(it.label)
            setHintTextColor(it.placeholder)
        }
        setOnEditorActionListener { _, _, _ ->
            onSubmit()
            true
        }
    }

    private fun render(state: AccountState) {
        val providers = if (state.isConfigured && !state.isSignedIn) state.providers.orEmpty() else emptyList()
        val hasEmail = AccountProvider.EMAIL in providers
        val address = state.emailSignIn.takeIf { hasEmail }
        if (!hasEmail) isEnteringEmail = false
        heading.text = if (state.isSignedIn) state.email ?: context.getString(R.string.oa_signed_in) else context.getString(R.string.oa_sync_your_spaces)
        status.setText(statusText(state))
        lastSync.show(state.isSignedIn && state.sync == SyncState.ON && state.lastSync != null)
        state.lastSync?.let {
            val time = DateUtils.getRelativeTimeSpanString(it, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS)
            lastSync.text = context.getString(R.string.oa_browser_sync_account_last_synced, time)
        }
        // The status says it already.
        error.show(state.error != null && state.error != status.text.toString())
        error.text = state.error

        val isFree = !state.isSigningIn
        for ((provider, button) in services) button.show(provider in providers && address == null, isFree)
        showOptions.show(state.isConfigured && !state.isSignedIn && state.providers == null && state.error != null, isFree)
        or.show(hasEmail && address == null && providers.size > 1)
        withEmail.show(hasEmail && address == null && !isEnteringEmail, isFree)
        email.show(address == null && isEnteringEmail, isFree)
        sendCode.show(address == null && isEnteringEmail, isFree)
        for (part in listOf(codeSent, code, signInWithCode, otherEmail)) part.show(address != null, isFree)
        sendAgain.show(address != null, isFree && state.canResendCode)
        if (address != null) codeSent.text = context.getString(R.string.oa_enter_the_6_digit_code_sent_to_arg, address)
        if ((address != null) != isEnteringCode) {
            isEnteringCode = address != null
            code.setText("")
            if (isEnteringCode) code.showKeyboard()
        }

        val isWaitingForList = state.isConfigured && !state.isSignedIn && state.providers == null && state.error == null
        progress.show(state.isSigningIn || state.isDeleting || isWaitingForList)
        cancelSignIn.show(state.isSigningIn)

        val canAct = !state.isDeleting
        fun AccountButton.showFor(sync: SyncState) = show(state.isSignedIn && state.sync == sync, canAct)
        consent.show(state.isSignedIn && state.sync == SyncState.NEEDS_CONFIRMATION)
        enable.showFor(SyncState.NEEDS_CONFIRMATION)
        pause.showFor(SyncState.ON)
        resume.showFor(SyncState.PAUSED)
        retry.show(state.isSignedIn && state.sync == SyncState.ON && state.error != null && state.isSyncError, canAct)
        signInAgain.showFor(SyncState.SIGN_IN_AGAIN)
        signOut.show(state.isSignedIn, canAct)
        delete.show(state.isSignedIn, canAct)
        renderMethods(state)
        server.show(hasServerField && !state.isSignedIn, isFree)
        saveServer.show(hasServerField && !state.isSignedIn, isFree)
    }

    private fun renderMethods(state: AccountState) {
        val methods = state.methods.takeIf { state.isSignedIn }
        for (part in listOf(methodsTitle, methodsCard, methodsGap)) part.isVisible = methods != null
        if (methods == null) return
        emailMethod.isVisible = methods.email != null
        emailMethod.show(methods.email)
        val isFree = !state.isSigningIn && !state.isDeleting
        for ((provider, row) in methodRows) {
            val linked = methods.linked.find { it.provider == provider }
            // One the account uses stays listed on a server that no longer offers it.
            row.isVisible = linked != null || provider in methods.offered
            if (linked == null) {
                row.show(context.getString(R.string.oa_browser_sync_account_method_not_connected), R.string.oa_browser_sync_account_method_connect, isFree) {
                    openPage { account.startLinking(provider) }
                }
            } else {
                val detail = if (linked.canUnlink) linked.email else context.getString(R.string.oa_browser_sync_account_method_last_way)
                row.show(detail, R.string.oa_browser_sync_account_method_disconnect, isFree && linked.canUnlink) { askToUnlink(provider, row.name) }
            }
        }
    }

    private fun askToUnlink(provider: AccountProvider, name: String) {
        Alert(
            context, context.getString(R.string.oa_browser_sync_account_method_disconnect_title, name),
            context.getString(R.string.oa_browser_sync_account_method_disconnect_detail, name),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_browser_sync_account_method_disconnect), AlertAction.Role.DESTRUCTIVE) {
                    scope.launch { account.unlink(provider) }
                },
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
            ),
        ).show()
    }

    private fun View.show(isShown: Boolean, isUsable: Boolean = true) {
        isVisible = isShown
        isEnabled = isUsable
        if (isClickable) alpha = if (isUsable) 1f else 0.4f
    }

    private fun statusText(state: AccountState): Int = when {
        state.isDeleting -> R.string.oa_deleting_account
        state.isSigningIn -> R.string.oa_signing_in
        !state.isConfigured -> R.string.oa_browser_sync_account_server_not_configured
        !state.isSignedIn -> R.string.oa_sign_in_to_keep_your_spaces_and_tabs_in_step_with_openarc_on_your_comput
        else -> when (state.sync) {
            SyncState.OFF -> R.string.oa_signed_in_2
            SyncState.NEEDS_CONFIRMATION -> R.string.oa_choose_whether_to_sync_this_profile
            SyncState.ON -> R.string.oa_sync_is_enabled
            SyncState.PAUSED -> R.string.oa_sync_is_paused_your_data_stays_on_this_device
            SyncState.SIGN_IN_AGAIN -> R.string.oa_browser_sync_account_sign_in_again
            SyncState.DIFFERENT_ACCOUNT -> R.string.oa_this_profile_belongs_to_another_account
        }
    }

    // Actions

    private fun signIn(provider: AccountProvider) {
        context.window.hideKeyboard()
        openPage { account.startWebSignIn(provider) }
    }

    private fun openPage(start: suspend () -> String?) {
        scope.launch {
            val url = start() ?: return@launch
            if (!SignInBrowser.open(context, url)) shell.open(url)
        }
    }

    private fun loadProviders() {
        account.clearError()
        scope.launch { account.loadProviders() }
    }

    private fun sendCode() {
        scope.launch { account.requestEmailCode(email.text.toString()) }
    }

    private fun signInWithCode() {
        val address = account.state.value.emailSignIn ?: return
        context.window.hideKeyboard()
        scope.launch { account.signIn(address, code.text.toString()) }
    }

    private fun saveServer() {
        if (!account.setServer(server.text.toString())) return
        context.window.hideKeyboard()
        loadProviders()
    }

    /** Website data goes only with the second button. */
    private fun askToDelete() {
        Alert(
            context, context.getString(R.string.oa_delete_your_openarc_account),
            context.getString(R.string.oa_this_deletes_your_account_from_the_sync_server_with_the_spaces_tabs_and),
            actions = listOf(
                AlertAction(context.getString(R.string.oa_delete_account_2), AlertAction.Role.DESTRUCTIVE) { delete(false) },
                AlertAction(context.getString(R.string.oa_delete_account_and_website_data), AlertAction.Role.DESTRUCTIVE) { delete(true) },
                AlertAction(context.getString(R.string.oa_cancel), AlertAction.Role.CANCEL),
            ),
        ).show()
    }

    private fun delete(erasingWebsiteData: Boolean) {
        scope.launch {
            if (!account.deleteAccount(erasingWebsiteData) || !view.isAttachedToWindow) return@launch
            Alert(
                context, context.getString(R.string.oa_account_deleted),
                context.getString(R.string.oa_spaces_and_tabs_on_this_device_stay_here_and_no_longer_sync),
                actions = listOf(AlertAction(context.getString(R.string.oa_ok), AlertAction.Role.PREFERRED)),
            ).show()
        }
    }

    private companion object {
        const val EMAIL = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
        const val URL = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
    }
}

/** A button as wide as the screen: a tile, the accent for the step forward, a service's own colors, or text alone. */
@SuppressLint("ViewConstructor")
internal class AccountButton(
    context: Context, title: Int, private val look: Look = Look.TILE, symbol: String? = null, provider: AccountProvider? = null,
    onClick: () -> Unit,
) : LinearLayout(context) {
    /** The capsules stand at the bottom of an empty screen. */
    enum class Look { TILE, PROMINENT, CAPSULE, PROMINENT_CAPSULE, PLAIN, DESTRUCTIVE }

    init {
        gravity = Gravity.CENTER
        val isText = look == Look.PLAIN || look == Look.DESTRUCTIVE
        minimumHeight = dp(if (isText) 48 else 50)
        padding(dp(16), dp(8))
        asButton()
        setOnClickListener { onClick() }
        PressFeedback(this, 0.98f)
        val icon = ImageView(context)
        val label = context.text(if (isText) TextStyle.BODY else TextStyle.HEADLINE, context.getString(title)).apply { gravity = Gravity.CENTER }
        if (symbol != null || provider != null) addView(icon, linear(dp(20), dp(20)).apply { marginEnd = dp(10) })
        addView(label, linear(WRAP))
        themed {
            val ink = ink(it, provider)
            label.setTextColor(ink)
            background = if (isText) pressable(it.pressed, rounded(-1, dp(12f))) else face(it, provider)
            val image: Drawable? = provider?.let { service -> ProviderLogo(context, service, ink) } ?: symbol?.let { name -> Symbols.drawable(context, name, 17f) }
            icon.setImageDrawable(image)
            if (symbol != null) icon.imageTintList = ColorStateList.valueOf(ink)
        }
    }

    private fun ink(palette: Palette, provider: AccountProvider?): Int = when {
        provider == AccountProvider.GOOGLE -> 0xFF1F1F1F.toInt()
        provider != null -> if (palette.isDark) BLACK else WHITE
        look == Look.PROMINENT || look == Look.PROMINENT_CAPSULE -> WHITE
        look == Look.PLAIN -> palette.blue
        look == Look.DESTRUCTIVE -> palette.red
        else -> palette.label
    }

    /** White on a dark sheet; on a light one Google keeps white with an edge, GitHub its gray and Apple black. */
    private fun face(palette: Palette, provider: AccountProvider?): GradientDrawable {
        val color = when {
            look == Look.PROMINENT || look == Look.PROMINENT_CAPSULE -> palette.blue
            look == Look.CAPSULE -> palette.tertiaryFill
            provider == null -> palette.groupedRow
            palette.isDark || provider == AccountProvider.GOOGLE -> WHITE
            provider == AccountProvider.GITHUB -> 0xFF24292F.toInt()
            else -> BLACK
        }
        val isCapsule = look == Look.CAPSULE || look == Look.PROMINENT_CAPSULE
        return rounded(color, dp(if (isCapsule) 25f else 12f)).apply {
            if (provider == AccountProvider.GOOGLE && !palette.isDark) setStroke(dp(1), 0xFFBFBFBF.toInt())
        }
    }

    private companion object {
        const val WHITE = 0xFFFFFFFF.toInt()
        const val BLACK = 0xFF000000.toInt()
    }
}
