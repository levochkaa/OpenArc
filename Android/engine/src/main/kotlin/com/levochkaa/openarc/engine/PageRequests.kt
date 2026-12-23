package com.levochkaa.openarc.engine

/** A page's alert, confirm or prompt, or its wish to open another app. Answered once through [PageEngine]. */
data class PageDialog(
    val id: String,
    val pageId: String,
    /** The site that asks, without its scheme on https. */
    val origin: String,
    val message: String,
    val kind: Kind,
) {
    sealed interface Kind {
        data object Alert : Kind

        data object Confirm : Kind

        data class Prompt(val defaultText: String) : Kind

        /** The page leaves with unsaved changes. */
        data object BeforeUnload : Kind

        /** The page asks to hand an address to another app; OK reads Open. */
        data object OpenApp : Kind
    }
}

sealed interface PageDialogResponse {
    /** An accepted prompt can contain an empty string, distinct from Cancel. */
    data class Accept(val text: String? = null) : PageDialogResponse

    data object Cancel : PageDialogResponse
}

/** A request for credentials. [origin] is the challenged server, which may differ from the page's. */
data class PageAuthentication(
    val id: String,
    val pageId: String,
    val origin: String,
    val realm: String?,
    val previousFailureCount: Int,
)

/** Not a data class: credentials must not show up in a log. */
sealed interface PageAuthenticationResponse {
    class Credentials(val username: String, val password: String) : PageAuthenticationResponse

    data object Cancel : PageAuthenticationResponse
}

/** A site asks for something the person has to allow. */
data class PagePermissionRequest(
    val id: String,
    val pageId: String,
    val origin: String,
    val permissions: Set<PagePermission>,
)

enum class PagePermission { CAMERA, MICROPHONE, LOCATION, NOTIFICATIONS, PROTECTED_MEDIA, MIDI, CLIPBOARD, SENSORS }

/** What a long press hit. */
data class PageHit(
    val pageId: String,
    val linkUrl: String? = null,
    val linkText: String? = null,
    val imageUrl: String? = null,
    val videoUrl: String? = null,
    /** In the page view, in pixels. */
    val x: Int = 0,
    val y: Int = 0,
    /** Puts the picture itself on the clipboard; null when the engine cannot. */
    val copyImage: (() -> Unit)? = null,
)
