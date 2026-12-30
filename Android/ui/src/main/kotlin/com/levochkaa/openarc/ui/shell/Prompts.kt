package com.levochkaa.openarc.ui.shell

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.PageRequests
import com.levochkaa.openarc.engine.PageAuthentication
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.AlertField
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.window
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** What pages ask the person: dialogs, credentials and permissions. They come one at a time. */
internal class Prompts(private val activity: ComponentActivity, private val requests: PageRequests) {
    private val windowView: WindowView get() = (activity as Context).window

    /** What waits for Android's own answer about [Manifest.permission]s. */
    private var onSystemAnswer: (() -> Unit)? = null
    private val system: ActivityResultLauncher<Array<String>> =
        activity.activityResultRegistry.register("openarc.permissions", ActivityResultContracts.RequestMultiplePermissions()) {
            onSystemAnswer?.invoke()
            onSystemAnswer = null
        }

    init {
        follow(requests.dialog, PageDialog::id, ::dialog)
        follow(requests.authentication, PageAuthentication::id, ::authentication)
        follow(requests.permission, PagePermissionRequest::id, ::permission)
    }

    /** Shows each request and takes its alert away when the page left and nobody waits for the answer. */
    private fun <T : Any> follow(asked: StateFlow<T?>, id: (T) -> String, show: (T) -> Alert?) {
        var shownId: String? = null
        var alert: Alert? = null
        activity.lifecycleScope.launch {
            asked.collect { request ->
                val newId = request?.let(id)
                if (newId == shownId) return@collect
                alert?.dismiss()
                shownId = newId
                alert = request?.let(show)
            }
        }
    }

    private fun text(id: Int, vararg values: Any) = activity.getString(id, *values)

    /** The app is away or something else is up: the page gets its answer at once and never hangs. */
    private val cannotAsk: Boolean
        get() = windowView.isCovered || !activity.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    private fun dialog(dialog: PageDialog): Alert? {
        val kind = dialog.kind
        val answer = { response: PageDialogResponse -> requests.answer(dialog.id, response) }
        if (cannotAsk) {
            answer(PageDialogResponse.Cancel)
            return null
        }
        val cancel = AlertAction(text(R.string.oa_cancel), AlertAction.Role.CANCEL) { answer(PageDialogResponse.Cancel) }
        val acceptTitle = when (kind) {
            PageDialog.Kind.OpenApp -> R.string.oa_open
            PageDialog.Kind.BeforeUnload -> R.string.oa_browser_page_dialog_leave
            else -> R.string.oa_ok
        }
        val accept = AlertAction(text(acceptTitle), AlertAction.Role.PREFERRED) { texts ->
            answer(PageDialogResponse.Accept(texts.firstOrNull()))
        }
        return Alert(
            activity,
            // The engine names the site; the page has no say in the title.
            title = if (kind == PageDialog.Kind.BeforeUnload) text(R.string.oa_browser_page_dialog_leave_title) else dialog.origin,
            message = dialog.message.ifEmpty { null },
            fields = if (kind is PageDialog.Kind.Prompt) {
                listOf(AlertField(text(R.string.oa_response), kind.defaultText, id = "browser.javascriptDialog.response"))
            } else emptyList(),
            actions = if (kind == PageDialog.Kind.Alert) listOf(accept) else listOf(cancel, accept),
        ).show()
    }

    private fun authentication(request: PageAuthentication): Alert? {
        if (cannotAsk) {
            requests.answer(request.id, PageAuthenticationResponse.Cancel)
            return null
        }
        val message = buildList {
            add(request.origin)
            request.realm?.let(::shownRealm)?.ifEmpty { null }?.let { add(text(R.string.oa_realm_arg, it)) }
            if (request.previousFailureCount > 0) add(text(R.string.oa_the_username_or_password_was_not_accepted_try_again))
        }
        return Alert(
            activity,
            title = text(R.string.oa_authentication_required),
            message = message.joinToString("\n"),
            fields = listOf(
                AlertField(text(R.string.oa_username), signInHost = request.origin, id = "browser.httpAuthentication.username"),
                AlertField(text(R.string.oa_password), isSecret = true, signInHost = request.origin, id = "browser.httpAuthentication.password"),
            ),
            actions = listOf(
                AlertAction(text(R.string.oa_cancel), AlertAction.Role.CANCEL) {
                    requests.answer(request.id, PageAuthenticationResponse.Cancel)
                },
                AlertAction(text(R.string.oa_sign_in), AlertAction.Role.PREFERRED) { (name, password) ->
                    requests.answer(request.id, PageAuthenticationResponse.Credentials(name, password))
                },
            ),
        ).show()
    }

    private fun permission(request: PagePermissionRequest): Alert? {
        val wishes = request.permissions.mapNotNull { permission -> TEXTS[permission]?.let { "• " + text(it) } }
        // Sensors and protected media are nothing a person can judge; browsers allow both.
        if (wishes.isEmpty()) {
            requests.answerPermission(request.id, request.permissions, remember = false)
            return null
        }
        val isPrivate = requests.engine.isPrivate(request.pageId)
        return Alert(
            activity,
            title = text(R.string.oa_allow_arg_to, request.origin.removePrefix("https://")),
            message = wishes.joinToString("\n"),
            actions = listOf(
                AlertAction(text(R.string.oa_browser_agent_consent_deny), AlertAction.Role.CANCEL) {
                    requests.answerPermission(request.id, emptySet(), remember = !isPrivate)
                },
                AlertAction(text(R.string.oa_allow), AlertAction.Role.PREFERRED) { allow(request, remember = !isPrivate) },
            ),
            // Sent away without an answer, the site may ask again.
            onBack = { requests.answerPermission(request.id, emptySet(), remember = false) },
        ).show()
    }

    /** The site may; now Android has to let the app. What it refuses is not kept against the site. */
    private fun allow(request: PagePermissionRequest, remember: Boolean) {
        val needed = request.permissions.flatMap(::systemPermissions).filterNot(::isGranted)
        val answer = {
            val granted = request.permissions.filterTo(mutableSetOf()) { permission ->
                val names = systemPermissions(permission)
                names.isEmpty() || names.any(::isGranted)
            }
            requests.answerPermission(request.id, granted, remember && granted.size == request.permissions.size)
        }
        if (needed.isEmpty()) return answer()
        onSystemAnswer = answer
        system.launch(needed.toTypedArray())
    }

    private fun isGranted(name: String) = ContextCompat.checkSelfPermission(activity, name) == PackageManager.PERMISSION_GRANTED

    private fun systemPermissions(permission: PagePermission): List<String> = when (permission) {
        PagePermission.CAMERA -> listOf(Manifest.permission.CAMERA)
        PagePermission.MICROPHONE -> listOf(Manifest.permission.RECORD_AUDIO)
        PagePermission.LOCATION -> listOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)
        PagePermission.NOTIFICATIONS ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) listOf(Manifest.permission.POST_NOTIFICATIONS) else emptyList()
        else -> emptyList()
    }

    companion object {
        private val TEXTS = mapOf(
            PagePermission.CAMERA to R.string.oa_browser_site_permission_camera,
            PagePermission.MICROPHONE to R.string.oa_browser_site_permission_microphone,
            PagePermission.LOCATION to R.string.oa_browser_site_permission_location,
            PagePermission.NOTIFICATIONS to R.string.oa_browser_site_permission_notifications,
            PagePermission.CLIPBOARD to R.string.oa_browser_site_permission_clipboard,
            PagePermission.MIDI to R.string.oa_browser_site_permission_midi,
        )

        /** The server writes the realm: nothing in it may turn the text around or fill the alert. */
        internal fun shownRealm(realm: String): String = realm.filterNot { char ->
            char.isISOControl() || char.category == CharCategory.FORMAT || char.category == CharCategory.LINE_SEPARATOR ||
                char.category == CharCategory.PARAGRAPH_SEPARATOR
        }.trim().take(200)
    }
}
