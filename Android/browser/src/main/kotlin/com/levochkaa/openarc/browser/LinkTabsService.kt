package com.levochkaa.openarc.browser

import android.net.Uri
import android.os.Bundle
import androidx.browser.customtabs.CustomTabsService
import androidx.browser.customtabs.CustomTabsSessionToken

/**
 * Tells other apps that the browser has windows for their links (Custom Tabs): an app looks for this service and takes
 * another browser where there is none. An app bound to it keeps the process, so its link opens sooner. Nothing loads
 * ahead, and an app learns nothing of the page: what it asks for beyond that is refused.
 */
class LinkTabsService : CustomTabsService() {
    override fun warmup(flags: Long) = true

    override fun newSession(sessionToken: CustomTabsSessionToken) = true

    override fun mayLaunchUrl(sessionToken: CustomTabsSessionToken, url: Uri?, extras: Bundle?, otherLikelyBundles: List<Bundle>?) = false

    override fun extraCommand(commandName: String, args: Bundle?): Bundle? = null

    override fun updateVisuals(sessionToken: CustomTabsSessionToken, bundle: Bundle?) = false

    override fun requestPostMessageChannel(sessionToken: CustomTabsSessionToken, postMessageOrigin: Uri) = false

    override fun postMessage(sessionToken: CustomTabsSessionToken, message: String, extras: Bundle?) = RESULT_FAILURE_DISALLOWED

    override fun validateRelationship(sessionToken: CustomTabsSessionToken, relation: Int, origin: Uri, extras: Bundle?) = false

    override fun receiveFile(sessionToken: CustomTabsSessionToken, uri: Uri, purpose: Int, extras: Bundle?) = false
}
